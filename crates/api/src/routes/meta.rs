//! Public option lists for the registration form (SCR-01) and Medical Guard chips (SCR-02).

use axum::extract::State;
use domain::nutrition::{Activity, Gender};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    response::{ok, ApiResult},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(register_options))
        .routes(routes!(medical_options))
}

#[derive(Serialize, ToSchema)]
pub struct CodeLabel {
    #[schema(example = "gerd")]
    pub code: String,
    #[schema(example = "Maag / GERD")]
    pub label: String,
}

#[derive(Serialize, ToSchema)]
pub struct ActivityOption {
    #[schema(example = "light")]
    pub code: &'static str,
    pub label: &'static str,
    #[schema(example = 1.375)]
    pub factor: f64,
}

#[derive(Serialize, ToSchema)]
pub struct RegisterOptions {
    pub genders: Vec<CodeLabel>,
    pub activity_levels: Vec<ActivityOption>,
    pub medical_conditions: Vec<CodeLabel>,
    pub allergies: Vec<CodeLabel>,
}

#[derive(Serialize, ToSchema)]
pub struct MedicalOptions {
    pub medical_conditions: Vec<CodeLabel>,
    pub allergies: Vec<CodeLabel>,
}

fn convert(rows: Vec<db::reference::CodeLabel>) -> Vec<CodeLabel> {
    rows.into_iter()
        .map(|r| CodeLabel {
            code: r.code,
            label: r.label,
        })
        .collect()
}

/// Options for the registration form (public, no token).
#[utoipa::path(
    get, path = "/meta/register-options", tag = "meta",
    responses((status = 200, description = "Form options", body = crate::response::ApiResponse<RegisterOptions>))
)]
async fn register_options(State(s): State<AppState>) -> ApiResult<RegisterOptions> {
    ok(RegisterOptions {
        genders: Gender::ALL
            .iter()
            .map(|g| CodeLabel {
                code: g.as_str().into(),
                label: g.label().into(),
            })
            .collect(),
        activity_levels: Activity::REGISTER_OPTIONS
            .iter()
            .map(|a| ActivityOption {
                code: a.as_str(),
                label: a.label(),
                factor: a.factor(),
            })
            .collect(),
        medical_conditions: convert(db::reference::medical_conditions(&s.db).await?),
        allergies: convert(db::reference::allergens(&s.db).await?),
    })
}

/// Medical condition and allergy chips (public).
#[utoipa::path(
    get, path = "/meta/medical-options", tag = "meta",
    responses((status = 200, description = "Chips", body = crate::response::ApiResponse<MedicalOptions>))
)]
async fn medical_options(State(s): State<AppState>) -> ApiResult<MedicalOptions> {
    ok(MedicalOptions {
        medical_conditions: convert(db::reference::medical_conditions(&s.db).await?),
        allergies: convert(db::reference::allergens(&s.db).await?),
    })
}
