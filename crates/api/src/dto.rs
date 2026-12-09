//! DTOs shared by several route modules.

use domain::medical::{GuardWarning, MenuAssessment};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Rounds to one decimal (nutrition values are shown with 1 decimal, plan §2).
pub fn r1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NutritionDto {
    #[schema(example = 540)]
    pub calories: i32,
    #[schema(example = 34.0)]
    pub protein_g: f32,
    #[schema(example = 62.0)]
    pub carbs_g: f32,
    #[schema(example = 14.0)]
    pub fat_g: f32,
}

impl NutritionDto {
    pub fn new(calories: i32, protein_g: f32, carbs_g: f32, fat_g: f32) -> Self {
        Self {
            calories,
            protein_g: r1(protein_g),
            carbs_g: r1(carbs_g),
            fat_g: r1(fat_g),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WarningDto {
    #[schema(example = "avoid_spicy")]
    pub rule_key: String,
    /// Condition or allergen code that triggered it.
    #[schema(example = "gerd")]
    pub condition: String,
    pub message: String,
    /// `exclude` | `penalize` | `warn`
    pub action: String,
}

impl From<&GuardWarning> for WarningDto {
    fn from(w: &GuardWarning) -> Self {
        Self {
            rule_key: w.rule_key.clone(),
            condition: w.condition.clone(),
            message: w.message.clone(),
            action: match w.action {
                domain::medical::GuardAction::Exclude => "exclude",
                domain::medical::GuardAction::Penalize => "penalize",
                domain::medical::GuardAction::Warn => "warn",
            }
            .to_string(),
        }
    }
}

pub fn warnings(a: &MenuAssessment) -> Vec<WarningDto> {
    a.warnings.iter().map(WarningDto::from).collect()
}

/// Google Maps link for a place: the source's own link when it has one, else a pin at the
/// coordinates (works without any API key).
pub fn maps_url(lat: f64, lng: f64, stored: Option<&str>) -> String {
    match stored {
        Some(u) if u.starts_with("https://") => u.to_string(),
        _ => format!("https://www.google.com/maps/search/?api=1&query={lat:.6},{lng:.6}"),
    }
}

/// Shown when any returned item comes from OpenStreetMap-derived data (ODbL attribution).
pub const OSM_ATTRIBUTION: &str = "Sebagian data tempat makan © kontributor OpenStreetMap (ODbL).";

pub const DISCLAIMER: &str = domain::medical::DISCLAIMER;
