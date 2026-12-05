//! Success envelope: `{ "status": "success", "data": ... }`.

use axum::{http::StatusCode, Json};
use serde::Serialize;
use utoipa::ToSchema;

use crate::error::AppError;

#[derive(Debug, Serialize, ToSchema)]
pub struct ApiResponse<T> {
    /// Always `"success"`.
    #[schema(example = "success")]
    pub status: &'static str,
    pub data: T,
}

impl<T> ApiResponse<T> {
    pub fn new(data: T) -> Self {
        Self {
            status: "success",
            data,
        }
    }
}

/// `200 OK` handler result.
pub type ApiResult<T> = Result<Json<ApiResponse<T>>, AppError>;
/// Handler result with an explicit status (e.g. `201 Created`).
pub type ApiResultStatus<T> = Result<(StatusCode, Json<ApiResponse<T>>), AppError>;

pub fn ok<T>(data: T) -> ApiResult<T> {
    Ok(Json(ApiResponse::new(data)))
}

pub fn created<T>(data: T) -> ApiResultStatus<T> {
    Ok((StatusCode::CREATED, Json(ApiResponse::new(data))))
}
