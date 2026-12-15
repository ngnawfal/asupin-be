//! LokaMakan: nearby warung and menus (SCR-04, SCR-05).

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use domain::{hours::is_open_at, medical::safe_badges, recommend};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    ctx::{self, UserCtx},
    dto::{maps_url, warnings, NutritionDto, WarningDto, DISCLAIMER},
    error::AppError,
    guard::MenuTags,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

const MAX_CANDIDATES: i64 = 500;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(nearby))
        .routes(routes!(vendor_detail))
        .routes(routes!(menu_detail))
}

// ---- DTOs ------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
pub struct NearbyQuery {
    #[param(example = -6.9825)]
    pub lat: f64,
    #[param(example = 110.4093)]
    pub lng: f64,
    /// Search radius in metres (default from config, max 5000).
    pub radius_m: Option<u32>,
    /// Only vendors with a menu at or below this price (Rupiah).
    pub max_price: Option<i64>,
    /// Only menus verified safe for the caller's medical profile.
    #[serde(default)]
    pub safe_only: bool,
    /// Comma-separated filters: `high_protein` (≥20 g), `budget` (≤ Rp15.000), or a vendor type
    /// (`warteg`, `penyetan`, `warung_makan`, `katering`, `lainnya`).
    pub tags: Option<String>,
    /// Case-insensitive search in vendor and menu names.
    pub q: Option<String>,
    /// 1–50, default 20.
    pub limit: Option<usize>,
    /// Opaque cursor from `next_cursor`.
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VendorSummary {
    pub vendor_id: Uuid,
    /// `manual` (our verified data) | `osm` | `csv` | `google` | `grab`.
    pub data_source: String,
    /// GrabFood merchant id when this restaurant is also matched/enriched with GrabFood.
    pub grab_merchant_id: Option<String>,
    pub maps_url: String,
    pub name: String,
    #[schema(example = "warteg")]
    pub vendor_type: String,
    pub lat: f64,
    pub lng: f64,
    pub distance_m: u32,
    pub walk_minutes: u32,
    pub is_open_now: bool,
    pub address: Option<String>,
    pub photo_url: Option<String>,
    /// Google Maps rating (0–5), `null` when the source has none.
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    /// Google Maps category, e.g. `"Warung makan"`.
    pub category: Option<String>,
    /// Google Maps price bucket, e.g. `"Rp1–25.000"`.
    pub price_range: Option<String>,
    pub verified: bool,
    /// Cheapest matching menu.
    pub min_price_idr: i64,
    /// Matching menus at this vendor.
    pub menu_count: usize,
    /// Of those, verified safe for the caller (`medical_safe == true`).
    pub safe_menu_count: usize,
    /// Display tags such as "Aman Maag", "Tinggi Protein", "Ramah Budget".
    pub tags: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NearbyData {
    pub items: Vec<VendorSummary>,
    pub next_cursor: Option<String>,
    pub searched_radius_m: u32,
    pub attribution: Option<&'static str>,
    pub disclaimer: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MenuDto {
    pub menu_id: Uuid,
    /// Auto-estimated composition and price (not verified).
    pub is_estimate: bool,
    pub name: String,
    pub price_idr: i64,
    pub nutrition: NutritionDto,
    pub photo_url: Option<String>,
    /// `null` = unverified (menu has no ingredient data).
    pub medical_safe: Option<bool>,
    pub medical_warnings: Vec<WarningDto>,
    pub tags: Vec<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct LocationQuery {
    /// Optional: adds `distance_m` / `walk_minutes` to the response.
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VendorDetail {
    pub vendor_id: Uuid,
    pub data_source: String,
    pub grab_merchant_id: Option<String>,
    pub maps_url: String,
    pub name: String,
    pub vendor_type: String,
    pub lat: f64,
    pub lng: f64,
    pub address: Option<String>,
    pub photo_url: Option<String>,
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    pub category: Option<String>,
    pub price_range: Option<String>,
    pub description: Option<String>,
    pub verified: bool,
    pub is_open_now: bool,
    pub open_hours: Option<serde_json::Value>,
    pub distance_m: Option<u32>,
    pub walk_minutes: Option<u32>,
    pub menus: Vec<MenuDto>,
    /// Live GrabFood full menu (categories, dish photos, discounted prices) when matched to GrabFood.
    pub grab_menu: Option<crate::grab::GrabMenu>,
    pub disclaimer: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MenuComponentDto {
    pub name: String,
    pub grams: f32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MenuDetail {
    #[serde(flatten)]
    pub menu: MenuDto,
    pub vendor_id: Uuid,
    pub vendor_name: String,
    pub components: Vec<MenuComponentDto>,
    pub disclaimer: &'static str,
}

// ---- helpers ---------------------------------------------------------------------------------

fn encode_cursor(offset: usize) -> String {
    URL_SAFE_NO_PAD.encode(offset.to_string())
}

fn decode_cursor(c: &str) -> Result<usize, AppError> {
    URL_SAFE_NO_PAD
        .decode(c)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::field("cursor", "tidak valid"))
}

pub(crate) fn validate_location(lat: f64, lng: f64) -> Result<(), AppError> {
    let mut errs = Vec::new();
    if !(-11.0..=6.0).contains(&lat) {
        errs.push(("lat", "harus −11 sampai 6 (wilayah Indonesia)"));
    }
    if !(95.0..=141.0).contains(&lng) {
        errs.push(("lng", "harus 95 sampai 141 (wilayah Indonesia)"));
    }
    AppError::fields(errs).map_or(Ok(()), Err)
}

#[derive(Default)]
struct Filters {
    high_protein: bool,
    budget: bool,
    vendor_types: Vec<String>,
}

fn parse_filters(tags: Option<&str>) -> Result<Filters, AppError> {
    let mut f = Filters::default();
    for t in tags
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        match t {
            "high_protein" => f.high_protein = true,
            "budget" => f.budget = true,
            "warteg" | "penyetan" | "warung_makan" | "katering" | "lainnya" => {
                f.vendor_types.push(t.to_string())
            }
            other => {
                return Err(AppError::field(
                    "tags",
                    format!("filter tidak dikenal: {other}"),
                ))
            }
        }
    }
    Ok(f)
}

/// Maximum Medical Guard penalty still allowed under LokaMakan's `safe_only` ("Hanya Aman Medis")
/// filter. Mild portion cautions (e.g. `limit_refined_carb` = 0.3 for white rice with diabetes, or
/// single `limit_fried` = 0.2 for GERD) are kept so users with diabetes/multiple conditions still
/// see practical nearby meals, while hard exclusions (`Exclude`) and strong triggers (`>= 0.5`,
/// e.g. spicy 0.6, acidic 0.5, high sodium 0.5, high purine 0.6, saturated fat 0.5, or stacked
/// penalties) are filtered out.
const SAFE_ONLY_MAX_PENALTY: f32 = 0.5;

/// Evaluates whether a menu passes LokaMakan's `safe_only` ("Hanya Aman Medis") filter.
fn passes_safe_only(
    a: &domain::medical::MenuAssessment,
    is_estimate: bool,
    has_components: bool,
    user_has_medical: bool,
) -> bool {
    if a.is_excluded() || a.penalty >= SAFE_ONLY_MAX_PENALTY {
        return false;
    }
    if is_estimate {
        has_components || !user_has_medical
    } else {
        a.medical_safe == Some(true)
    }
}

pub(crate) fn menu_dto(
    uctx: &UserCtx,
    m: &db::lokamakan::MenuRow,
    assessment: &domain::medical::MenuAssessment,
) -> MenuDto {
    let mut tags: Vec<String> =
        recommend::display_tags(m.protein_g, m.price_idr, uctx.profile.daily_budget_idr / 2)
            .into_iter()
            .map(String::from)
            .collect();
    tags.extend(
        safe_badges(&uctx.medical, assessment)
            .into_iter()
            .map(String::from),
    );
    MenuDto {
        menu_id: m.id,
        is_estimate: m.is_estimate,
        name: m.name.clone(),
        price_idr: m.price_idr,
        nutrition: NutritionDto::new(m.calories, m.protein_g, m.carbs_g, m.fat_g),
        photo_url: m.photo_url.clone(),
        medical_safe: assessment.medical_safe,
        medical_warnings: warnings(assessment),
        tags,
    }
}

// ---- handlers --------------------------------------------------------------------------------

/// Nearby warung, nearest first, with Medical Guard summary per vendor.
#[utoipa::path(
    get, path = "/lokamakan/nearby", tag = "lokamakan", security(("bearer" = [])),
    params(NearbyQuery),
    responses(
        (status = 200, description = "Vendors", body = ApiResponse<NearbyData>),
        (status = 422, description = "Invalid query", body = crate::error::ErrorBody),
    )
)]
async fn nearby(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<NearbyQuery>,
) -> ApiResult<NearbyData> {
    validate_location(q.lat, q.lng)?;
    state.limiter.check(
        &format!("nearby:{}", user.id),
        60,
        std::time::Duration::from_secs(60),
    )?;
    let radius = q.radius_m.unwrap_or(state.config.nearby_default_radius_m);
    if !(100..=recommend::MAX_RADIUS_M).contains(&radius) {
        return Err(AppError::field("radius_m", "harus 100–5000"));
    }
    let limit = q.limit.unwrap_or(20);
    if !(1..=50).contains(&limit) {
        return Err(AppError::field("limit", "harus 1–50"));
    }
    let offset = q
        .cursor
        .as_deref()
        .map(decode_cursor)
        .transpose()?
        .unwrap_or(0);
    let filters = parse_filters(q.tags.as_deref())?;
    crate::coverage::ensure_area(&state, q.lat, q.lng, radius).await;
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let rules = state.rules();

    let query = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(q_str) = query {
        crate::coverage::ensure_query(&state, q.lat, q.lng, radius, q_str).await;
    }
    let cands = db::lokamakan::menu_candidates(
        &state.db,
        q.lat,
        q.lng,
        radius,
        q.max_price,
        query,
        MAX_CANDIDATES,
    )
    .await?;
    let ids: Vec<Uuid> = cands.iter().map(|c| c.menu_id).collect();
    let tags = MenuTags::load(&state, &ids, &uctx.medical).await?;
    let local = uctx.local_now();

    // Group by vendor, preserving nearest-first order.
    let mut order: Vec<Uuid> = Vec::new();
    let mut groups: BTreeMap<
        Uuid,
        Vec<(
            &db::lokamakan::MenuCandidate,
            domain::medical::MenuAssessment,
        )>,
    > = BTreeMap::new();
    for c in &cands {
        if !filters.vendor_types.is_empty() && !filters.vendor_types.contains(&c.vendor_type) {
            continue;
        }
        if filters.high_protein && c.protein_g < 20.0 {
            continue;
        }
        if filters.budget && c.price_idr > 15_000 {
            continue;
        }
        let a = tags.assess(&rules, &uctx.medical, c.menu_id, c.is_estimate);
        if a.is_excluded()
            || (q.safe_only
                && !passes_safe_only(
                    &a,
                    c.is_estimate,
                    tags.has_components(c.menu_id),
                    !uctx.medical.is_empty(),
                ))
        {
            continue;
        }
        if !groups.contains_key(&c.vendor_id) {
            order.push(c.vendor_id);
        }
        groups.entry(c.vendor_id).or_default().push((c, a));
    }

    let mut items: Vec<VendorSummary> = order
        .iter()
        .map(|vid| {
            let menus = &groups[vid];
            let first = menus[0].0;
            let min_price = menus.iter().map(|(c, _)| c.price_idr).min().unwrap_or(0);
            let safe_count = menus
                .iter()
                .filter(|(_, a)| a.medical_safe == Some(true))
                .count();
            let mut tags: Vec<String> = Vec::new();
            if menus.iter().any(|(c, _)| c.protein_g >= 20.0) {
                tags.push("Tinggi Protein".into());
            }
            if min_price <= 15_000 {
                tags.push("Ramah Budget".into());
            }
            for cond in &uctx.medical.conditions {
                if let Some(badge) = domain::medical::safe_badge(cond) {
                    if menus.iter().any(|(_, a)| {
                        a.medical_safe == Some(true)
                            && !a.warnings.iter().any(|w| &w.condition == cond)
                    }) {
                        tags.push(badge.into());
                    }
                }
            }
            let photo = first
                .vendor_photo
                .clone()
                .or_else(|| menus.iter().find_map(|(c, _)| c.menu_photo.clone()));
            VendorSummary {
                vendor_id: *vid,
                data_source: first.vendor_source.clone(),
                grab_merchant_id: first.grab_merchant_id.clone(),
                maps_url: maps_url(first.lat, first.lng, first.vendor_maps_url.as_deref()),
                name: first.vendor_name.clone(),
                vendor_type: first.vendor_type.clone(),
                lat: first.lat,
                lng: first.lng,
                distance_m: first.distance_m.round() as u32,
                walk_minutes: recommend::walk_minutes(first.distance_m as f32),
                is_open_now: is_open_at(first.open_hours.as_ref(), local),
                address: first.address.clone(),
                photo_url: photo,
                rating: first.vendor_rating,
                reviews_count: first.vendor_reviews,
                category: first.vendor_category.clone(),
                price_range: first.vendor_price_range.clone(),
                verified: first.verified,
                min_price_idr: min_price,
                menu_count: menus.len(),
                safe_menu_count: safe_count,
                tags,
            }
        })
        .collect();
    let items_osm = items.iter().any(|i| i.data_source == "osm");
    let items_grab = items
        .iter()
        .any(|i| i.data_source == "grab" || i.grab_merchant_id.is_some());
    let total = items.len();
    items = items.into_iter().skip(offset).take(limit).collect();
    let next_cursor = (offset + limit < total).then(|| encode_cursor(offset + limit));
    let attribution = match (items_osm, items_grab) {
        (true, true) => {
            Some("Data peta © kontributor OpenStreetMap · Data menu & harga dari GrabFood.")
        }
        (false, true) => Some(crate::grab::ATTRIBUTION),
        (true, false) => Some(crate::dto::OSM_ATTRIBUTION),
        (false, false) => None,
    };
    ok(NearbyData {
        items,
        next_cursor,
        searched_radius_m: radius,
        attribution,
        disclaimer: DISCLAIMER,
    })
}

/// Vendor detail with every available menu and its Medical Guard label.
#[utoipa::path(
    get, path = "/lokamakan/vendors/{id}", tag = "lokamakan", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Vendor id"), LocationQuery),
    responses(
        (status = 200, description = "Vendor", body = ApiResponse<VendorDetail>),
        (status = 404, description = "Unknown vendor", body = crate::error::ErrorBody),
    )
)]
async fn vendor_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Query(loc): Query<LocationQuery>,
) -> ApiResult<VendorDetail> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut v = db::lokamakan::get_vendor(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Warung"))?;
    let grab_menu = match v.grab_merchant_id.as_deref() {
        Some(gid) => {
            let gm = crate::coverage::sync_grab_menu(&state, v.id, gid, v.lat, v.lng).await;
            // Reload vendor after Grab sync so fresh address/photo/price_range show immediately.
            if gm.is_some() {
                if let Ok(Some(fresh_v)) = db::lokamakan::get_vendor(&state.db, id).await {
                    v = fresh_v;
                }
            }
            gm
        }
        None => None,
    };
    let menus = db::lokamakan::vendor_menus(&state.db, id).await?;
    let ids: Vec<Uuid> = menus.iter().map(|m| m.id).collect();
    let tags = MenuTags::load(&state, &ids, &uctx.medical).await?;
    let rules = state.rules();
    let menus: Vec<MenuDto> = menus
        .iter()
        .map(|m| {
            menu_dto(
                &uctx,
                m,
                &tags.assess(&rules, &uctx.medical, m.id, m.is_estimate),
            )
        })
        .collect();
    let distance = match (loc.lat, loc.lng) {
        (Some(lat), Some(lng)) => {
            validate_location(lat, lng)?;
            db::lokamakan::distance_to_vendor(&state.db, id, lat, lng).await?
        }
        _ => None,
    };
    ok(VendorDetail {
        vendor_id: v.id,
        data_source: v.source.clone(),
        grab_merchant_id: v.grab_merchant_id,
        maps_url: maps_url(v.lat, v.lng, v.maps_url.as_deref()),
        name: v.name,
        vendor_type: v.vendor_type,
        lat: v.lat,
        lng: v.lng,
        address: v.address,
        photo_url: v.photo_url,
        rating: v.rating,
        reviews_count: v.reviews_count,
        category: v.category,
        price_range: v.price_range,
        description: v.description,
        verified: v.verified,
        is_open_now: is_open_at(v.open_hours.as_ref(), uctx.local_now()),
        open_hours: v.open_hours,
        distance_m: distance.map(|d| d.round() as u32),
        walk_minutes: distance.map(|d| recommend::walk_minutes(d as f32)),
        menus,
        grab_menu,
        disclaimer: DISCLAIMER,
    })
}

