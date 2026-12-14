//! Repository layer: runtime-checked sqlx queries. Enum columns are cast to/from text so no
//! custom sqlx types are needed; geography is read via `ST_X/ST_Y` and written via `ST_MakePoint`.
pub mod activity;
pub mod admin;
pub mod chat;
pub mod coverage;
pub mod education;
pub mod lokamakan;
pub mod mood;
pub mod planner;
pub mod pool;
pub mod profile;
pub mod push;
pub mod recs;
pub mod reference;
pub mod scans;
pub mod tracker;
pub mod users;

/// Default daily food budget for new accounts (the budget is normally typed per request).
pub const DEFAULT_DAILY_BUDGET_IDR: i64 = 30_000;

pub use sqlx::Error as SqlxError;
pub use sqlx::PgPool;

/// New time-ordered primary key.
pub fn new_id() -> uuid::Uuid {
    uuid::Uuid::now_v7()
}

/// `true` if the error is a unique-constraint violation (SQLSTATE 23505).
pub fn is_unique_violation(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|c| c == "23505")
}
