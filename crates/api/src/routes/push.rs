//! Web Push subscriptions for meal reminders. The reminder times themselves live in
//! `PUT /profile/reminders`; this module only connects a browser to them.

use axum::{extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use validator::Validate;

use crate::{
    auth::AuthUser,
    error::AppError,
    push,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
    validation::ValidatedJson,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(vapid_key))
        .routes(routes!(subscribe, unsubscribe))
        .routes(routes!(test_push))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VapidKeyData {
    /// Pass to `pushManager.subscribe({ userVisibleOnly: true, applicationServerKey })`.
    pub public_key: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

/// The browser's `PushSubscription.toJSON()` object, sent as is.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct SubscribeRequest {
    #[validate(length(min = 10, max = 1000, message = "endpoint tidak valid"))]
    pub endpoint: String,
    pub keys: SubscriptionKeys,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UnsubscribeRequest {
    #[validate(length(min = 10, max = 1000, message = "endpoint tidak valid"))]
    pub endpoint: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TestPushData {
    /// Devices that accepted the notification.
    pub sent: usize,
}

fn require_enabled(state: &AppState) -> Result<(), AppError> {
    if push::public_key(state).is_some() {
        Ok(())
    } else {
        Err(AppError::Unavailable(
            "Notifikasi belum diaktifkan di server".into(),
        ))
    }
}

/// VAPID public key for subscribing the browser.
#[utoipa::path(
    get, path = "/push/vapid-key", tag = "push", security(("bearer" = [])),
    responses(
        (status = 200, description = "Key", body = ApiResponse<VapidKeyData>),
        (status = 503, description = "Push is not configured", body = crate::error::ErrorBody),
    )
)]
async fn vapid_key(State(state): State<AppState>, _user: AuthUser) -> ApiResult<VapidKeyData> {
    let public_key = push::public_key(&state)
        .ok_or_else(|| AppError::Unavailable("Notifikasi belum diaktifkan di server".into()))?;
    ok(VapidKeyData { public_key })
}

/// Register this browser for meal reminder notifications.
#[utoipa::path(
    post, path = "/push/subscribe", tag = "push", security(("bearer" = [])),
    request_body = SubscribeRequest,
    responses(
        (status = 204, description = "Subscribed"),
        (status = 422, description = "Invalid subscription", body = crate::error::ErrorBody),
        (status = 503, description = "Push is not configured", body = crate::error::ErrorBody),
    )
)]
async fn subscribe(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<SubscribeRequest>,
) -> Result<StatusCode, AppError> {
    require_enabled(&state)?;
    push::validate_subscription(&req.endpoint, &req.keys.p256dh, &req.keys.auth)
        .map_err(|e| AppError::field("endpoint", e.to_string()))?;
    db::push::upsert(
        &state.db,
        user.id,
        &req.endpoint,
        &req.keys.p256dh,
        &req.keys.auth,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Stop notifications on this browser.
#[utoipa::path(
    delete, path = "/push/subscribe", tag = "push", security(("bearer" = [])),
    request_body = UnsubscribeRequest,
    responses((status = 204, description = "Unsubscribed"))
)]
async fn unsubscribe(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<UnsubscribeRequest>,
) -> Result<StatusCode, AppError> {
    db::push::remove(&state.db, user.id, &req.endpoint).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Send a test notification to the signed-in user's devices.
#[utoipa::path(
    post, path = "/push/test", tag = "push", security(("bearer" = [])),
    responses(
        (status = 200, description = "Result", body = ApiResponse<TestPushData>),
        (status = 429, description = "Too many requests", body = crate::error::ErrorBody),
        (status = 503, description = "Push is not configured", body = crate::error::ErrorBody),
    )
)]
async fn test_push(State(state): State<AppState>, user: AuthUser) -> ApiResult<TestPushData> {
    require_enabled(&state)?;
    state.limiter.check(
        &format!("push-test:{}", user.id),
        5,
        std::time::Duration::from_secs(3600),
    )?;
    let sent = push::send_to_user(
        &state,
        user.id,
        "Asupin",
        "Notifikasi aktif. Pengingat makanmu akan muncul di sini.",
        "/beranda",
    )
    .await;
    ok(TestPushData { sent })
}
