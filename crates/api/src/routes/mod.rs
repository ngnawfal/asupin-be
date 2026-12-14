//! Route modules. Each exposes `router()` returning an `OpenApiRouter` (paths are relative to
//! `/api/v1`, the OpenAPI document is assembled automatically from `#[utoipa::path]`).

use utoipa_axum::router::OpenApiRouter;

use crate::state::AppState;

pub mod account;
pub mod activity;
pub mod admin;
pub mod admin_deploy;
pub mod ai;
pub mod assistant;
pub mod auth;
pub mod dashboard;
pub mod education;
pub mod health;
pub mod lokamakan;
pub mod meta;
pub mod planner;
pub mod profile;
pub mod push;
pub mod recommendations;
pub mod reports;
pub mod tracker;
pub mod wellbeing;

/// All `/api/v1` routes.
pub fn v1() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(auth::router())
        .merge(meta::router())
        .merge(profile::router())
        .merge(account::router())
        .merge(dashboard::router())
        .merge(lokamakan::router())
        .merge(tracker::router())
        .merge(activity::router())
        .merge(recommendations::router())
        .merge(planner::router())
        .merge(ai::router())
        .merge(assistant::router())
        .merge(education::router())
        .merge(reports::router())
        .merge(wellbeing::router())
        .merge(push::router())
        .merge(admin::router())
}
