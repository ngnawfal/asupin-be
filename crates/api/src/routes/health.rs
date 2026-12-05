//! Liveness and readiness (root level, not under `/api/v1`).

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "success", "data": { "status": "ok" } }))
}

/// Checks the database; the food-scan model is reported when configured.
async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();
    let scan = match &state.scanner {
        None => json!("disabled"),
        Some(s) => json!(if s.health().await { "ok" } else { "down" }),
    };
    let scan_ok = scan != json!("down");
    let ok = db_ok && scan_ok;
    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(json!({
            "status": if ok { "success" } else { "error" },
            "data": { "database": if db_ok { "ok" } else { "down" }, "food_scan": scan }
        })),
    )
}
