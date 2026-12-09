//! Web Push subscriptions (one row per browser endpoint).

use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct Subscription {
    pub id: Uuid,
    pub user_id: Uuid,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// Registers or re-assigns an endpoint (the same browser may sign in as another user).
pub async fn upsert<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO push_subscriptions (id, user_id, endpoint, p256dh, auth)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (endpoint) DO UPDATE SET user_id = EXCLUDED.user_id, p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth",
    )
    .bind(crate::new_id())
    .bind(user_id)
    .bind(endpoint)
    .bind(p256dh)
    .bind(auth)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn remove<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    endpoint: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM push_subscriptions WHERE user_id = $1 AND endpoint = $2")
        .bind(user_id)
        .bind(endpoint)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

pub async fn for_user<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Vec<Subscription>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, user_id, endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
}

/// Drops an endpoint the push service reported as gone (HTTP 404/410).
pub async fn remove_endpoint<'e>(
    db: impl PgExecutor<'e>,
    endpoint: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM push_subscriptions WHERE endpoint = $1")
        .bind(endpoint)
        .execute(db)
        .await
        .map(|_| ())
}

/// Enabled meal reminders in `(after, upto]` (local wall-clock) for users who have at least one
/// push subscription. Returns `(user_id, slot)`.
pub async fn due_reminders<'e>(
    db: impl PgExecutor<'e>,
    after: chrono::NaiveTime,
    upto: chrono::NaiveTime,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.user_id, r.slot FROM meal_reminders r
         WHERE r.enabled AND r.local_time > $1 AND r.local_time <= $2
           AND EXISTS (SELECT 1 FROM push_subscriptions s WHERE s.user_id = r.user_id)",
    )
    .bind(after)
    .bind(upto)
    .fetch_all(db)
    .await
}
