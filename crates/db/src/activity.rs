//! Activity session persistence and daily burned-calorie aggregates.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct ActivitySessionRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub local_date: NaiveDate,
    pub activity_type: String,
    pub source: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub duration_sec: i32,
    pub moving_sec: i32,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub avg_pace_sec_per_km: Option<f64>,
    pub avg_speed_kmh: Option<f64>,
    pub calories_burned: i32,
    pub route_points: Value,
    pub splits: Value,
    pub location_label: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

const COLS: &str = "id, user_id, local_date, activity_type, source, title, started_at, ended_at,
    duration_sec, moving_sec, distance_m, elevation_gain_m, avg_pace_sec_per_km, avg_speed_kmh,
    calories_burned, route_points, splits, location_label, notes, created_at";

pub struct NewActivitySession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub local_date: NaiveDate,
    pub activity_type: String,
    pub source: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub duration_sec: i32,
    pub moving_sec: i32,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub avg_pace_sec_per_km: Option<f64>,
    pub avg_speed_kmh: Option<f64>,
    pub calories_burned: i32,
    pub route_points: Value,
    pub splits: Value,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

pub async fn insert_session<'e>(
    db: impl PgExecutor<'e>,
    s: &NewActivitySession,
) -> Result<ActivitySessionRow, sqlx::Error> {
    sqlx::query_as(&format!(
        "INSERT INTO activity_sessions (
            id, user_id, local_date, activity_type, source, title, started_at, ended_at,
            duration_sec, moving_sec, distance_m, elevation_gain_m, avg_pace_sec_per_km,
            avg_speed_kmh, calories_burned, route_points, splits, location_label, notes
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)
        RETURNING {COLS}"
    ))
    .bind(s.id)
    .bind(s.user_id)
    .bind(s.local_date)
    .bind(&s.activity_type)
    .bind(&s.source)
    .bind(&s.title)
    .bind(s.started_at)
    .bind(s.ended_at)
    .bind(s.duration_sec)
    .bind(s.moving_sec)
    .bind(s.distance_m)
    .bind(s.elevation_gain_m)
    .bind(s.avg_pace_sec_per_km)
    .bind(s.avg_speed_kmh)
    .bind(s.calories_burned)
    .bind(&s.route_points)
    .bind(&s.splits)
    .bind(&s.location_label)
    .bind(&s.notes)
    .fetch_one(db)
    .await
}

pub async fn list_sessions<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    limit: i64,
) -> Result<Vec<ActivitySessionRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLS} FROM activity_sessions
         WHERE user_id = $1
           AND ($2::date IS NULL OR local_date >= $2)
           AND ($3::date IS NULL OR local_date <= $3)
         ORDER BY started_at DESC, id DESC
         LIMIT $4"
    ))
    .bind(user_id)
    .bind(from)
    .bind(to)
    .bind(limit.clamp(1, 100))
    .fetch_all(db)
    .await
}

pub async fn get_session<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<ActivitySessionRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLS} FROM activity_sessions WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
}

pub async fn delete_session<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM activity_sessions WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

#[derive(Debug, Clone, Default, FromRow)]
pub struct DayBurned {
    pub local_date: Option<NaiveDate>,
    pub sessions: i64,
    pub calories_burned: i64,
    pub distance_m: f64,
    pub duration_sec: i64,
}

/// Per-day burned totals for `from..=to`.
pub async fn daily_burned<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<DayBurned>, sqlx::Error> {
    sqlx::query_as(
        "SELECT local_date,
                COUNT(*)::bigint AS sessions,
                COALESCE(SUM(calories_burned), 0)::bigint AS calories_burned,
                COALESCE(SUM(distance_m), 0)::float8 AS distance_m,
                COALESCE(SUM(duration_sec), 0)::bigint AS duration_sec
         FROM activity_sessions
         WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
         GROUP BY local_date
         ORDER BY local_date",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await
}

/// Total burned for a single day (zeros when no sessions logged).
pub async fn day_burned<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    date: NaiveDate,
) -> Result<DayBurned, sqlx::Error> {
    Ok(daily_burned(db, user_id, date, date)
        .await?
        .into_iter()
        .next()
        .unwrap_or(DayBurned {
            local_date: Some(date),
            ..Default::default()
        }))
}

// ---- Saved custom routes (Route Builder) ----------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct ActivityRouteRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub activity_type: String,
    pub routing_mode: String,
    pub distance_m: f64,
    pub estimated_sec: i32,
    pub estimated_kcal: i32,
    pub waypoints: Value,
    pub route_points: Value,
    pub location_label: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

const ROUTE_COLS: &str = "id, user_id, name, activity_type, routing_mode, distance_m,
    estimated_sec, estimated_kcal, waypoints, route_points, location_label, notes, created_at";

pub struct NewActivityRoute {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub activity_type: String,
    pub routing_mode: String,
    pub distance_m: f64,
    pub estimated_sec: i32,
    pub estimated_kcal: i32,
    pub waypoints: Value,
    pub route_points: Value,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

pub async fn insert_route<'e>(
    db: impl PgExecutor<'e>,
    r: &NewActivityRoute,
) -> Result<ActivityRouteRow, sqlx::Error> {
    sqlx::query_as(&format!(
        "INSERT INTO activity_routes (
            id, user_id, name, activity_type, routing_mode, distance_m,
            estimated_sec, estimated_kcal, waypoints, route_points, location_label, notes
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
        RETURNING {ROUTE_COLS}"
    ))
    .bind(r.id)
    .bind(r.user_id)
    .bind(&r.name)
    .bind(&r.activity_type)
    .bind(&r.routing_mode)
    .bind(r.distance_m)
    .bind(r.estimated_sec)
    .bind(r.estimated_kcal)
    .bind(&r.waypoints)
    .bind(&r.route_points)
    .bind(&r.location_label)
    .bind(&r.notes)
    .fetch_one(db)
    .await
}

pub async fn list_routes<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<ActivityRouteRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {ROUTE_COLS} FROM activity_routes
         WHERE user_id = $1
         ORDER BY created_at DESC, id DESC
         LIMIT $2"
    ))
    .bind(user_id)
    .bind(limit.clamp(1, 50))
    .fetch_all(db)
    .await
}

pub async fn delete_route<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM activity_routes WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}
