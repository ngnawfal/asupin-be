//! Accounts and refresh tokens.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgExecutor, PgPool};
use uuid::Uuid;

use crate::profile::{self, ProfileWrite};

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub password_hash: Option<String>,
    pub google_sub: Option<String>,
    pub display_name: Option<String>,
    pub timezone: String,
    pub consent_training: bool,
    pub created_at: DateTime<Utc>,
    /// `user` or `admin`.
    pub role: String,
}

impl UserRow {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

const USER_COLS: &str =
    "id, email, password_hash, google_sub, display_name, timezone, consent_training, created_at, role";

/// Grants the admin role to existing accounts with these emails (case-insensitive). Returns how
/// many accounts changed. Used at startup for the `ADMIN_EMAILS` bootstrap list.
pub async fn promote_admins<'e>(
    db: impl PgExecutor<'e>,
    emails: &[String],
) -> Result<u64, sqlx::Error> {
    if emails.is_empty() {
        return Ok(0);
    }
    let lowered: Vec<String> = emails.iter().map(|e| e.to_lowercase()).collect();
    sqlx::query("UPDATE users SET role = 'admin' WHERE lower(email) = ANY($1) AND role <> 'admin'")
        .bind(&lowered)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

pub struct NewAccount {
    pub id: Uuid,
    pub email: String,
    pub password_hash: Option<String>,
    pub google_sub: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RegisterError {
    #[error("email sudah terdaftar")]
    EmailTaken,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

async fn insert_account<'e>(db: impl PgExecutor<'e>, a: &NewAccount) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO users (id, email, password_hash, google_sub, display_name)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(a.id)
    .bind(&a.email)
    .bind(&a.password_hash)
    .bind(&a.google_sub)
    .bind(&a.display_name)
    .execute(db)
    .await
    .map(|_| ())
}

/// One-transaction registration: user + nutrition profile + conditions + allergies (+ first
/// weight history row). Any failure rolls everything back.
pub async fn register(
    pool: &PgPool,
    account: &NewAccount,
    profile_write: &ProfileWrite,
    conditions: &[String],
    allergies: &[String],
) -> Result<(), RegisterError> {
    let mut tx = pool.begin().await?;
    if let Err(e) = insert_account(&mut *tx, account).await {
        return Err(if crate::is_unique_violation(&e) {
            RegisterError::EmailTaken
        } else {
            e.into()
        });
    }
    profile::upsert_profile(&mut *tx, account.id, profile_write).await?;
    profile::insert_weight(&mut *tx, account.id, profile_write.weight_kg).await?;
    profile::replace_medical(&mut tx, account.id, conditions, allergies).await?;
    tx.commit().await?;
    Ok(())
}

/// Creates an account without a nutrition profile (Google sign-in; profile via nutri-setup).
pub async fn create_account(pool: &PgPool, account: &NewAccount) -> Result<(), RegisterError> {
    insert_account(pool, account).await.map_err(|e| {
        if crate::is_unique_violation(&e) {
            RegisterError::EmailTaken
        } else {
            e.into()
        }
    })
}

pub async fn find_by_email<'e>(
    db: impl PgExecutor<'e>,
    email: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {USER_COLS} FROM users WHERE lower(email) = lower($1)"
    ))
    .bind(email)
    .fetch_optional(db)
    .await
}

pub async fn find_by_id<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn find_by_google_sub<'e>(
    db: impl PgExecutor<'e>,
    sub: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {USER_COLS} FROM users WHERE google_sub = $1"
    ))
    .bind(sub)
    .fetch_optional(db)
    .await
}

/// Links a Google subject to an existing (email) account.
pub async fn link_google<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    sub: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET google_sub = $2 WHERE id = $1")
        .bind(user_id)
        .bind(sub)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn set_training_consent<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    consent: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET consent_training = $2 WHERE id = $1")
        .bind(user_id)
        .bind(consent)
        .execute(db)
        .await
        .map(|_| ())
}

/// Deletes the user and, via `ON DELETE CASCADE`, every row they own.
/// Returns the object-storage keys of their scan images so the caller can delete the objects.
pub async fn delete_account(pool: &PgPool, user_id: Uuid) -> Result<Vec<String>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT image_key FROM food_scans WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(keys)
}

/// Email domain reserved for generated guest accounts.
pub const GUEST_EMAIL_DOMAIN: &str = "guest.asupin.id";

/// Ids of guest accounts older than `hours`.
pub async fn expired_guest_ids<'e>(
    db: impl PgExecutor<'e>,
    hours: i64,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM users
         WHERE lower(email) LIKE 'guest-%@' || $1 AND created_at < now() - make_interval(hours => $2::int)",
    )
    .bind(GUEST_EMAIL_DOMAIN)
    .bind(hours)
    .fetch_all(db)
    .await
}

// ---- refresh tokens -------------------------------------------------------------------------

pub async fn insert_refresh_token<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO refresh_tokens (id, user_id, token_hash, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(crate::new_id())
    .bind(user_id)
    .bind(token_hash)
    .bind(expires_at)
    .execute(db)
    .await
    .map(|_| ())
}

/// Atomically revokes a valid (unexpired, unrevoked) refresh token and returns its owner.
/// `None` if the token is unknown, expired or already used (single-use rotation).
pub async fn consume_refresh_token<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE refresh_tokens SET revoked_at = now()
         WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now()
         RETURNING user_id",
    )
    .bind(token_hash)
    .fetch_optional(db)
    .await
}

/// Revokes one token (logout). Idempotent.
pub async fn revoke_refresh_token<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE refresh_tokens SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .execute(db)
    .await
    .map(|_| ())
}
