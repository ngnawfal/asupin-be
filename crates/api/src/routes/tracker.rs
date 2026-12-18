//! Dual tracker: food logs (plan §10).

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use crate::{
    auth::AuthUser,
    ctx,
    dto::{r1, NutritionDto},
    error::AppError,
    response::{created, ok, ApiResponse, ApiResult, ApiResultStatus},
    state::AppState,
    validation::ValidatedJson,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create_log))
        .routes(routes!(list_logs))
        .routes(routes!(patch_log, delete_log))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogSource {
    Manual,
    Menu,
    Scan,
    Plan,
}

impl LogSource {
    fn as_str(self) -> &'static str {
        match self {
            LogSource::Manual => "manual",
            LogSource::Menu => "menu",
            LogSource::Scan => "scan",
            LogSource::Plan => "plan",
        }
    }
}

/// Waktu makan chosen by the user. `auto` means "derive from the clock".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MealSlotPick {
    Auto,
    Pagi,
    Siang,
    Malam,
}

impl MealSlotPick {
    fn stored(self) -> Option<String> {
        match self {
            MealSlotPick::Auto => None,
            MealSlotPick::Pagi => Some("pagi".into()),
            MealSlotPick::Siang => Some("siang".into()),
            MealSlotPick::Malam => Some("malam".into()),
        }
    }
}

/// Jenis makanan chosen by the user. `auto` means "derive from calories".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MealKindPick {
    Auto,
    Berat,
    Camilan,
}

