//! Account deletion (UU PDP: right to erasure, plan §12).

use axum::{extract::State, http::StatusCode};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{auth::AuthUser, error::AppError, state::AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(delete_account))
}

/// Permanently deletes the account and all its data, including stored scan images.
#[utoipa::path(
    delete, path = "/account", tag = "account", security(("bearer" = [])),
    responses((status = 204, description = "Account deleted"))
)]
async fn delete_account(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<StatusCode, AppError> {
    let keys = db::users::delete_account(&state.db, user.id).await?;
    if let Some(scanner) = &state.scanner {
        scanner.delete_images(&keys).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
