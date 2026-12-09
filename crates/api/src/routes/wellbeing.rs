//! Digital wellbeing: mood/stress check-ins and the weekly wellbeing score.
//!
//! The score itself is part of `GET /reports/weekly` (`wellbeing`); this module owns the check-ins.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use crate::{
    auth::AuthUser,
    ctx,
    error::AppError,
    response::{created, ok, ApiResponse, ApiResult, ApiResultStatus},
    state::AppState,
    validation::ValidatedJson,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create_checkin, list_checkins))
        .routes(routes!(delete_checkin))
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CheckinRequest {
    /// 1 (very low) to 5 (very good).
    #[validate(range(min = 1, max = 5, message = "harus 1–5"))]
    #[schema(example = 4)]
    pub mood: i16,
    /// 1 (calm) to 5 (very stressed). Optional.
    #[validate(range(min = 1, max = 5, message = "harus 1–5"))]
    #[schema(example = 2)]
    pub stress: Option<i16>,
    /// Free note, up to 200 characters.
    #[validate(length(max = 200, message = "maks 200 karakter"))]
    pub note: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckinDto {
    pub id: Uuid,
    pub date: NaiveDate,
    pub mood: i16,
    pub stress: Option<i16>,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<db::mood::MoodRow> for CheckinDto {
    fn from(r: db::mood::MoodRow) -> Self {
        Self {
            id: r.id,
            date: r.local_date,
            mood: r.mood,
            stress: r.stress,
            note: r.note,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckinsData {
    /// Newest first.
    pub checkins: Vec<CheckinDto>,
    /// Mean mood over the returned window (1–5), `null` when empty.
    pub avg_mood: Option<f64>,
    /// `true` once the user has checked in today (the app can hide its prompt).
    pub checked_in_today: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListQuery {
    /// Window size in days ending today (1–90, default 14).
    pub days: Option<i64>,
}

/// Record how you feel right now (one tap: mood 1–5, optional stress and short note).
#[utoipa::path(
    post, path = "/wellbeing/mood", tag = "wellbeing", security(("bearer" = [])),
    request_body = CheckinRequest,
    responses(
        (status = 201, description = "Saved", body = ApiResponse<CheckinDto>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn create_checkin(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<CheckinRequest>,
) -> ApiResultStatus<CheckinDto> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let note = req.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let row = db::mood::insert(
        &state.db,
        user.id,
        uctx.local_today(),
        req.mood,
        req.stress,
        note,
    )
    .await?;
    created(row.into())
}

/// Recent check-ins, newest first.
#[utoipa::path(
    get, path = "/wellbeing/mood", tag = "wellbeing", security(("bearer" = [])),
    params(ListQuery),
    responses((status = 200, description = "Check-ins", body = ApiResponse<CheckinsData>))
)]
async fn list_checkins(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<CheckinsData> {
    let days = q.days.unwrap_or(14);
    if !(1..=90).contains(&days) {
        return Err(AppError::field("days", "harus 1–90"));
    }
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let today = uctx.local_today();
    let rows = db::mood::list(
        &state.db,
        user.id,
        today - ChronoDuration::days(days - 1),
        today,
    )
    .await?;
    let avg_mood = (!rows.is_empty()).then(|| {
        let m = rows.iter().map(|r| f64::from(r.mood)).sum::<f64>() / rows.len() as f64;
        (m * 10.0).round() / 10.0
    });
    let checked_in_today = rows.iter().any(|r| r.local_date == today);
    ok(CheckinsData {
        checkins: rows.into_iter().map(Into::into).collect(),
        avg_mood,
        checked_in_today,
    })
}

/// Delete one check-in.
#[utoipa::path(
    delete, path = "/wellbeing/mood/{id}", tag = "wellbeing", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Check-in id")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "Not found", body = crate::error::ErrorBody))
)]
async fn delete_checkin(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if db::mood::delete(&state.db, user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound("Check-in"))
    }
}
