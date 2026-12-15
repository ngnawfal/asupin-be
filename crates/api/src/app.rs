//! Router assembly: `/api/v1` routes, health, docs, middleware.

use std::{sync::Arc, time::Duration};

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderName, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use tower_http::{
    catch_panic::CatchPanicLayer,
    cors::CorsLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};
use utoipa::{
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

use crate::{routes, state::AppState};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Asupin API",
        version = "0.1.0",
        description = "REST API for the Asupin mobile app. Success: `{status:\"success\",data}`; error: `{status:\"error\",error:{code,message,fields?}}`."
    ),
    modifiers(&BearerAuth),
    tags(
        (name = "auth"), (name = "meta"), (name = "profile"), (name = "account"),
        (name = "dashboard"), (name = "lokamakan"), (name = "tracker"), (name = "activity"),
        (name = "recommendations"), (name = "planner"), (name = "ai"),
        (name = "education"), (name = "reports"), (name = "wellbeing"), (name = "push"),
        (name = "admin")
    )
)]
pub struct ApiDoc;

struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .build(),
            ),
        );
    }
}

/// Builds the OpenAPI document and the `/api/v1` router.
pub fn api_parts(state: &AppState) -> (Router, utoipa::openapi::OpenApi) {
    let (router, openapi) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .nest("/api/v1", routes::v1())
        .split_for_parts();
    (router.with_state(state.clone()), openapi)
}

pub fn build_app(state: AppState) -> Router {
    let cfg = state.config.clone();
    let (api, openapi) = api_parts(&state);

    let mut app = Router::new()
        .merge(api)
        .merge(routes::health::router().with_state(state.clone()));

    if cfg.enable_docs {
        let docs = Router::new().merge(SwaggerUi::new("/docs").url("/openapi.json", openapi));
        // Local env without credentials leaves docs open; config validation requires
        // credentials everywhere else (and refuses docs in production).
        app = if cfg.docs_basic_user.is_empty() {
            app.merge(docs)
        } else {
            let creds = Arc::new((cfg.docs_basic_user.clone(), cfg.docs_basic_password.clone()));
            app.merge(docs.layer(middleware::from_fn_with_state(creds, docs_basic_auth)))
        };
    }

    let request_id = HeaderName::from_static("x-request-id");
    let mut app = app
        .layer(DefaultBodyLimit::max(6 * 1024 * 1024))
        .layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(30)))
        .layer(PropagateRequestIdLayer::new(request_id.clone()))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
                let id = req
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("-");
                tracing::info_span!("http", method = %req.method(), uri = %req.uri().path(), request_id = %id)
            }),
        )
        .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
        .layer(CatchPanicLayer::new());

    if !cfg.cors_origins.is_empty() {
        let origins: Vec<HeaderValue> = cfg
            .cors_origins
            .iter()
            .filter_map(|o| o.parse().ok())
            .collect();
        app = app.layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
        );
    }

    app.fallback(|| async {
        (
            StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({
                "status": "error",
                "error": { "code": "NOT_FOUND", "message": "Endpoint tidak ditemukan" }
            })),
        )
    })
}

/// HTTP Basic auth for the documentation endpoints (constant-time credential comparison).
async fn docs_basic_auth(
    State(creds): State<Arc<(String, String)>>,
    req: Request,
    next: Next,
) -> Response {
    let expected = format!("{}:{}", creds.0, creds.1);
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
        .and_then(|b| STANDARD.decode(b.trim()).ok())
        .is_some_and(|given| constant_time_eq(&given, expected.as_bytes()));
    if ok {
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Basic realm=\"asupin-docs\"")],
        )
            .into_response()
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn compares_bytes() {
        assert!(constant_time_eq(b"user:pass", b"user:pass"));
        assert!(!constant_time_eq(b"user:pass", b"user:pasS"));
        assert!(!constant_time_eq(b"user:pass", b"user:pass2"));
        assert!(!constant_time_eq(b"", b"x"));
    }
}
