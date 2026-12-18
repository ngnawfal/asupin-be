//! Quick Food Scan (SCR-06): upload a photo, review estimates, confirm to log.

use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use super::tracker::LogData;
use crate::{
    auth::AuthUser,
    ctx,
    error::AppError,
    response::{created, ok, ApiResponse, ApiResult, ApiResultStatus},
    scan::pipeline::{food_choice, nutrition_for, FoodChoice, ScanResult},
    state::AppState,
    validation::ValidatedJson,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(food_scan))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024 + 256 * 1024))
        .routes(routes!(confirm_scan))
        .routes(routes!(search_foods))
}

#[derive(ToSchema)]
#[allow(dead_code)]
pub struct ScanForm {
    /// JPEG, PNG or WebP, max 5 MB.
    #[schema(format = Binary, value_type = String)]
    image: Vec<u8>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConfirmItem {
    /// `item_id` from the scan result, or any other food item id to correct a wrong detection.
    pub item_id: Uuid,
    /// Confirmed portion in grams (5–2000).
    #[schema(example = 140)]
    pub grams: f32,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct ConfirmRequest {
    pub items: Vec<ConfirmItem>,
    /// Price paid (Rupiah); default 0.
    pub price_idr: Option<i64>,
    #[validate(length(min = 1, max = 200, message = "1–200 karakter"))]
    pub title: Option<String>,
    pub eaten_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct FoodSearchQuery {
    /// At least 2 characters.
    pub q: String,
    /// 1–20, default 8.
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FoodSearchData {
    pub items: Vec<FoodChoice>,
}

/// Search the food table by name (plated dishes first) to correct a wrong scan detection. Each
/// result carries nutrition per 100 g and the Medical Guard verdict for the signed-in user.
#[utoipa::path(
    get, path = "/foods/search", tag = "ai", security(("bearer" = [])),
    params(FoodSearchQuery),
    responses(
        (status = 200, description = "Matches", body = ApiResponse<FoodSearchData>),
        (status = 422, description = "Query too short", body = crate::error::ErrorBody),
    )
)]
async fn search_foods(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<FoodSearchQuery>,
) -> ApiResult<FoodSearchData> {
    let text = q.q.trim();
    if text.chars().count() < 2 || text.chars().count() > 60 {
        return Err(AppError::field("q", "2–60 karakter"));
    }
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let rules = state.rules();
    let rows = db::scans::search_foods(&state.db, text, q.limit.unwrap_or(8).clamp(1, 20)).await?;
    ok(FoodSearchData {
        items: rows
            .iter()
            .map(|f| food_choice(&rules, &uctx.medical, f, None))
            .collect(),
    })
}

/// Detect foods in a photo and estimate portions, nutrition and Medical Guard warnings.
#[utoipa::path(
    post, path = "/ai/food-scan", tag = "ai", security(("bearer" = [])),
    request_body(content = ScanForm, content_type = "multipart/form-data"),
    responses(
        (status = 200, description = "Scan result (needs_confirmation is always true)", body = ApiResponse<ScanResult>),
        (status = 422, description = "Missing/invalid image", body = crate::error::ErrorBody),
        (status = 429, description = "20 scans/hour exceeded", body = crate::error::ErrorBody),
        (status = 503, description = "Scanner disabled or down", body = crate::error::ErrorBody),
    )
)]
async fn food_scan(
    State(state): State<AppState>,
    user: AuthUser,
    mut multipart: Multipart,
) -> ApiResult<ScanResult> {
    let scanner = state
        .scanner
        .clone()
        .ok_or_else(|| AppError::Unavailable("Fitur scan makanan belum aktif".into()))?;
    state
        .limiter
        .check(&format!("scan:{}", user.id), 20, Duration::from_secs(3600))?;
    let mut image = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::field("image", format!("upload tidak valid: {e}")))?
    {
        if field.name() == Some("image") {
            image = Some(
                field
                    .bytes()
                    .await
                    .map_err(|e| AppError::field("image", format!("upload gagal: {e}")))?,
            );
            break;
        }
    }
    let bytes =
        image.ok_or_else(|| AppError::field("image", "wajib diisi (multipart field `image`)"))?;
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    ok(scanner
        .scan(&state, user.id, &uctx.medical, bytes.to_vec())
        .await?)
}

