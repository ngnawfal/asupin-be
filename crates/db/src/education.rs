//! Education tips and bookmarks.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct TipRow {
    pub id: Uuid,
    pub category: String,
    pub title: String,
    pub body_md: String,
    pub read_seconds: i32,
    pub published_at: DateTime<Utc>,
    pub relevance: i32,
    pub bookmarked: bool,
}

const TIP_SELECT: &str = "
SELECT t.id, t.category, t.title, t.body_md, t.read_seconds, t.published_at,
       (CASE WHEN t.relevant_conditions && $2::text[] THEN 2 ELSE 0 END
        + CASE WHEN $3::text = ANY(t.relevant_goals) THEN 1 ELSE 0 END) AS relevance,
       EXISTS (SELECT 1 FROM tip_bookmarks b WHERE b.tip_id = t.id AND b.user_id = $1) AS bookmarked
FROM tips t";

/// Personalised list: +2 for overlapping conditions, +1 for matching goal, newest first.
pub async fn list_tips<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    conditions: &[String],
    goal: &str,
    category: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<TipRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{TIP_SELECT} WHERE ($4::text IS NULL OR t.category = $4)
         ORDER BY relevance DESC, t.published_at DESC, t.id LIMIT $5 OFFSET $6"
    ))
    .bind(user_id)
    .bind(conditions)
    .bind(goal)
    .bind(category)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
}

pub async fn bookmarked_tips<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    conditions: &[String],
    goal: &str,
) -> Result<Vec<TipRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{TIP_SELECT} JOIN tip_bookmarks tb ON tb.tip_id = t.id AND tb.user_id = $1
         ORDER BY tb.created_at DESC"
    ))
    .bind(user_id)
    .bind(conditions)
    .bind(goal)
    .fetch_all(db)
    .await
    .map(|rows: Vec<TipRow>| rows)
}

pub async fn tip_exists<'e>(db: impl PgExecutor<'e>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tips WHERE id = $1)")
        .bind(id)
        .fetch_one(db)
        .await
}

pub async fn add_bookmark<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    tip_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO tip_bookmarks (user_id, tip_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(tip_id)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn remove_bookmark<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    tip_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM tip_bookmarks WHERE user_id = $1 AND tip_id = $2")
        .bind(user_id)
        .bind(tip_id)
        .execute(db)
        .await
        .map(|_| ())
}
