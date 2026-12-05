//! Food logs (dual tracker) and daily aggregates.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct LogRow {
    pub id: Uuid,
    pub eaten_at: DateTime<Utc>,
    pub local_date: NaiveDate,
    pub source: String,
    pub menu_id: Option<Uuid>,
    pub scan_id: Option<Uuid>,
    pub recommendation_id: Option<Uuid>,
    pub title: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
}

const LOG_COLS: &str = "id, eaten_at, local_date, source::text AS source, menu_id, scan_id,
    recommendation_id, title, price_idr, calories, protein_g, carbs_g, fat_g";

pub struct NewLog {
    pub id: Uuid,
    pub user_id: Uuid,
    pub eaten_at: DateTime<Utc>,
    pub local_date: NaiveDate,
    pub source: String,
    pub menu_id: Option<Uuid>,
    pub scan_id: Option<Uuid>,
    pub recommendation_id: Option<Uuid>,
    pub title: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
}

pub async fn insert_log<'e>(db: impl PgExecutor<'e>, l: &NewLog) -> Result<LogRow, sqlx::Error> {
    sqlx::query_as(&format!(
        "INSERT INTO food_logs (id, user_id, eaten_at, local_date, source, menu_id, scan_id,
            recommendation_id, title, price_idr, calories, protein_g, carbs_g, fat_g)
         VALUES ($1,$2,$3,$4,$5::log_source,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         RETURNING {LOG_COLS}"
    ))
    .bind(l.id)
    .bind(l.user_id)
    .bind(l.eaten_at)
    .bind(l.local_date)
    .bind(&l.source)
    .bind(l.menu_id)
    .bind(l.scan_id)
    .bind(l.recommendation_id)
    .bind(&l.title)
    .bind(l.price_idr)
    .bind(l.calories)
    .bind(l.protein_g)
    .bind(l.carbs_g)
    .bind(l.fat_g)
    .fetch_one(db)
    .await
}

pub async fn list_logs<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    date: NaiveDate,
) -> Result<Vec<LogRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {LOG_COLS} FROM food_logs WHERE user_id = $1 AND local_date = $2 ORDER BY eaten_at, id"
    ))
    .bind(user_id)
    .bind(date)
    .fetch_all(db)
    .await
}

pub async fn get_log<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<LogRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {LOG_COLS} FROM food_logs WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
}

pub struct LogPatch {
    pub title: Option<String>,
    pub price_idr: Option<i64>,
    pub calories: Option<i32>,
    pub protein_g: Option<f32>,
    pub carbs_g: Option<f32>,
    pub fat_g: Option<f32>,
    pub eaten_at: Option<(DateTime<Utc>, NaiveDate)>,
}

pub async fn patch_log<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
    p: &LogPatch,
) -> Result<Option<LogRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE food_logs SET
            title = COALESCE($3, title), price_idr = COALESCE($4, price_idr),
            calories = COALESCE($5, calories), protein_g = COALESCE($6, protein_g),
            carbs_g = COALESCE($7, carbs_g), fat_g = COALESCE($8, fat_g),
            eaten_at = COALESCE($9, eaten_at), local_date = COALESCE($10, local_date)
         WHERE id = $1 AND user_id = $2 RETURNING {LOG_COLS}"
    ))
    .bind(id)
    .bind(user_id)
    .bind(&p.title)
    .bind(p.price_idr)
    .bind(p.calories)
    .bind(p.protein_g)
    .bind(p.carbs_g)
    .bind(p.fat_g)
    .bind(p.eaten_at.map(|e| e.0))
    .bind(p.eaten_at.map(|e| e.1))
    .fetch_optional(db)
    .await
}

pub async fn delete_log<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM food_logs WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

#[derive(Debug, Clone, Default, FromRow)]
pub struct DayTotals {
    pub local_date: Option<NaiveDate>,
    pub entries: i64,
    pub calories: i64,
    pub protein_g: f64,
    pub carbs_g: f64,
    pub fat_g: f64,
    pub spent_idr: i64,
}

/// Per-day totals for `from..=to` (days without logs are absent).
pub async fn daily_totals<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<DayTotals>, sqlx::Error> {
    sqlx::query_as(
        "SELECT local_date, COUNT(*) AS entries, COALESCE(SUM(calories),0)::bigint AS calories,
                COALESCE(SUM(protein_g),0)::float8 AS protein_g, COALESCE(SUM(carbs_g),0)::float8 AS carbs_g,
                COALESCE(SUM(fat_g),0)::float8 AS fat_g, COALESCE(SUM(price_idr),0)::bigint AS spent_idr
         FROM food_logs WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
         GROUP BY local_date ORDER BY local_date",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await
}

/// Total for a single day (zeros when nothing logged).
pub async fn day_total<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    date: NaiveDate,
) -> Result<DayTotals, sqlx::Error> {
    Ok(daily_totals(db, user_id, date, date)
        .await?
        .into_iter()
        .next()
        .unwrap_or(DayTotals {
            local_date: Some(date),
            ..Default::default()
        }))
}