/// Confirm (and optionally correct) a scan; creates the food log.
#[utoipa::path(
    post, path = "/ai/food-scan/{scan_id}/confirm", tag = "ai", security(("bearer" = [])),
    params(("scan_id" = Uuid, Path, description = "Scan id")),
    request_body = ConfirmRequest,
    responses(
        (status = 201, description = "Logged", body = ApiResponse<LogData>),
        (status = 404, description = "Scan not found", body = crate::error::ErrorBody),
        (status = 409, description = "Already confirmed", body = crate::error::ErrorBody),
    )
)]
async fn confirm_scan(
    State(state): State<AppState>,
    user: AuthUser,
    Path(scan_id): Path<Uuid>,
    ValidatedJson(req): ValidatedJson<ConfirmRequest>,
) -> ApiResultStatus<LogData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut errs: Vec<(String, String)> = Vec::new();
    if req.items.is_empty() || req.items.len() > 30 {
        errs.push(("items".into(), "harus 1–30 item".into()));
    }
    for (i, it) in req.items.iter().enumerate() {
        if !(5.0..=2000.0).contains(&it.grams) {
            errs.push((format!("items[{i}].grams"), "harus 5–2000".into()));
        }
    }
    if req.price_idr.is_some_and(|p| !(0..=1_000_000).contains(&p)) {
        errs.push(("price_idr".into(), "harus 0–1.000.000".into()));
    }
    let now = Utc::now();
    let eaten_at = req.eaten_at.unwrap_or(now);
    if eaten_at > now + chrono::Duration::minutes(5) {
        errs.push(("eaten_at".into(), "tidak boleh di masa depan".into()));
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }

    let scan = db::scans::get_scan(&state.db, user.id, scan_id)
        .await?
        .ok_or(AppError::NotFound("Scan"))?;
    if scan.confirmed {
        return Err(AppError::Conflict("Scan ini sudah dikonfirmasi".into()));
    }
    let ids: Vec<Uuid> = req.items.iter().map(|i| i.item_id).collect();
    let foods = db::scans::items_by_ids(&state.db, &ids).await?;
    let (mut kcal, mut protein, mut carbs, mut fat) = (0i32, 0f32, 0f32, 0f32);
    let mut names = Vec::new();
    for it in &req.items {
        let food = foods.iter().find(|f| f.id == it.item_id).ok_or_else(|| {
            AppError::field("items", format!("makanan {} tidak ditemukan", it.item_id))
        })?;
        let n = nutrition_for(food, it.grams);
        kcal += n.calories;
        protein += n.protein_g;
        carbs += n.carbs_g;
        fat += n.fat_g;
        names.push(food.name.clone());
    }
    let title = req.title.clone().unwrap_or_else(|| {
        let joined = names.join(", ");
        let t = format!("Scan: {joined}");
        t.chars().take(200).collect()
    });
    let corrections = json!({
        "original": scan.result.get("items").cloned().unwrap_or_default(),
        "confirmed": req.items.iter().map(|i| json!({"item_id": i.item_id, "grams": i.grams})).collect::<Vec<_>>(),
    });
    let local_date = eaten_at.with_timezone(&uctx.tz).date_naive();

    let mut tx = state.db.begin().await?;
    if !db::scans::mark_confirmed(&mut *tx, user.id, scan_id, &corrections).await? {
        return Err(AppError::Conflict("Scan ini sudah dikonfirmasi".into()));
    }
    let log = db::tracker::insert_log(
        &mut *tx,
        &db::tracker::NewLog {
            id: db::new_id(),
            user_id: user.id,
            eaten_at,
            local_date,
            source: "scan".into(),
            menu_id: None,
            scan_id: Some(scan_id),
            recommendation_id: None,
            title,
            price_idr: req.price_idr.unwrap_or(0),
            calories: kcal,
            protein_g: protein,
            carbs_g: carbs,
            fat_g: fat,
            meal_slot: None,
            meal_kind: None,
        },
    )
    .await?;
    tx.commit().await?;
    let totals = db::tracker::day_total(&state.db, user.id, local_date).await?;
    created(LogData {
        log: log.into(),
        day_totals: (&totals).into(),
    })
}
