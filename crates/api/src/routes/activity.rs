//! Physical activity tracking (Strava-style GPS run recorder, manual logging) and
//! nutrition-surplus exercise recommendations with Exercise Medical Guard.

use axum::extract::{Path, Query, State};
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Timelike, Utc};
use db::activity::{ActivitySessionRow, NewActivitySession};
use domain::activity::{
    estimate_calories_burned, pace_and_speed, process_gps_points, recommend_exercise,
    ActivityType, ExerciseOption, ExerciseRecommendInput, KmSplit, TrackPoint,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    ctx,
    dto::r1,
    error::AppError,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

const ACTIVITY_DISCLAIMER: &str = "Estimasi kalori terbakar memakai standar MET dan berat badan profil. Hentikan olahraga bila merasa pusing, nyeri dada, atau tidak nyaman.";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(recommendation))
        .routes(routes!(list_sessions, create_session))
        .routes(routes!(get_session, delete_session))
}

// ---- DTOs -----------------------------------------------------------------------------------

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityRecommendationDto {
    pub date: NaiveDate,
    /// `surplus_calories` | `surplus_macro` | `daily_active` | `balanced`
    pub status: &'static str,
    pub headline: String,
    pub summary: String,
    pub consumed_kcal: i64,
    pub burned_today_kcal: i64,
    pub net_kcal: i64,
    pub target_kcal: i64,
    pub calorie_surplus_kcal: i64,
    pub carbs_surplus_g: f32,
    pub fat_surplus_g: f32,
    pub burn_target_kcal: i32,
    pub today_sessions: i64,
    pub today_distance_km: f32,
    pub today_duration_sec: i64,
    pub medical_notes: Vec<String>,
    pub options: Vec<ExerciseOption>,
    pub disclaimer: &'static str,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateActivityRequest {
    pub activity_type: ActivityType,
    /// `"gps"` | `"manual"` (defaults to `"gps"` when route_points has ≥ 2 points).
    pub source: Option<String>,
    pub title: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    /// Total elapsed duration in seconds (10s – 12h).
    pub duration_sec: u32,
    /// Active moving duration in seconds (defaults to `duration_sec`).
    pub moving_sec: Option<u32>,
    /// Manual distance in meters (used when no GPS route is provided).
    pub distance_m: Option<f64>,
    pub elevation_gain_m: Option<f64>,
    #[serde(default)]
    pub route_points: Vec<TrackPoint>,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListActivityQuery {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivitySessionDto {
    pub id: Uuid,
    pub local_date: NaiveDate,
    pub activity_type: String,
    pub activity_label: String,
    pub source: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub duration_sec: i32,
    pub moving_sec: i32,
    pub distance_m: f64,
    pub distance_km: f32,
    pub elevation_gain_m: f64,
    pub avg_pace_sec_per_km: Option<f64>,
    pub avg_speed_kmh: Option<f64>,
    pub calories_burned: i32,
    pub route_points: Vec<TrackPoint>,
    pub splits: Vec<KmSplit>,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityAggregateDto {
    pub total_sessions: i64,
    pub total_distance_km: f32,
    pub total_calories_burned: i64,
    pub total_duration_sec: i64,
    pub today_sessions: i64,
    pub today_distance_km: f32,
    pub today_calories_burned: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityListData {
    pub items: Vec<ActivitySessionDto>,
    pub summary: ActivityAggregateDto,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeletedActivityDto {
    pub deleted: bool,
    pub id: Uuid,
}

fn row_to_dto(r: ActivitySessionRow, max_points: Option<usize>) -> ActivitySessionDto {
    let act_type = r
        .activity_type
        .parse::<ActivityType>()
        .unwrap_or(ActivityType::Run);
    let mut route_points: Vec<TrackPoint> =
        serde_json::from_value(r.route_points).unwrap_or_default();
    if let Some(cap) = max_points {
        if route_points.len() > cap && cap >= 2 {
            let last = route_points.len() - 1;
            route_points = (0..cap)
                .map(|i| route_points[(i * last) / (cap - 1)].clone())
                .collect();
        }
    }
    let splits: Vec<KmSplit> = serde_json::from_value(r.splits).unwrap_or_default();
    let distance_km = ((r.distance_m / 1000.0) * 100.0).round() as f32 / 100.0;
    ActivitySessionDto {
        id: r.id,
        local_date: r.local_date,
        activity_type: r.activity_type,
        activity_label: act_type.label_id().to_owned(),
        source: r.source,
        title: r.title,
        started_at: r.started_at,
        ended_at: r.ended_at,
        duration_sec: r.duration_sec,
        moving_sec: r.moving_sec,
        distance_m: r.distance_m,
        distance_km,
        elevation_gain_m: r.elevation_gain_m,
        avg_pace_sec_per_km: r.avg_pace_sec_per_km,
        avg_speed_kmh: r.avg_speed_kmh,
        calories_burned: r.calories_burned,
        route_points,
        splits,
        location_label: r.location_label,
        notes: r.notes,
    }
}

fn default_session_title(act: ActivityType, local_hour: u32) -> String {
    let part = match local_hour {
        4..=10 => "Pagi",
        11..=14 => "Siang",
        15..=18 => "Sore",
        _ => "Malam",
    };
    format!("{} {}", act.label_id(), part)
}

/// Shared helper for Dashboard & Activity routes to compute today's recommendation.
pub async fn build_recommendation(
    state: &AppState,
    uctx: &ctx::UserCtx,
) -> Result<ActivityRecommendationDto, AppError> {
    let today = uctx.local_today();
    let food = db::tracker::day_total(&state.db, uctx.user_id, today).await?;
    let burned = db::activity::day_burned(&state.db, uctx.user_id, today).await?;

    let p = &uctx.profile;
    let rec = recommend_exercise(&ExerciseRecommendInput {
        weight_kg: f64::from(p.weight_kg),
        height_cm: f64::from(p.height_cm),
        goal: p.goal,
        activity_level: p.activity,
        conditions: &uctx.medical.conditions,
        target_kcal: i64::from(p.target_kcal),
        target_carbs_g: f64::from(p.target_carbs_g),
        target_fat_g: f64::from(p.target_fat_g),
        consumed_kcal: food.calories,
        consumed_carbs_g: food.carbs_g,
        consumed_fat_g: food.fat_g,
        burned_today_kcal: burned.calories_burned,
    });

    Ok(ActivityRecommendationDto {
        date: today,
        status: rec.status,
        headline: rec.headline,
        summary: rec.summary,
        consumed_kcal: food.calories,
        burned_today_kcal: burned.calories_burned,
        net_kcal: rec.net_kcal,
        target_kcal: i64::from(p.target_kcal),
        calorie_surplus_kcal: rec.calorie_surplus_kcal,
        carbs_surplus_g: rec.carbs_surplus_g,
        fat_surplus_g: rec.fat_surplus_g,
        burn_target_kcal: rec.burn_target_kcal,
        today_sessions: burned.sessions,
        today_distance_km: r1((burned.distance_m / 1000.0) as f32),
        today_duration_sec: burned.duration_sec,
        medical_notes: rec.medical_notes,
        options: rec.options,
        disclaimer: ACTIVITY_DISCLAIMER,
    })
}

// ---- Handlers -------------------------------------------------------------------------------

/// Personalized exercise recommendation based on today's calorie/macro surplus and Medical Guard.
#[utoipa::path(
    get, path = "/activity/recommendation", tag = "activity", security(("bearer" = [])),
    responses(
        (status = 200, description = "Recommendation", body = ApiResponse<ActivityRecommendationDto>),
        (status = 409, description = "PROFILE_REQUIRED", body = crate::error::ErrorBody),
    )
)]
async fn recommendation(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<ActivityRecommendationDto> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    ok(build_recommendation(&state, &uctx).await?)
}

/// Record a new GPS or manual activity session.
#[utoipa::path(
    post, path = "/activity/sessions", tag = "activity", security(("bearer" = [])),
    request_body = CreateActivityRequest,
    responses(
        (status = 200, description = "Created session", body = ApiResponse<ActivitySessionDto>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn create_session(
    State(state): State<AppState>,
    user: AuthUser,
    axum::Json(req): axum::Json<CreateActivityRequest>,
) -> ApiResult<ActivitySessionDto> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;

    let mut errs: Vec<(String, String)> = Vec::new();
    if !(10..=43_200).contains(&req.duration_sec) {
        errs.push((
            "duration_sec".into(),
            "Durasi harus antara 10 detik hingga 12 jam".into(),
        ));
    }
    if req.route_points.len() > 20_000 {
        errs.push((
            "route_points".into(),
            "Terlalu banyak titik GPS (maks 20.000 titik)".into(),
        ));
    }
    if let Some(d) = req.distance_m {
        if !d.is_finite() || !(0.0..=300_000.0).contains(&d) {
            errs.push(("distance_m".into(), "Jarak tidak valid (0–300 km)".into()));
        }
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }

    let ended_at = req.ended_at.unwrap_or_else(Utc::now);
    let started_at = req
        .started_at
        .unwrap_or_else(|| ended_at - ChronoDuration::seconds(i64::from(req.duration_sec)));
    let local_started = started_at.with_timezone(&uctx.tz);
    let local_date = local_started.date_naive();

    let moving_sec = req
        .moving_sec
        .unwrap_or(req.duration_sec)
        .clamp(1, req.duration_sec);

    let (source, distance_m, elevation_gain_m, stored_points, splits) =
        if req.route_points.len() >= 2 {
            let processed = process_gps_points(&req.route_points, req.activity_type);
            let dist = if processed.distance_m >= 5.0 {
                processed.distance_m
            } else {
                req.distance_m.unwrap_or(0.0).max(0.0)
            };
            let elev = if processed.elevation_gain_m > 0.0 {
                processed.elevation_gain_m
            } else {
                req.elevation_gain_m.unwrap_or(0.0).clamp(0.0, 15_000.0)
            };
            let src = match req.source.as_deref() {
                Some("strava") => "strava",
                Some("manual") => "manual",
                _ => "gps",
            };
            (
                src.to_owned(),
                dist,
                elev,
                processed.filtered_points,
                processed.splits,
            )
        } else {
            let src = match req.source.as_deref() {
                Some("strava") => "strava",
                Some("gps") => "gps",
                _ => "manual",
            };
            let dist = req.distance_m.unwrap_or(0.0).max(0.0);
            let elev = req.elevation_gain_m.unwrap_or(0.0).clamp(0.0, 15_000.0);
            (src.to_owned(), dist, elev, Vec::new(), Vec::new())
        };

    let (avg_pace_sec_per_km, avg_speed_kmh) = pace_and_speed(distance_m, moving_sec);
    let calories_burned = estimate_calories_burned(
        req.activity_type,
        f64::from(uctx.profile.weight_kg),
        moving_sec,
        distance_m,
    );

    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>())
        .unwrap_or_else(|| default_session_title(req.activity_type, local_started.hour()));

    let location_label = req
        .location_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>());
    let notes = req
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(500).collect::<String>());

    let row = db::activity::insert_session(
        &state.db,
        &NewActivitySession {
            id: db::new_id(),
            user_id: user.id,
            local_date,
            activity_type: req.activity_type.as_str().to_owned(),
            source,
            title,
            started_at,
            ended_at,
            duration_sec: req.duration_sec as i32,
            moving_sec: moving_sec as i32,
            distance_m,
            elevation_gain_m,
            avg_pace_sec_per_km,
            avg_speed_kmh,
            calories_burned,
            route_points: serde_json::to_value(&stored_points).unwrap_or_else(|_| serde_json::json!([])),
            splits: serde_json::to_value(&splits).unwrap_or_else(|_| serde_json::json!([])),
            location_label,
            notes,
        },
    )
    .await?;

    ok(row_to_dto(row, None))
}

/// Lists user activity sessions with aggregate summary.
#[utoipa::path(
    get, path = "/activity/sessions", tag = "activity", security(("bearer" = [])),
    params(ListActivityQuery),
    responses((status = 200, description = "Sessions", body = ApiResponse<ActivityListData>))
)]
async fn list_sessions(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<ListActivityQuery>,
) -> ApiResult<ActivityListData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let today = uctx.local_today();
    let limit = q.limit.unwrap_or(30).clamp(1, 100);
    let rows = db::activity::list_sessions(&state.db, user.id, q.from, q.to, limit).await?;
    let today_burned = db::activity::day_burned(&state.db, user.id, today).await?;

    let total_sessions = rows.len() as i64;
    let total_distance_m: f64 = rows.iter().map(|r| r.distance_m).sum();
    let total_calories_burned: i64 = rows.iter().map(|r| i64::from(r.calories_burned)).sum();
    let total_duration_sec: i64 = rows.iter().map(|r| i64::from(r.duration_sec)).sum();

    // Keep up to 180 points per session in list response so Share Card & preview work immediately.
    let items = rows.into_iter().map(|r| row_to_dto(r, Some(180))).collect();

    ok(ActivityListData {
        items,
        summary: ActivityAggregateDto {
            total_sessions,
            total_distance_km: ((total_distance_m / 1000.0) * 100.0).round() as f32 / 100.0,
            total_calories_burned,
            total_duration_sec,
            today_sessions: today_burned.sessions,
            today_distance_km: ((today_burned.distance_m / 1000.0) * 100.0).round() as f32 / 100.0,
            today_calories_burned: today_burned.calories_burned,
        },
    })
}

/// Gets full detail of one activity session including high-res route points and km splits.
#[utoipa::path(
    get, path = "/activity/sessions/{id}", tag = "activity", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Session id")),
    responses(
        (status = 200, description = "Session detail", body = ApiResponse<ActivitySessionDto>),
        (status = 404, description = "Not found", body = crate::error::ErrorBody),
    )
)]
async fn get_session(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<ActivitySessionDto> {
    let row = db::activity::get_session(&state.db, user.id, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Sesi aktivitas tidak ditemukan"))?;
    ok(row_to_dto(row, None))
}

/// Deletes one activity session owned by the caller.
#[utoipa::path(
    delete, path = "/activity/sessions/{id}", tag = "activity", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Session id")),
    responses(
        (status = 200, description = "Deleted", body = ApiResponse<DeletedActivityDto>),
        (status = 404, description = "Not found", body = crate::error::ErrorBody),
    )
)]
async fn delete_session(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<DeletedActivityDto> {
    let deleted = db::activity::delete_session(&state.db, user.id, id).await?;
    if !deleted {
        return Err(AppError::NotFound("Sesi aktivitas tidak ditemukan"));
    }
    ok(DeletedActivityDto { deleted: true, id })
}