impl MealKindPick {
    fn stored(self) -> Option<String> {
        match self {
            MealKindPick::Auto => None,
            MealKindPick::Berat => Some("berat".into()),
            MealKindPick::Camilan => Some("camilan".into()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NutritionInput {
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateLogRequest {
    pub source: LogSource,
    /// Required for `source=menu`; nutrition and default price come from the menu.
    pub menu_id: Option<Uuid>,
    /// Required for `source=scan`.
    pub scan_id: Option<Uuid>,
    /// `request_id` of the recommendation this came from (records the user's choice).
    pub recommendation_id: Option<Uuid>,
    #[validate(length(min = 1, max = 200, message = "1–200 karakter"))]
    pub title: Option<String>,
    /// Price actually paid; defaults to the menu price.
    pub price_idr: Option<i64>,
    /// Required for `manual`, `scan` and `plan`; ignored for `menu`.
    pub nutrition: Option<NutritionInput>,
    /// Portions eaten for `source=menu` (0.25–5, default 1).
    pub portion_multiplier: Option<f32>,
    /// RFC 3339; defaults to now.
    pub eaten_at: Option<DateTime<Utc>>,
    /// Waktu makan; omitted or `auto` = derived from `eaten_at`.
    pub meal_slot: Option<MealSlotPick>,
    /// Jenis makanan; omitted or `auto` = derived from calories.
    pub meal_kind: Option<MealKindPick>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct PatchLogRequest {
    #[validate(length(min = 1, max = 200, message = "1–200 karakter"))]
    pub title: Option<String>,
    pub price_idr: Option<i64>,
    pub nutrition: Option<NutritionInput>,
    pub eaten_at: Option<DateTime<Utc>>,
    /// Omitted = unchanged; `auto` = back to derived from the clock.
    pub meal_slot: Option<MealSlotPick>,
    /// Omitted = unchanged; `auto` = back to derived from calories.
    pub meal_kind: Option<MealKindPick>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct LogsQuery {
    /// `YYYY-MM-DD` in the user's timezone; defaults to today.
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogDto {
    pub id: Uuid,
    pub eaten_at: DateTime<Utc>,
    pub local_date: NaiveDate,
    pub source: String,
    pub menu_id: Option<Uuid>,
    pub scan_id: Option<Uuid>,
    pub title: String,
    pub price_idr: i64,
    pub nutrition: NutritionDto,
    /// `pagi` | `siang` | `malam` when chosen by the user; `null` = automatic.
    pub meal_slot: Option<String>,
    /// `berat` | `camilan` when chosen by the user; `null` = automatic.
    pub meal_kind: Option<String>,
}

impl From<db::tracker::LogRow> for LogDto {
    fn from(l: db::tracker::LogRow) -> Self {
        Self {
            id: l.id,
            eaten_at: l.eaten_at,
            local_date: l.local_date,
            source: l.source,
            menu_id: l.menu_id,
            scan_id: l.scan_id,
            title: l.title,
            price_idr: l.price_idr,
            nutrition: NutritionDto::new(l.calories, l.protein_g, l.carbs_g, l.fat_g),
            meal_slot: l.meal_slot,
            meal_kind: l.meal_kind,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TotalsDto {
    pub entries: i64,
    pub calories: i64,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
    pub spent_idr: i64,
}

impl From<&db::tracker::DayTotals> for TotalsDto {
    fn from(t: &db::tracker::DayTotals) -> Self {
        Self {
            entries: t.entries,
            calories: t.calories,
            protein_g: r1(t.protein_g as f32),
            carbs_g: r1(t.carbs_g as f32),
            fat_g: r1(t.fat_g as f32),
            spent_idr: t.spent_idr,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogData {
    pub log: LogDto,
    /// Totals of the log's day after this change.
    pub day_totals: TotalsDto,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogsData {
    pub date: NaiveDate,
    pub logs: Vec<LogDto>,
    pub totals: TotalsDto,
}

fn check_nutrition(n: &NutritionInput, errs: &mut Vec<(String, String)>) {
    if !(0..=5000).contains(&n.calories) {
        errs.push(("nutrition.calories".into(), "harus 0–5000".into()));
    }
    for (k, v) in [
        ("protein_g", n.protein_g),
        ("carbs_g", n.carbs_g),
        ("fat_g", n.fat_g),
    ] {
        if !(0.0..=500.0).contains(&v) || v.is_nan() {
            errs.push((format!("nutrition.{k}"), "harus 0–500".into()));
        }
    }
}

fn check_price(p: i64, errs: &mut Vec<(String, String)>) {
    if !(0..=1_000_000).contains(&p) {
        errs.push(("price_idr".into(), "harus 0–1.000.000".into()));
    }
}

/// Log a meal. For `menu` the server uses the menu's nutrition (clients cannot override it).
#[utoipa::path(
    post, path = "/tracker/log", tag = "tracker", security(("bearer" = [])),
    request_body = CreateLogRequest,
    responses(
        (status = 201, description = "Logged", body = ApiResponse<LogData>),
        (status = 404, description = "Menu/scan not found", body = crate::error::ErrorBody),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn create_log(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<CreateLogRequest>,
) -> ApiResultStatus<LogData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut errs: Vec<(String, String)> = Vec::new();
    if let Some(p) = req.price_idr {
        check_price(p, &mut errs);
    }
    let now = Utc::now();
    let eaten_at = req.eaten_at.unwrap_or(now);
    if eaten_at > now + chrono::Duration::minutes(5) {
        errs.push(("eaten_at".into(), "tidak boleh di masa depan".into()));
    }

    let (title, price, calories, protein, carbs, fat, menu_id, scan_id);
    match req.source {
        LogSource::Menu => {
            let mid = req
                .menu_id
                .ok_or_else(|| AppError::field("menu_id", "wajib untuk source=menu"))?;
            let mult = req.portion_multiplier.unwrap_or(1.0);
            if !(0.25..=5.0).contains(&mult) {
                errs.push(("portion_multiplier".into(), "harus 0.25–5".into()));
            }
            if let Some(e) = AppError::fields(errs) {
                return Err(e);
            }
            let m = db::lokamakan::get_menu(&state.db, mid)
                .await?
                .ok_or(AppError::NotFound("Menu"))?;
            title = req.title.clone().unwrap_or_else(|| m.name.clone());
            price = req.price_idr.unwrap_or(m.price_idr);
            calories = (m.calories as f32 * mult).round() as i32;
            protein = m.protein_g * mult;
            carbs = m.carbs_g * mult;
            fat = m.fat_g * mult;
            menu_id = Some(mid);
            scan_id = None;
        }
        src => {
            let n = req
                .nutrition
                .as_ref()
                .ok_or_else(|| AppError::field("nutrition", "wajib untuk source ini"))?;
            check_nutrition(n, &mut errs);
            let t = req
                .title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| AppError::field("title", "wajib untuk source ini"))?;
            if src == LogSource::Scan {
                let sid = req
                    .scan_id
                    .ok_or_else(|| AppError::field("scan_id", "wajib untuk source=scan"))?;
                if !db::scans::scan_owned(&state.db, user.id, sid).await? {
                    return Err(AppError::NotFound("Scan"));
                }
                scan_id = Some(sid);
            } else {
                scan_id = None;
            }
            if let Some(e) = AppError::fields(errs) {
                return Err(e);
            }
            title = t;
            price = req.price_idr.unwrap_or(0);
            calories = n.calories;
            protein = n.protein_g;
            carbs = n.carbs_g;
            fat = n.fat_g;
            menu_id = None;
        }
    }

    let local_date = eaten_at.with_timezone(&uctx.tz).date_naive();
    let log = db::tracker::insert_log(
        &state.db,
        &db::tracker::NewLog {
            id: db::new_id(),
            user_id: user.id,
            eaten_at,
            local_date,
            source: req.source.as_str().to_string(),
            menu_id,
            scan_id,
            recommendation_id: req.recommendation_id,
            title,
            price_idr: price,
            calories,
            protein_g: protein,
            carbs_g: carbs,
            fat_g: fat,
            meal_slot: req.meal_slot.and_then(MealSlotPick::stored),
            meal_kind: req.meal_kind.and_then(MealKindPick::stored),
        },
    )
    .await
    .map_err(|e| match &e {
        // recommendation_id referencing a missing row
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") => {
            AppError::field("recommendation_id", "tidak ditemukan")
        }
        _ => e.into(),
    })?;
    if let (Some(rid), Some(mid)) = (req.recommendation_id, menu_id) {
        // Only the owner's request is updated; a foreign/unknown id is silently ignored.
        db::recs::set_chosen(&state.db, user.id, rid, mid).await?;
    }
    let totals = db::tracker::day_total(&state.db, user.id, local_date).await?;
    created(LogData {
        log: log.into(),
        day_totals: (&totals).into(),
    })
}

/// Logs for one day with totals.
#[utoipa::path(
    get, path = "/tracker/logs", tag = "tracker", security(("bearer" = [])),
    params(LogsQuery),
    responses((status = 200, description = "Logs", body = ApiResponse<LogsData>))
)]
async fn list_logs(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<LogsQuery>,
) -> ApiResult<LogsData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let date = q.date.unwrap_or_else(|| uctx.local_today());
    let logs = db::tracker::list_logs(&state.db, user.id, date).await?;
    let totals = db::tracker::day_total(&state.db, user.id, date).await?;
    ok(LogsData {
        date,
        logs: logs.into_iter().map(LogDto::from).collect(),
        totals: (&totals).into(),
    })
}

/// Correct a log entry.
#[utoipa::path(
    patch, path = "/tracker/logs/{id}", tag = "tracker", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Log id")),
    request_body = PatchLogRequest,
    responses(
        (status = 200, description = "Updated", body = ApiResponse<LogData>),
        (status = 404, description = "Not found", body = crate::error::ErrorBody),
    )
)]
async fn patch_log(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    ValidatedJson(req): ValidatedJson<PatchLogRequest>,
) -> ApiResult<LogData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut errs = Vec::new();
    if let Some(p) = req.price_idr {
        check_price(p, &mut errs);
    }
    if let Some(n) = &req.nutrition {
        check_nutrition(n, &mut errs);
    }
    let now = Utc::now();
    if req
        .eaten_at
        .is_some_and(|e| e > now + chrono::Duration::minutes(5))
    {
        errs.push(("eaten_at".into(), "tidak boleh di masa depan".into()));
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    let patch = db::tracker::LogPatch {
        title: req.title,
        price_idr: req.price_idr,
        calories: req.nutrition.as_ref().map(|n| n.calories),
        protein_g: req.nutrition.as_ref().map(|n| n.protein_g),
        carbs_g: req.nutrition.as_ref().map(|n| n.carbs_g),
        fat_g: req.nutrition.as_ref().map(|n| n.fat_g),
        eaten_at: req
            .eaten_at
            .map(|e| (e, e.with_timezone(&uctx.tz).date_naive())),
        meal_slot: req.meal_slot.map(MealSlotPick::stored),
        meal_kind: req.meal_kind.map(MealKindPick::stored),
    };
    let log = db::tracker::patch_log(&state.db, user.id, id, &patch)
        .await?
        .ok_or(AppError::NotFound("Catatan"))?;
    let totals = db::tracker::day_total(&state.db, user.id, log.local_date).await?;
    ok(LogData {
        log: log.into(),
        day_totals: (&totals).into(),
    })
}

/// Delete a log entry.
#[utoipa::path(
    delete, path = "/tracker/logs/{id}", tag = "tracker", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Log id")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "Not found", body = crate::error::ErrorBody))
)]
async fn delete_log(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if db::tracker::delete_log(&state.db, user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound("Catatan"))
    }
}
