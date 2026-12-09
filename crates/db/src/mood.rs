//! Mood / stress check-ins.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct MoodRow {
    pub id: Uuid,
    pub local_date: NaiveDate,
    pub mood: i16,
    pub stress: Option<i16>,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Per-day means for the report.
#[derive(Debug, Clone, FromRow)]
pub struct MoodDayRow {
    pub local_date: NaiveDate,
    pub mood: f64,
    pub stress: Option<f64>,
}

pub async fn insert<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    local_date: NaiveDate,
    mood: i16,
    stress: Option<i16>,
    note: Option<&str>,
) -> Result<MoodRow, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO mood_checkins (id, user_id, local_date, mood, stress, note)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, local_date, mood, stress, note, created_at",
    )
    .bind(crate::new_id())
    .bind(user_id)
    .bind(local_date)
    .bind(mood)
    .bind(stress)
    .bind(note)
    .fetch_one(db)
    .await
}

/// Newest first, between two dates inclusive.
pub async fn list<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<MoodRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, local_date, mood, stress, note, created_at FROM mood_checkins
         WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
         ORDER BY local_date DESC, created_at DESC",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await
}

pub async fn daily_means<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<MoodDayRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT local_date, AVG(mood)::float8 AS mood, AVG(stress)::float8 AS stress
         FROM mood_checkins WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
         GROUP BY local_date ORDER BY local_date",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await
}

/// `true` when a row existed (and belonged to the user).
pub async fn delete<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM mood_checkins WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}
