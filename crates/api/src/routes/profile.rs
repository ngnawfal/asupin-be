//! Profile & Medical Guard (SCR-02, SCR-10).

use axum::extract::State;
use chrono::{NaiveDate, NaiveTime, Utc};
use domain::{
    medical::{active_rule_keys, UserMedical},
    nutrition::{self, Activity, Gender, Goal},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use validator::Validate;

use super::auth::NutritionTargetsDto;
use crate::{
    auth::AuthUser,
    ctx::{self, build_profile_write},
    error::AppError,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
    validation::ValidatedJson,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(nutri_setup))
        .routes(routes!(get_profile, patch_profile))
        .routes(routes!(put_medical))
        .routes(routes!(get_reminders, put_reminders))
}

// ---- DTOs ------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct NutriSetupRequest {
    #[schema(example = 170)]
    pub height_cm: f64,
    #[schema(example = 65)]
    pub weight_kg: f64,
    #[schema(example = "2005-03-14")]
    pub birth_date: NaiveDate,
    pub gender: Gender,
    pub activity_level: Activity,
    /// Defaults to `maintain`.
    pub goal: Option<Goal>,
    /// Defaults to the current value, or Rp30.000 for new profiles.
    pub daily_budget_idr: Option<i64>,
    /// When given, replaces the medical history; when omitted it is left untouched.
    pub medical_conditions: Option<Vec<String>>,
    pub allergies: Option<Vec<String>>,
    /// Foods the user avoids, typed freely (max 15). When given, replaces the list.
    #[schema(example = json!(["udang", "santan"]))]
    pub avoid_foods: Option<Vec<String>>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub other_conditions_note: Option<String>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct PatchProfileRequest {
    pub height_cm: Option<f64>,
    pub weight_kg: Option<f64>,
    pub birth_date: Option<NaiveDate>,
    pub activity_level: Option<Activity>,
    pub goal: Option<Goal>,
    pub daily_budget_idr: Option<i64>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub other_conditions_note: Option<String>,
    #[validate(length(min = 1, max = 100, message = "1–100 karakter"))]
    pub name: Option<String>,
    /// Allow food-scan photos to be used for model training.
    pub consent_training: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutMedicalRequest {
    #[serde(default)]
    #[schema(example = json!(["gerd"]))]
    pub medical_conditions: Vec<String>,
    #[serde(default)]
    #[schema(example = json!(["peanut"]))]
    pub allergies: Vec<String>,
    /// When given, replaces the avoided foods; when omitted they are left untouched.
    #[schema(example = json!(["udang"]))]
    pub avoid_foods: Option<Vec<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BodyDto {
    pub height_cm: f32,
    pub weight_kg: f32,
    pub birth_date: NaiveDate,
    /// Derived from `birth_date`; never stored.
    pub age: u8,
    pub gender: Gender,
    pub activity_level: Activity,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProfileData {
    pub name: Option<String>,
    pub email: String,
    /// `user` or `admin`.
    #[schema(example = "user")]
    pub role: String,
    pub body: BodyDto,
    pub goal: Goal,
    pub daily_budget_idr: i64,
    /// False while the budget is the Rp30.000 default the user never chose.
    pub daily_budget_set: bool,
    pub other_conditions_note: Option<String>,
    pub consent_training: bool,
    pub medical_conditions: Vec<String>,
    pub allergies: Vec<String>,
    /// Foods the user avoids; menus naming them (or their ingredients) are hidden.
    pub avoid_foods: Vec<String>,
    pub nutrition_targets: NutritionTargetsDto,
    pub medical_guard_rules: Vec<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MedicalData {
    pub medical_conditions: Vec<String>,
    pub allergies: Vec<String>,
    pub avoid_foods: Vec<String>,
    pub medical_guard_rules: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReminderDto {
    /// `Pagi` | `Siang` | `Malam`
    #[schema(example = "Siang")]
    pub slot: String,
    /// `HH:MM`
    #[schema(example = "12:00")]
    pub local_time: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutRemindersRequest {
    pub reminders: Vec<ReminderDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RemindersData {
    pub reminders: Vec<ReminderDto>,
}

// ---- helpers ---------------------------------------------------------------------------------

async fn validate_codes(
    state: &AppState,
    conditions: &[String],
    allergies: &[String],
) -> Result<(), AppError> {
    let mut errs = Vec::new();
    let bad_c = db::reference::unknown_conditions(&state.db, conditions).await?;
    if !bad_c.is_empty() {
        errs.push((
            "medical_conditions",
            format!("kode tidak dikenal: {}", bad_c.join(", ")),
        ));
    }
    let bad_a = db::reference::unknown_allergens(&state.db, allergies).await?;
    if !bad_a.is_empty() {
        errs.push((
            "allergies",
            format!("kode tidak dikenal: {}", bad_a.join(", ")),
        ));
    }
    match AppError::fields(errs) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Normalises, de-duplicates and caps the user's free-text avoided foods.
fn norm_avoid_foods(v: Vec<String>) -> Result<Vec<String>, AppError> {
    let mut out: Vec<String> = v
        .iter()
        .filter_map(|s| domain::medical::normalize_food_keyword(s))
        .collect();
    out.sort();
    out.dedup();
    if out.len() > domain::medical::MAX_AVOID_FOODS {
        return Err(AppError::field(
            "avoid_foods",
            format!("maksimal {} makanan", domain::medical::MAX_AVOID_FOODS),
        ));
    }
    Ok(out)
}

fn norm(v: Vec<String>) -> Vec<String> {
    let mut v: Vec<String> = v.into_iter().map(|s| s.trim().to_lowercase()).collect();
    v.sort();
    v.dedup();
    v
}

async fn profile_data(
    state: &AppState,
    user_id: uuid::Uuid,
    notice: Option<String>,
) -> Result<ProfileData, AppError> {
    let uctx = ctx::load_user_ctx(state, user_id).await?;
    let user = db::users::find_by_id(&state.db, user_id)
        .await?
        .ok_or(AppError::Unauthorized)?;
    let p = &uctx.profile;
    let today = Utc::now().with_timezone(&uctx.tz).date_naive();
    Ok(ProfileData {
        name: user.display_name,
        email: user.email,
        role: user.role,
        body: BodyDto {
            height_cm: p.height_cm,
            weight_kg: p.weight_kg,
            birth_date: p.birth_date,
            age: nutrition::age_on(p.birth_date, today),
            gender: p.gender,
            activity_level: p.activity,
        },
        goal: p.goal,
        daily_budget_idr: p.daily_budget_idr,
        daily_budget_set: p.daily_budget_set,
        other_conditions_note: p.other_conditions_note.clone(),
        consent_training: user.consent_training,
        nutrition_targets: NutritionTargetsDto::from(p),
        medical_guard_rules: active_rule_keys(&state.rules(), &uctx.medical),
        medical_conditions: uctx.medical.conditions,
        allergies: uctx.medical.allergens,
        avoid_foods: uctx.medical.avoid_foods,
        notice,
    })
}

// ---- handlers --------------------------------------------------------------------------------

/// Create or fully recompute the nutrition profile (BMR/TDEE/macros).
#[utoipa::path(
    post, path = "/profile/nutri-setup", tag = "profile", security(("bearer" = [])),
    request_body = NutriSetupRequest,
    responses(
        (status = 200, description = "Profile saved", body = ApiResponse<ProfileData>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn nutri_setup(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<NutriSetupRequest>,
) -> ApiResult<ProfileData> {
    let existing = db::profile::get_profile(&state.db, user.id).await?;
    let u = db::users::find_by_id(&state.db, user.id)
        .await?
        .ok_or(AppError::Unauthorized)?;
    let today = Utc::now()
        .with_timezone(&ctx::parse_tz(&u.timezone))
        .date_naive();
    let conditions = req.medical_conditions.clone().map(norm);
    let allergies = req.allergies.clone().map(norm);
    let avoid_foods = req.avoid_foods.clone().map(norm_avoid_foods).transpose()?;
    validate_codes(
        &state,
        conditions.as_deref().unwrap_or_default(),
        allergies.as_deref().unwrap_or_default(),
    )
    .await?;
    let budget = req
        .daily_budget_idr
        .or(existing.as_ref().map(|p| p.daily_budget_idr))
        .unwrap_or(db::DEFAULT_DAILY_BUDGET_IDR);
    let note = match &req.other_conditions_note {
        Some(n) => Some(n.trim().to_string()).filter(|n| !n.is_empty()),
        None => existing
            .as_ref()
            .and_then(|p| p.other_conditions_note.clone()),
    };
    let (mut write, notice) = build_profile_write(
        req.height_cm,
        req.weight_kg,
        req.birth_date,
        req.gender,
        req.activity_level,
        req.goal
            .or(existing.as_ref().map(|p| p.goal))
            .unwrap_or_default(),
        budget,
        note,
        today,
    )?;
    write.budget_set = req.daily_budget_idr.is_some();
    let cur = if conditions.is_some() != allergies.is_some() {
        Some(db::profile::get_medical(&state.db, user.id).await?)
    } else {
        None
    };
    let mut tx = state.db.begin().await?;
    db::profile::upsert_profile(&mut *tx, user.id, &write).await?;
    if existing
        .as_ref()
        .is_none_or(|p| (f64::from(p.weight_kg) - write.weight_kg).abs() > 0.05)
    {
        db::profile::insert_weight(&mut *tx, user.id, write.weight_kg).await?;
    }
    if conditions.is_some() || allergies.is_some() {
        let cur = cur.unwrap_or_default();
        db::profile::replace_medical(
            &mut tx,
            user.id,
            &conditions.unwrap_or(cur.conditions),
            &allergies.unwrap_or(cur.allergens),
        )
        .await?;
    }
    if let Some(avoid) = &avoid_foods {
        db::profile::replace_avoid_foods(&mut tx, user.id, avoid).await?;
    }
    tx.commit().await?;
    ok(profile_data(&state, user.id, notice).await?)
}

/// Current profile with medical history and targets.
#[utoipa::path(
    get, path = "/profile", tag = "profile", security(("bearer" = [])),
    responses(
        (status = 200, description = "Profile", body = ApiResponse<ProfileData>),
        (status = 409, description = "PROFILE_REQUIRED", body = crate::error::ErrorBody),
    )
)]
async fn get_profile(State(state): State<AppState>, user: AuthUser) -> ApiResult<ProfileData> {
    ok(profile_data(&state, user.id, None).await?)
}

/// Partial update (weight, budget, goal, ...); targets are recomputed.
#[utoipa::path(
    patch, path = "/profile", tag = "profile", security(("bearer" = [])),
    request_body = PatchProfileRequest,
    responses(
        (status = 200, description = "Updated profile", body = ApiResponse<ProfileData>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn patch_profile(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<PatchProfileRequest>,
) -> ApiResult<ProfileData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let p = &uctx.profile;
    let note = match &req.other_conditions_note {
        Some(n) => Some(n.trim().to_string()).filter(|n| !n.is_empty()),
        None => p.other_conditions_note.clone(),
    };
    let weight = req.weight_kg.unwrap_or(f64::from(p.weight_kg));
    let (mut write, notice) = build_profile_write(
        req.height_cm.unwrap_or(f64::from(p.height_cm)),
        weight,
        req.birth_date.unwrap_or(p.birth_date),
        p.gender,
        req.activity_level.unwrap_or(p.activity),
        req.goal.unwrap_or(p.goal),
        req.daily_budget_idr.unwrap_or(p.daily_budget_idr),
        note,
        uctx.local_today(),
    )?;
    write.budget_set = req.daily_budget_idr.is_some();
    let mut tx = state.db.begin().await?;
    db::profile::upsert_profile(&mut *tx, user.id, &write).await?;
    if (f64::from(p.weight_kg) - weight).abs() > 0.05 {
        db::profile::insert_weight(&mut *tx, user.id, weight).await?;
    }
    if let Some(name) = &req.name {
        sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1")
            .bind(user.id)
            .bind(name.trim())
            .execute(&mut *tx)
            .await?;
    }
    if let Some(c) = req.consent_training {
        db::users::set_training_consent(&mut *tx, user.id, c).await?;
    }
    tx.commit().await?;
    ok(profile_data(&state, user.id, notice).await?)
}

/// Replace the medical-condition and allergy lists.
#[utoipa::path(
    put, path = "/profile/medical", tag = "profile", security(("bearer" = [])),
    request_body = PutMedicalRequest,
    responses(
        (status = 200, description = "Saved", body = ApiResponse<MedicalData>),
        (status = 422, description = "Unknown codes", body = crate::error::ErrorBody),
    )
)]
async fn put_medical(
    State(state): State<AppState>,
    user: AuthUser,
    axum::Json(req): axum::Json<PutMedicalRequest>,
) -> ApiResult<MedicalData> {
    let conditions = norm(req.medical_conditions);
    let allergies = norm(req.allergies);
    let avoid_foods = req.avoid_foods.map(norm_avoid_foods).transpose()?;
    validate_codes(&state, &conditions, &allergies).await?;
    let mut tx = state.db.begin().await?;
    db::profile::replace_medical(&mut tx, user.id, &conditions, &allergies).await?;
    if let Some(avoid) = &avoid_foods {
        db::profile::replace_avoid_foods(&mut tx, user.id, avoid).await?;
    }
    tx.commit().await?;
    let avoid_foods = match avoid_foods {
        Some(a) => a,
        None => {
            db::profile::get_medical(&state.db, user.id)
                .await?
                .avoid_foods
        }
    };
    let medical = UserMedical {
        conditions,
        allergens: allergies,
        avoid_foods,
    };
    ok(MedicalData {
        medical_guard_rules: active_rule_keys(&state.rules(), &medical),
        medical_conditions: medical.conditions,
        allergies: medical.allergens,
        avoid_foods: medical.avoid_foods,
    })
}

fn reminders_dto(rows: Vec<db::profile::Reminder>) -> RemindersData {
    RemindersData {
        reminders: rows
            .into_iter()
            .map(|r| ReminderDto {
                slot: r.slot,
                local_time: r.local_time.format("%H:%M").to_string(),
                enabled: r.enabled,
            })
            .collect(),
    }
}

/// Meal reminder settings.
#[utoipa::path(
    get, path = "/profile/reminders", tag = "profile", security(("bearer" = [])),
    responses((status = 200, description = "Reminders", body = ApiResponse<RemindersData>))
)]
async fn get_reminders(State(state): State<AppState>, user: AuthUser) -> ApiResult<RemindersData> {
    ok(reminders_dto(
        db::profile::get_reminders(&state.db, user.id).await?,
    ))
}

/// Replace meal reminders (one per slot).
#[utoipa::path(
    put, path = "/profile/reminders", tag = "profile", security(("bearer" = [])),
    request_body = PutRemindersRequest,
    responses((status = 200, description = "Saved", body = ApiResponse<RemindersData>))
)]
async fn put_reminders(
    State(state): State<AppState>,
    user: AuthUser,
    axum::Json(req): axum::Json<PutRemindersRequest>,
) -> ApiResult<RemindersData> {
    let mut rows = Vec::new();
    let mut errs: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, r) in req.reminders.iter().enumerate() {
        if !["Pagi", "Siang", "Malam"].contains(&r.slot.as_str()) {
            errs.push((
                format!("reminders[{i}].slot"),
                "harus Pagi, Siang, atau Malam".into(),
            ));
        } else if !seen.insert(r.slot.clone()) {
            errs.push((format!("reminders[{i}].slot"), "slot duplikat".into()));
        }
        match NaiveTime::parse_from_str(&r.local_time, "%H:%M") {
            Ok(t) => rows.push(db::profile::Reminder {
                slot: r.slot.clone(),
                local_time: t,
                enabled: r.enabled,
            }),
            Err(_) => errs.push((format!("reminders[{i}].local_time"), "format HH:MM".into())),
        }
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    let mut tx = state.db.begin().await?;
    db::profile::replace_reminders(&mut tx, user.id, &rows).await?;
    tx.commit().await?;
    ok(reminders_dto(
        db::profile::get_reminders(&state.db, user.id).await?,
    ))
}