/// Menu detail with its ingredient composition.
#[utoipa::path(
    get, path = "/lokamakan/menus/{id}", tag = "lokamakan", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Menu id")),
    responses(
        (status = 200, description = "Menu", body = ApiResponse<MenuDetail>),
        (status = 404, description = "Unknown menu", body = crate::error::ErrorBody),
    )
)]
async fn menu_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<MenuDetail> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let m = db::lokamakan::get_menu(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Menu"))?;
    let vendor = db::lokamakan::get_vendor(&state.db, m.vendor_id)
        .await?
        .ok_or(AppError::NotFound("Warung"))?;
    let tags = MenuTags::load(&state, &[m.id], &uctx.medical).await?;
    let a = tags.assess(&state.rules(), &uctx.medical, m.id, m.is_estimate);
    let components = db::lokamakan::menu_components(&state.db, m.id)
        .await?
        .into_iter()
        .map(|c| MenuComponentDto {
            name: c.name,
            grams: c.grams,
        })
        .collect();
    ok(MenuDetail {
        menu: menu_dto(&uctx, &m, &a),
        vendor_id: vendor.id,
        vendor_name: vendor.name,
        components,
        disclaimer: DISCLAIMER,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::medical::{GuardAction, GuardWarning, MenuAssessment};

    fn warn(key: &str, action: GuardAction) -> GuardWarning {
        GuardWarning {
            condition: "gerd".into(),
            rule_key: key.into(),
            message: "msg".into(),
            action,
        }
    }

    #[test]
    fn safe_only_keeps_clean_estimated_and_verified_menus_but_drops_warnings() {
        let verified_clean = MenuAssessment {
            medical_safe: Some(true),
            penalty: 0.0,
            warnings: vec![],
        };
        assert!(passes_safe_only(&verified_clean, false, true, true));

        let verified_no_data = MenuAssessment {
            medical_safe: None,
            penalty: 0.0,
            warnings: vec![],
        };
        assert!(!passes_safe_only(&verified_no_data, false, false, true));

        let verified_spicy = MenuAssessment {
            medical_safe: Some(true),
            penalty: 0.6,
            warnings: vec![warn("avoid_spicy", GuardAction::Penalize)],
        };
        assert!(!passes_safe_only(&verified_spicy, false, true, true));

        let est_clean = MenuAssessment {
            medical_safe: None,
            penalty: 0.0,
            warnings: vec![],
        };
        assert!(passes_safe_only(&est_clean, true, true, true));

        // Mild portion caution (e.g. white rice refined_carb 0.3 for diabetes) still passes.
        let est_mild_diabetes_rice = MenuAssessment {
            medical_safe: None,
            penalty: 0.3,
            warnings: vec![warn("limit_refined_carb", GuardAction::Penalize)],
        };
        assert!(passes_safe_only(&est_mild_diabetes_rice, true, true, true));

        let est_allergy_reminder = MenuAssessment {
            medical_safe: None,
            penalty: 0.0,
            warnings: vec![warn("estimate_allergy_check", GuardAction::Warn)],
        };
        assert!(passes_safe_only(&est_allergy_reminder, true, true, true));

        let est_spicy = MenuAssessment {
            medical_safe: None,
            penalty: 0.6,
            warnings: vec![warn("avoid_spicy", GuardAction::Penalize)],
        };
        assert!(!passes_safe_only(&est_spicy, true, true, true));

        let excluded = MenuAssessment {
            medical_safe: Some(false),
            penalty: 0.0,
            warnings: vec![warn("allergen_peanut", GuardAction::Exclude)],
        };
        assert!(!passes_safe_only(&excluded, true, true, true));
    }
}
