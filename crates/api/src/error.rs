//! `AppError` → JSON error envelope (plan §2):
//! `{ "status": "error", "error": { "code", "message", "fields"?, "details"? } }`.

use std::collections::BTreeMap;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use serde_json::{json, Value};
use utoipa::ToSchema;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("validation failed")]
    Validation(BTreeMap<String, String>),
    #[error("{0}")]
    ValidationMessage(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("{0} tidak ditemukan")]
    NotFound(&'static str),
    #[error("{0}")]
    Conflict(String),
    /// The account exists but has no nutrition profile yet (e.g. Google sign-in).
    #[error("profil gizi belum dilengkapi")]
    ProfileRequired,
    #[error("terlalu banyak permintaan")]
    RateLimited,
    #[error("{message}")]
    Infeasible { message: String, details: Value },
    #[error("layanan tidak tersedia: {0}")]
    Unavailable(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    /// Single-field validation error.
    pub fn field(name: &str, message: impl Into<String>) -> Self {
        let mut m = BTreeMap::new();
        m.insert(name.to_string(), message.into());
        AppError::Validation(m)
    }

    /// Several field errors; empty input yields `None`.
    pub fn fields<I, K, V>(errs: I) -> Option<Self>
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let m: BTreeMap<String, String> = errs
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        (!m.is_empty()).then_some(AppError::Validation(m))
    }
}

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    #[schema(example = "error")]
    pub status: &'static str,
    pub error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    /// `VALIDATION_ERROR`, `UNAUTHORIZED`, `FORBIDDEN`, `NOT_FOUND`, `CONFLICT`,
    /// `PROFILE_REQUIRED`, `RATE_LIMITED`, `INFEASIBLE_PLAN`, `UNAVAILABLE`, `INTERNAL`.
    #[schema(example = "VALIDATION_ERROR")]
    pub code: &'static str,
    pub message: String,
    /// Field name → message, present on validation errors.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(example = json!({"height_cm": "harus 100–250"}))]
    pub fields: Option<BTreeMap<String, String>>,
    /// Extra machine-readable data (e.g. `min_budget_needed_idr`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message, fields, details) = match self {
            AppError::Validation(f) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_ERROR",
                "Data yang dikirim tidak valid".to_string(),
                Some(f),
                None,
            ),
            AppError::ValidationMessage(m) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_ERROR",
                m,
                None,
                None,
            ),
            AppError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Token tidak valid atau kedaluwarsa".to_string(),
                None,
                None,
            ),
            AppError::Forbidden => (
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "Akses ditolak".to_string(),
                None,
                None,
            ),
            AppError::NotFound(what) => (
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                format!("{what} tidak ditemukan"),
                None,
                None,
            ),
            AppError::Conflict(m) => (StatusCode::CONFLICT, "CONFLICT", m, None, None),
            AppError::ProfileRequired => (
                StatusCode::CONFLICT,
                "PROFILE_REQUIRED",
                "Lengkapi profil gizi dulu lewat /profile/nutri-setup".to_string(),
                None,
                None,
            ),
            AppError::RateLimited => (
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                "Terlalu banyak permintaan, coba lagi sebentar".to_string(),
                None,
                None,
            ),
            AppError::Infeasible { message, details } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "INFEASIBLE_PLAN",
                message,
                None,
                Some(details),
            ),
            AppError::Unavailable(m) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "UNAVAILABLE",
                m,
                None,
                None,
            ),
            AppError::Db(e) => {
                tracing::error!(error = %e, "database error");
                internal()
            }
            AppError::Internal(e) => {
                tracing::error!(error = ?e, "internal error");
                internal()
            }
        };
        let body = ErrorBody {
            status: "error",
            error: ErrorDetail {
                code,
                message,
                fields,
                details,
            },
        };
        (status, Json(json!(body))).into_response()
    }
}

type Parts = (
    StatusCode,
    &'static str,
    String,
    Option<BTreeMap<String, String>>,
    Option<Value>,
);

fn internal() -> Parts {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        "Terjadi kesalahan pada server".to_string(),
        None,
        None,
    )
}
