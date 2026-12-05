//! Survival-mode plans.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

pub async fn insert_plan<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    user_id: Uuid,
    remaining_budget_idr: i64,
    days_count: i32,
    has_rice_cooker: bool,
    plan: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO survival_plans (id, user_id, remaining_budget_idr, days_count, has_rice_cooker, plan)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(user_id)
    .bind(remaining_budget_idr)
    .bind(days_count)
    .bind(has_rice_cooker)
    .bind(plan)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn latest_plan<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<(Uuid, Value, DateTime<Utc>)>, sqlx::Error> {
    sqlx::query_as("SELECT id, plan, created_at FROM survival_plans WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1")
        .bind(user_id)
        .fetch_optional(db)
        .await
}
