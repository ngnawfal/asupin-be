//! Physical activity tracking (Strava-style GPS run recorder, manual logging) and
//! nutrition-surplus exercise recommendations with Exercise Medical Guard.

use std::time::Duration;

use axum::extract::{Path, Query, State};
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Timelike, Utc};
use db::activity::{ActivityRouteRow, ActivitySessionRow, NewActivityRoute, NewActivitySession};
use domain::activity::{
    estimate_calories_burned, haversine_m, pace_and_speed, process_gps_points, recommend_exercise,
    ActivityType, ExerciseOption, ExerciseRecommendInput, KmSplit, TrackPoint,
    MAX_STORED_ROUTE_POINTS,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use crate::{
    auth::AuthUser,
    ctx,
    dto::r1,
    error::AppError,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
    validation::ValidatedJson,
};

fn km_r2(meters: f64) -> f32 {
    let v = ((meters.max(0.0) / 1000.0) * 100.0).round() as f32 / 100.0;
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

const ACTIVITY_DISCLAIMER: &str = "Estimasi kalori terbakar memakai standar MET dan berat badan profil. Hentikan olahraga bila merasa pusing, nyeri dada, atau tidak nyaman.";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(recommendation))
        .routes(routes!(list_sessions, create_session))
        .routes(routes!(get_session, delete_session))
        .routes(routes!(snap_route))
        .routes(routes!(list_routes, create_route))
        .routes(routes!(delete_route))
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

#[derive(Debug, Deserialize, Validate, ToSchema)]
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

/// Pure helper that computes today's exercise recommendation from already-loaded daily totals.
pub fn build_recommendation_from_totals(
    uctx: &ctx::UserCtx,
    today: NaiveDate,
    food: &db::tracker::DayTotals,
    burned: &db::activity::DayBurned,
) -> ActivityRecommendationDto {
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

    ActivityRecommendationDto {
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
    }
}

/// Shared helper for Dashboard & Activity routes to compute today's recommendation.
pub async fn build_recommendation(
    state: &AppState,
    uctx: &ctx::UserCtx,
) -> Result<ActivityRecommendationDto, AppError> {
    let today = uctx.local_today();
    let (food, burned) = tokio::try_join!(
        db::tracker::day_total(&state.db, uctx.user_id, today),
        db::activity::day_burned(&state.db, uctx.user_id, today),
    )?;
    Ok(build_recommendation_from_totals(uctx, today, &food, &burned))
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
    ValidatedJson(req): ValidatedJson<CreateActivityRequest>,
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
    if let (Some(s), Some(e)) = (req.started_at, req.ended_at) {
        if s > e {
            errs.push(("started_at".into(), "Waktu mulai harus sebelum waktu selesai".into()));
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
            total_distance_km: km_r2(total_distance_m),
            total_calories_burned,
            total_duration_sec,
            today_sessions: today_burned.sessions,
            today_distance_km: km_r2(today_burned.distance_m),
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
        .ok_or(AppError::NotFound("Sesi aktivitas"))?;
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
        return Err(AppError::NotFound("Sesi aktivitas"));
    }
    ok(DeletedActivityDto { deleted: true, id })
}

// ---- Custom Route Builder & OSRM Snap-to-Road -----------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RouteCoord {
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RouteSnapRequest {
    pub waypoints: Vec<RouteCoord>,
    /// `"foot"` | `"bike"` (defaults to `"foot"`). Not called `profile`: the production WAF
    /// (ModSecurity CRS) rejects any JSON body carrying that key with a 403.
    pub mode: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RouteSnapResponse {
    pub snapped: bool,
    pub distance_m: f64,
    pub route_points: Vec<RouteCoord>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateRouteRequest {
    pub name: String,
    pub activity_type: ActivityType,
    /// `"road"` | `"freehand"`
    pub routing_mode: Option<String>,
    pub waypoints: Vec<RouteCoord>,
    #[serde(default)]
    pub route_points: Vec<RouteCoord>,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityRouteDto {
    pub id: Uuid,
    pub name: String,
    pub activity_type: String,
    pub activity_label: String,
    pub routing_mode: String,
    pub distance_m: f64,
    pub distance_km: f32,
    pub estimated_sec: i32,
    pub estimated_kcal: i32,
    pub waypoints: Vec<RouteCoord>,
    pub route_points: Vec<RouteCoord>,
    pub location_label: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityRouteListData {
    pub items: Vec<ActivityRouteDto>,
}

fn polyline_distance_m(pts: &[RouteCoord]) -> f64 {
    pts.windows(2)
        .map(|w| haversine_m(w[0].lat, w[0].lng, w[1].lat, w[1].lng))
        .sum()
}

fn downsample_coords(pts: &[RouteCoord], max_pts: usize) -> Vec<RouteCoord> {
    if pts.len() <= max_pts || max_pts < 2 {
        return pts.to_vec();
    }
    let last = pts.len() - 1;
    (0..max_pts)
        .map(|i| pts[(i * last) / (max_pts - 1)].clone())
        .collect()
}

fn valid_coord(c: &RouteCoord) -> bool {
    c.lat.is_finite()
        && c.lng.is_finite()
        && (-90.0..=90.0).contains(&c.lat)
        && (-180.0..=180.0).contains(&c.lng)
}

fn route_row_to_dto(r: ActivityRouteRow) -> ActivityRouteDto {
    let act = r
        .activity_type
        .parse::<ActivityType>()
        .unwrap_or(ActivityType::Jog);
    let waypoints: Vec<RouteCoord> = serde_json::from_value(r.waypoints).unwrap_or_default();
    let route_points: Vec<RouteCoord> = serde_json::from_value(r.route_points).unwrap_or_default();
    let distance_km = ((r.distance_m / 1000.0) * 100.0).round() as f32 / 100.0;
    ActivityRouteDto {
        id: r.id,
        name: r.name,
        activity_type: r.activity_type,
        activity_label: act.label_id().to_owned(),
        routing_mode: r.routing_mode,
        distance_m: r.distance_m,
        distance_km,
        estimated_sec: r.estimated_sec,
        estimated_kcal: r.estimated_kcal,
        waypoints,
        route_points,
        location_label: r.location_label,
        notes: r.notes,
        created_at: r.created_at,
    }
}

/// Snaps user-placed map waypoints onto real streets/footpaths via FOSSGIS OSRM routing (with
/// automatic straight-line fallback when the external router is slow or unreachable).
#[utoipa::path(
    post, path = "/activity/route-snap", tag = "activity", security(("bearer" = [])),
    request_body = RouteSnapRequest,
    responses(
        (status = 200, description = "Snapped route polyline", body = ApiResponse<RouteSnapResponse>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn snap_route(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<RouteSnapRequest>,
) -> ApiResult<RouteSnapResponse> {
    state.limiter.check(
        &format!("route-snap:{}", user.id),
        30,
        Duration::from_secs(60),
    )?;
    let clean: Vec<RouteCoord> = req.waypoints.into_iter().filter(valid_coord).collect();
    if clean.len() < 2 || clean.len() > 40 {
        let errs: Vec<(String, String)> = vec![(
            "waypoints".into(),
            "Pilih minimal 2 dan maksimal 40 titik rute".into(),
        )];
        if let Some(e) = AppError::fields(errs) {
            return Err(e);
        }
    }

    // The public router.project-osrm.org demo only has the *car* network whatever profile is in the
    // URL, so it never finds footpaths or mountain trails. FOSSGIS runs real foot and bike
    // profiles on OSM data (paths, tracks and steps included); their URL segment is always
    // "driving" because each instance serves a single profile.
    let instance = match req.mode.as_deref() {
        Some("bike") | Some("cycle") | Some("cycling") => "routed-bike",
        _ => "routed-foot",
    };

    let coords_param = clean
        .iter()
        .map(|c| format!("{:.6},{:.6}", c.lng, c.lat))
        .collect::<Vec<_>>()
        .join(";");
    let url = format!(
        "https://routing.openstreetmap.de/{instance}/route/v1/driving/{coords_param}?overview=full&geometries=geojson"
    );

    #[derive(Deserialize)]
    struct OsrmGeom {
        coordinates: Vec<[f64; 2]>,
    }
    #[derive(Deserialize)]
    struct OsrmRoute {
        distance: f64,
        geometry: OsrmGeom,
    }
    #[derive(Deserialize)]
    struct OsrmResp {
        routes: Option<Vec<OsrmRoute>>,
    }

    let osrm = state
        .http
        .get(&url)
        .header("User-Agent", "asupin-api/0.1")
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    if let Ok(resp) = osrm {
        if resp.status().is_success() {
            if let Ok(parsed) = resp.json::<OsrmResp>().await {
                if let Some(route) = parsed.routes.and_then(|mut r| r.drain(..).next()) {
                    let pts: Vec<RouteCoord> = route
                        .geometry
                        .coordinates
                        .into_iter()
                        .map(|[lng, lat]| RouteCoord { lat, lng })
                        .filter(valid_coord)
                        .collect();
                    if pts.len() >= 2 {
                        let down = downsample_coords(&pts, MAX_STORED_ROUTE_POINTS);
                        return ok(RouteSnapResponse {
                            snapped: true,
                            distance_m: (route.distance * 10.0).round() / 10.0,
                            route_points: down,
                        });
                    }
                }
            }
        }
    }

    let fallback_dist = (polyline_distance_m(&clean) * 10.0).round() / 10.0;
    ok(RouteSnapResponse {
        snapped: false,
        distance_m: fallback_dist,
        route_points: clean,
    })
}

/// Saves a custom user-drawn route for reuse and live GPS guidance.
#[utoipa::path(
    post, path = "/activity/routes", tag = "activity", security(("bearer" = [])),
    request_body = CreateRouteRequest,
    responses(
        (status = 200, description = "Saved route", body = ApiResponse<ActivityRouteDto>),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn create_route(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<CreateRouteRequest>,
) -> ApiResult<ActivityRouteDto> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut errs: Vec<(String, String)> = Vec::new();
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        errs.push(("name".into(), "Nama rute wajib diisi (maks 120 karakter)".into()));
    }
    if req.waypoints.len() > 200 {
        errs.push(("waypoints".into(), "Terlalu banyak titik rute (maks 200)".into()));
    }
    if req.route_points.len() > 5_000 {
        errs.push(("route_points".into(), "Terlalu banyak koordinat rute (maks 5.000)".into()));
    }
    let waypoints: Vec<RouteCoord> = req.waypoints.into_iter().filter(valid_coord).collect();
    let raw_route: Vec<RouteCoord> = if req.route_points.len() >= 2 {
        req.route_points.into_iter().filter(valid_coord).collect()
    } else {
        waypoints.clone()
    };
    if raw_route.len() < 2 {
        errs.push(("route_points".into(), "Rute minimal memiliki 2 titik di peta".into()));
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }

    let distance_m = (polyline_distance_m(&raw_route) * 10.0).round() / 10.0;
    let stored_route = downsample_coords(&raw_route, MAX_STORED_ROUTE_POINTS);
    let stored_waypoints = downsample_coords(&waypoints, 60);

    let speed_kmh = req.activity_type.typical_speed_kmh().max(4.5);
    let estimated_sec = (((distance_m / 1000.0) / speed_kmh) * 3600.0)
        .round()
        .clamp(30.0, 43_200.0) as u32;
    let estimated_kcal = estimate_calories_burned(
        req.activity_type,
        f64::from(uctx.profile.weight_kg),
        estimated_sec,
        distance_m,
    );

    let routing_mode = match req.routing_mode.as_deref() {
        Some("freehand") => "freehand",
        _ => "road",
    };

    let row = db::activity::insert_route(
        &state.db,
        &NewActivityRoute {
            id: db::new_id(),
            user_id: user.id,
            name: name.to_owned(),
            activity_type: req.activity_type.as_str().to_owned(),
            routing_mode: routing_mode.to_owned(),
            distance_m,
            estimated_sec: estimated_sec as i32,
            estimated_kcal,
            waypoints: serde_json::to_value(&stored_waypoints).unwrap_or_else(|_| serde_json::json!([])),
            route_points: serde_json::to_value(&stored_route).unwrap_or_else(|_| serde_json::json!([])),
            location_label: req
                .location_label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(120).collect()),
            notes: req
                .notes
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(400).collect()),
        },
    )
    .await?;

    ok(route_row_to_dto(row))
}

/// Lists saved custom routes owned by the caller.
#[utoipa::path(
    get, path = "/activity/routes", tag = "activity", security(("bearer" = [])),
    responses((status = 200, description = "Saved routes", body = ApiResponse<ActivityRouteListData>))
)]
async fn list_routes(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<ActivityRouteListData> {
    let rows = db::activity::list_routes(&state.db, user.id, 50).await?;
    ok(ActivityRouteListData {
        items: rows.into_iter().map(route_row_to_dto).collect(),
    })
}

/// Deletes one saved custom route owned by the caller.
#[utoipa::path(
    delete, path = "/activity/routes/{id}", tag = "activity", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Route id")),
    responses(
        (status = 200, description = "Deleted", body = ApiResponse<DeletedActivityDto>),
        (status = 404, description = "Not found", body = crate::error::ErrorBody),
    )
)]
async fn delete_route(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<DeletedActivityDto> {
    let deleted = db::activity::delete_route(&state.db, user.id, id).await?;
    if !deleted {
        return Err(AppError::NotFound("Rute"));
    }
    ok(DeletedActivityDto { deleted: true, id })
}
