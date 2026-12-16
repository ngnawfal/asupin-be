//! Smart recommendation (plan §8): budget-based search, today's picks, fallbacks, optional LLM.

use std::time::Duration;

use axum::extract::{Query, State};
use chrono::{Duration as ChronoDuration, Timelike};
use domain::{
    hours::is_open_at,
    medical::{self, active_rule_keys, MenuAssessment},
    recommend::{self, Candidate, MealSlot, Needs, ReasonInput, Weights},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use super::lokamakan::validate_location;
use crate::{
    auth::AuthUser,
    ctx::{self, UserCtx},
    dto::{maps_url, warnings, NutritionDto, WarningDto, DISCLAIMER, OSM_ATTRIBUTION},
    error::AppError,
    guard::MenuTags,
    llm::{LlmCandidate, LlmContext},
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
    validation::ValidatedJson,
};

const MIN_BUDGET: i64 = 3_000;
const MAX_BUDGET: i64 = 500_000;
const CANDIDATE_LIMIT: i64 = 300;
const MAX_PER_VENDOR: usize = 2;
/// Verified menus are preferred over estimated ones with otherwise equal scores.
const ESTIMATE_PENALTY: f32 = 0.10;
/// A side dish or half portion ("nasi putih 1/2 porsi", 263 kcal, 4 g protein) must not outrank a
/// real meal just because it is cheap and close. Skipped when the user asks for the cheapest.
const SMALL_PORTION_PENALTY: f32 = 0.15;
const SMALL_PORTION_KCAL: i32 = 300;
const SMALL_PORTION_PROTEIN_G: f32 = 10.0;
/// Closed vendors are only used when no open vendor matches; penalize them in scoring.
const CLOSED_PENALTY: f32 = 0.25;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(search))
        .routes(routes!(today))
}

// ---- DTOs ------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct SearchRequest {
    /// Budget for this meal in Rupiah (3.000–500.000).
    #[schema(example = 20000)]
    pub budget_idr: i64,
    #[schema(example = -6.9825)]
    pub lat: f64,
    #[schema(example = 110.4093)]
    pub lng: f64,
    /// `Pagi` | `Siang` | `Malam`; guessed from the user's local time when omitted.
    #[schema(example = "Siang")]
    pub meal_slot: Option<String>,
    /// Default 1500, max 5000.
    pub radius_m: Option<u32>,
    /// Default 5, max 20.
    pub limit: Option<usize>,
    /// Set to `false` to disable Medical Guard filtering for this search (default `true`).
    pub medical_guard: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct TodayQuery {
    pub lat: f64,
    pub lng: f64,
    /// Default 5, max 20.
    pub limit: Option<usize>,
    /// Set to `false` to disable Medical Guard filtering for this request (default `true`).
    pub medical_guard: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NeedsDto {
    pub calories: i32,
    pub protein_g: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ContextDto {
    pub budget_idr: i64,
    #[schema(example = "Siang")]
    pub meal_slot: &'static str,
    pub needs_this_meal: NeedsDto,
    pub remaining_today: NeedsDto,
    pub searched_radius_m: u32,
    pub active_guard_rules: Vec<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RecItem {
    pub rank: usize,
    /// `true` when the vendor was auto-discovered and the menu/price are estimates for its type.
    pub is_estimate: bool,
    /// `manual` (our verified data) | `osm` | `csv` | `google` | `grab`.
    #[schema(example = "manual")]
    pub data_source: String,
    /// Present when this restaurant is also linked to GrabFood (real photos, menus, and prices).
    pub grab_merchant_id: Option<String>,
    /// Google Maps link to the place (navigation); no API key needed.
    pub maps_url: String,
    /// 0–1.
    pub score: f32,
    pub menu_id: Uuid,
    pub menu_name: String,
    pub vendor_id: Uuid,
    pub vendor_name: String,
    pub vendor_type: String,
    pub distance_m: u32,
    pub walk_minutes: u32,
    pub lat: f64,
    pub lng: f64,
    pub is_open_now: bool,
    /// Real place photo from the Google Maps import, when available.
    pub photo_url: Option<String>,
    /// Google Maps rating (0–5) and review count, `null` when the source has none.
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    /// Google Maps category, e.g. `"Warung makan"`.
    pub category: Option<String>,
    /// Google Maps price bucket, e.g. `"Rp1–25.000"`.
    pub price_range: Option<String>,
    pub price_idr: i64,
    pub budget_left_idr: i64,
    pub nutrition: NutritionDto,
    /// `null` = unverified (menu has no ingredient data).
    pub medical_safe: Option<bool>,
    pub medical_warnings: Vec<WarningDto>,
    #[schema(example = json!(["Tinggi Protein", "Aman Maag", "Ramah Budget"]))]
    pub tags: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecipeDto {
    pub recipe_id: Uuid,
    pub title: String,
    pub cost_idr: i64,
    pub nutrition: NutritionDto,
    pub needs_rice_cooker: bool,
    pub tags: Vec<String>,
    pub steps: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecommendationData {
    /// Pass as `recommendation_id` to `/tracker/log` when the user picks an item.
    pub request_id: Option<Uuid>,
    pub context: ContextDto,
    pub items: Vec<RecItem>,
    /// `radius_expanded` | `home_recipes` | `budget_too_low` | `null`.
    #[schema(example = json!(null))]
    pub fallback: Option<&'static str>,
    /// Set with `budget_too_low`: cheapest safe menu nearby.
    pub min_price_nearby_idr: Option<i64>,
    /// Set with `home_recipes`.
    pub home_recipes: Vec<RecipeDto>,
    /// Data attribution, set when results include OpenStreetMap-derived places.
    pub attribution: Option<&'static str>,
    pub disclaimer: &'static str,
}

// ---- engine ----------------------------------------------------------------------------------

/// Ranking priority override derived from user intent in `/ai/chat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortIntent {
    #[default]
    Default,
    TopRated,
    Cheapest,
    Nearest,
}

pub struct SearchParams {
    pub budget_idr: i64,
    pub lat: f64,
    pub lng: f64,
    pub slot: Option<MealSlot>,
    pub radius_m: u32,
    pub limit: usize,
    /// Persist a `recommendation_requests` row (not for passive dashboard previews).
    pub persist: bool,
    /// Optional food/vendor keywords extracted from free-text chat; triggers dynamic Google Maps
    /// discovery for the phrase when needed and prioritizes matching candidates.
    pub query_terms: Vec<String>,
    /// Intent-based ranking override (`TopRated`, `Cheapest`, `Nearest`, or `Default`).
    pub sort: SortIntent,
    /// Max menus per vendor (defaults to `MAX_PER_VENDOR` when `None`; set to `Some(1)` in chat
    /// so every card represents a distinct restaurant).
    pub max_per_vendor: Option<usize>,
    /// Whether Medical Guard filtering/warnings are active for this search (defaults to `true`).
    pub medical_guard: bool,
}

struct Scored {
    c: db::lokamakan::MenuCandidate,
    a: MenuAssessment,
    score: f32,
}

fn condition_noun(code: &str) -> Option<&'static str> {
    match code {
        "gerd" => Some("maag"),
        "diabetes" => Some("diabetes"),
        "hypertension" => Some("hipertensi"),
        "high_cholesterol" => Some("kolesterol"),
        "gout" => Some("asam urat"),
        "heart_disease" => Some("jantung"),
        "kidney_disease" => Some("ginjal"),
        "fatty_liver" => Some("perlemakan hati"),
        "ibs" => Some("IBS"),
        "lactose_intolerance" => Some("intoleransi laktosa"),
        _ => None,
    }
}

fn needs_dto(n: Needs) -> NeedsDto {
    NeedsDto {
        calories: n.calories.round() as i32,
        protein_g: n.protein_g.round() as i32,
    }
}

fn to_item(
    rank: usize,
    s: &Scored,
    uctx: &UserCtx,
    p: &SearchParams,
    slot: MealSlot,
    needs: Needs,
    local: chrono::NaiveDateTime,
) -> RecItem {
    let c = &s.c;
    let safe_for: Vec<&str> = if p.medical_guard && s.a.medical_safe == Some(true) {
        uctx.medical
            .conditions
            .iter()
            .filter(|cond| !s.a.warnings.iter().any(|w| &w.condition == *cond))
            .filter_map(|cond| condition_noun(cond))
            .collect()
    } else {
        Vec::new()
    };
    let reason = recommend::reason(&ReasonInput {
        slot,
        needs,
        protein_g: c.protein_g,
        price_idr: c.price_idr,
        budget_idr: p.budget_idr,
        distance_m: c.distance_m as f32,
        safe_for: &safe_for,
        warnings: s.a.warnings.len(),
    });
    let mut tags: Vec<String> = recommend::display_tags(c.protein_g, c.price_idr, p.budget_idr)
        .into_iter()
        .map(String::from)
        .collect();
    if p.medical_guard {
        tags.extend(
            medical::safe_badges(&uctx.medical, &s.a)
                .into_iter()
                .map(String::from),
        );
    }
    let mut reason = reason;
    let has_grab = c.grab_merchant_id.is_some();
    if has_grab {
        tags.push("GrabFood".to_string());
        if c.is_estimate {
            reason.push_str(" Menu & harga dari GrabFood; gizi masih perkiraan.");
        }
    } else if c.is_estimate {
        tags.push("Estimasi".to_string());
        reason.push_str(" Menu dan harga masih perkiraan, cek ke penjual.");
    }
    RecItem {
        rank,
        is_estimate: c.is_estimate,
        data_source: c.vendor_source.clone(),
        grab_merchant_id: c.grab_merchant_id.clone(),
        maps_url: maps_url(c.lat, c.lng, c.vendor_maps_url.as_deref()),
        score: (s.score * 100.0).round() / 100.0,
        menu_id: c.menu_id,
        menu_name: c.menu_name.clone(),
        vendor_id: c.vendor_id,
        vendor_name: c.vendor_name.clone(),
        vendor_type: c.vendor_type.clone(),
        distance_m: c.distance_m.round() as u32,
        walk_minutes: recommend::walk_minutes(c.distance_m as f32),
        lat: c.lat,
        lng: c.lng,
        is_open_now: is_open_at(c.open_hours.as_ref(), local),
        photo_url: c.menu_photo.clone().or_else(|| c.vendor_photo.clone()),
        rating: c.vendor_rating,
        reviews_count: c.vendor_reviews,
        category: c.vendor_category.clone(),
        price_range: c.vendor_price_range.clone(),
        price_idr: c.price_idr,
        budget_left_idr: p.budget_idr - c.price_idr,
        nutrition: NutritionDto::new(c.calories, c.protein_g, c.carbs_g, c.fat_g),
        medical_safe: s.a.medical_safe,
        medical_warnings: warnings(&s.a),
        tags,
        reason,
    }
}

fn query_match_count(c: &db::lokamakan::MenuCandidate, terms: &[String]) -> usize {
    if terms.is_empty() {
        return 0;
    }
    let hay = format!(
        "{} {} {}",
        c.menu_name.to_lowercase(),
        c.vendor_name.to_lowercase(),
        c.vendor_category.as_deref().unwrap_or("").to_lowercase()
    );
    terms.iter().filter(|t| hay.contains(t.as_str())).count()
}

fn intent_rank_score(
    c: &db::lokamakan::MenuCandidate,
    base_score: f32,
    matches: usize,
    sort: SortIntent,
) -> f32 {
    let base = match sort {
        SortIntent::Default => base_score,
        SortIntent::TopRated => {
            let rating = c.vendor_rating.unwrap_or(0.0);
            let reviews = c.vendor_reviews.unwrap_or(0).max(0) as f32;
            if rating > 0.0 {
                let confidence = (reviews + 1.0).ln().min(6.0) / 6.0;
                (rating / 5.0) * (0.55 + 0.45 * confidence) + base_score * 0.1
            } else {
                base_score * 0.2
            }
        }
        SortIntent::Cheapest => {
            let cheap = 1.0 - (c.price_idr.clamp(0, 100_000) as f32 / 100_000.0);
            cheap + base_score * 0.15
        }
        SortIntent::Nearest => {
            let near = 1.0 - (c.distance_m.clamp(0.0, 5_000.0) as f32 / 5_000.0);
            near + base_score * 0.15
        }
    };
    let grab_bonus = if c.grab_merchant_id.is_some() {
        0.08
    } else {
        0.0
    };
    base + grab_bonus + (matches as f32) * 2.0
}

/// Runs the full recommendation pipeline (plan §8.1 steps 1–7).
pub async fn run_search(
    state: &AppState,
    uctx: &UserCtx,
    p: &SearchParams,
) -> Result<RecommendationData, AppError> {
    crate::coverage::ensure_area(state, p.lat, p.lng, p.radius_m).await;
    if !p.query_terms.is_empty() {
        let phrase = p.query_terms.join(" ");
        crate::coverage::ensure_query(state, p.lat, p.lng, p.radius_m, &phrase).await;
    }
    let local = uctx.local_now();
    let profile = &uctx.profile;
    let totals = db::tracker::day_total(&state.db, uctx.user_id, local.date()).await?;
    let remaining = recommend::remaining_today(
        f64::from(profile.target_kcal),
        f64::from(profile.target_protein_g),
        totals.calories as f64,
        totals.protein_g,
    );
    let slot = p
        .slot
        .unwrap_or_else(|| recommend::slot_for_hour(local.hour()));
    let needs = recommend::needs_this_meal(remaining, slot);

    let prefs = db::recs::vendor_preference_counts(
        &state.db,
        uctx.user_id,
        local.date() - ChronoDuration::days(30),
    )
    .await?;
    let max_pref = prefs.values().copied().max().unwrap_or(0);
    let rules = state.rules();
    let weights = Weights::default();
    let min_results = p.limit.min(3);
    let has_query = !p.query_terms.is_empty();
    let per_vendor = p.max_per_vendor.unwrap_or(MAX_PER_VENDOR);

    let mut open_chosen: Vec<(f32, Scored)> = Vec::new();
    let mut open_radius = p.radius_m;
    let mut closed_fallback: Option<(u32, Vec<(f32, Scored)>)> = None;
    let mut matched_open_chosen: Vec<(f32, Scored)> = Vec::new();
    let mut matched_open_radius = p.radius_m;
    let mut matched_closed_fallback: Option<(u32, Vec<(f32, Scored)>)> = None;

    for radius in recommend::radius_ladder(p.radius_m) {
        let cands = db::lokamakan::menu_candidates(
            &state.db,
            p.lat,
            p.lng,
            radius,
            Some(p.budget_idr),
            None,
            CANDIDATE_LIMIT,
        )
        .await?;
        let tags = if p.medical_guard {
            let ids: Vec<Uuid> = cands.iter().map(|c| c.menu_id).collect();
            Some(MenuTags::load(state, &ids, &uctx.medical).await?)
        } else {
            None
        };
        let mut open_scored: Vec<(f32, Scored)> = Vec::new();
        let mut closed_scored: Vec<(f32, Scored)> = Vec::new();
        let mut matched_open_scored: Vec<(f32, Scored)> = Vec::new();
        let mut matched_closed_scored: Vec<(f32, Scored)> = Vec::new();
        for c in cands {
            let a = match &tags {
                Some(t) => t.assess(&rules, &uctx.medical, c.menu_id, c.is_estimate),
                None => MenuAssessment {
                    medical_safe: None,
                    penalty: 0.0,
                    warnings: Vec::new(),
                },
            };
            if a.is_excluded() {
                continue;
            }
            let is_open = is_open_at(c.open_hours.as_ref(), local);
            let matches = query_match_count(&c, &p.query_terms);
            let pref = recommend::preference_from_counts(
                prefs.get(&c.vendor_id).copied().unwrap_or(0),
                max_pref,
            );
            let parts = recommend::score(
                &Candidate {
                    calories: c.calories,
                    protein_g: c.protein_g,
                    price_idr: c.price_idr,
                    distance_m: c.distance_m as f32,
                    preference: pref,
                    penalty: a.penalty
                        + if c.is_estimate {
                            if c.grab_merchant_id.is_some() {
                                0.02
                            } else {
                                ESTIMATE_PENALTY
                            }
                        } else {
                            0.0
                        }
                        + if is_open { 0.0 } else { CLOSED_PENALTY }
                        + if !matches!(p.sort, SortIntent::Cheapest)
                            && c.calories < SMALL_PORTION_KCAL
                            && c.protein_g < SMALL_PORTION_PROTEIN_G
                        {
                            SMALL_PORTION_PENALTY
                        } else {
                            0.0
                        },
                },
                needs,
                p.budget_idr,
                &weights,
            );
            let rank_score = intent_rank_score(&c, parts.score, matches, p.sort);
            let entry = (
                rank_score,
                Scored {
                    c,
                    a,
                    score: parts.score,
                },
            );
            if has_query && matches > 0 {
                if is_open {
                    matched_open_scored.push(entry);
                } else {
                    matched_closed_scored.push(entry);
                }
            } else if is_open {
                open_scored.push(entry);
            } else {
                closed_scored.push(entry);
            }
        }
        if has_query {
            if matched_closed_fallback.is_none() && !matched_closed_scored.is_empty() {
                let picked = recommend::select_diversified(
                    matched_closed_scored,
                    p.limit,
                    per_vendor,
                    |s| s.c.vendor_id,
                );
                if !picked.is_empty() {
                    matched_closed_fallback = Some((radius, picked));
                }
            }
            let picked_matched_open =
                recommend::select_diversified(matched_open_scored, p.limit, per_vendor, |s| {
                    s.c.vendor_id
                });
            if !picked_matched_open.is_empty() {
                matched_open_radius = radius;
                matched_open_chosen = picked_matched_open;
            }
        }
        if closed_fallback.is_none() && !closed_scored.is_empty() {
            let picked = recommend::select_diversified(closed_scored, p.limit, per_vendor, |s| {
                s.c.vendor_id
            });
            if !picked.is_empty() {
                closed_fallback = Some((radius, picked));
            }
        }
        open_radius = radius;
        open_chosen =
            recommend::select_diversified(open_scored, p.limit, per_vendor, |s| s.c.vendor_id);
        if has_query {
            if matched_open_chosen.len() >= min_results {
                break;
            }
        } else if open_chosen.len() >= min_results {
            break;
        }
    }

    let (chosen, used_radius) = if !matched_open_chosen.is_empty() {
        let mut merged = matched_open_chosen;
        for item in open_chosen {
            if merged.len() >= p.limit {
                break;
            }
            if !merged.iter().any(|(_, m)| m.c.menu_id == item.1.c.menu_id) {
                merged.push(item);
            }
        }
        (merged, matched_open_radius)
    } else if let Some((r, mut picked)) = matched_closed_fallback {
        for item in open_chosen {
            if picked.len() >= p.limit {
                break;
            }
            if !picked.iter().any(|(_, m)| m.c.menu_id == item.1.c.menu_id) {
                picked.push(item);
            }
        }
        (picked, r)
    } else if !open_chosen.is_empty() {
        (open_chosen, open_radius)
    } else if let Some((r, picked)) = closed_fallback {
        (picked, r)
    } else {
        (Vec::new(), open_radius)
    };

    let mut items: Vec<RecItem> = chosen
        .iter()
        .enumerate()
        .map(|(i, (_, s))| to_item(i + 1, s, uctx, p, slot, needs, local))
        .collect();

    // Optional LLM: rewrite reasons / reorder, strictly within the already-filtered list.
    if let Some(llm) = &state.llm {
        let cands: Vec<LlmCandidate> = items
            .iter()
            .map(|i| LlmCandidate {
                menu_id: i.menu_id,
                menu_name: i.menu_name.clone(),
                price_idr: i.price_idr,
                calories: i.nutrition.calories,
                protein_g: i.nutrition.protein_g,
                distance_m: i.distance_m,
                medical_warnings: i
                    .medical_warnings
                    .iter()
                    .map(|w| w.rule_key.clone())
                    .collect(),
                template_reason: i.reason.clone(),
            })
            .collect();
        let ctx = LlmContext {
            budget_idr: p.budget_idr,
            meal_slot: recommend::slot_label(slot).to_string(),
            conditions: if p.medical_guard {
                uctx.medical.conditions.clone()
            } else {
                Vec::new()
            },
            allergens: if p.medical_guard {
                uctx.medical.allergens.clone()
            } else {
                Vec::new()
            },
        };
        if let Some(res) = llm.refine(&ctx, &cands).await {
            for item in &mut items {
                if let Some(r) = res.reasons.get(&item.menu_id) {
                    item.reason = r.clone();
                }
            }
            if !res.order.is_empty() {
                let pos = |id: &Uuid| res.order.iter().position(|o| o == id).unwrap_or(usize::MAX);
                items.sort_by_key(|i| pos(&i.menu_id));
                items
                    .iter_mut()
                    .enumerate()
                    .for_each(|(n, i)| i.rank = n + 1);
            }
        }
    }

    let mut fallback = None;
    let mut min_price_nearby_idr = None;
    let mut home_recipes = Vec::new();
    if !items.is_empty() {
        if used_radius > p.radius_m {
            fallback = Some("radius_expanded");
        }
    } else {
        home_recipes = recipe_fallback(state, uctx, p.budget_idr, p.medical_guard).await?;
        if !home_recipes.is_empty() {
            fallback = Some("home_recipes");
        } else {
            fallback = Some("budget_too_low");
            let wide = db::lokamakan::menu_candidates(
                &state.db,
                p.lat,
                p.lng,
                recommend::MAX_RADIUS_M,
                None,
                None,
                500,
            )
            .await?;
            min_price_nearby_idr = if p.medical_guard {
                let ids: Vec<Uuid> = wide.iter().map(|c| c.menu_id).collect();
                let tags = MenuTags::load(state, &ids, &uctx.medical).await?;
                wide.iter()
                    .filter(|c| {
                        !tags
                            .assess(&rules, &uctx.medical, c.menu_id, c.is_estimate)
                            .is_excluded()
                    })
                    .map(|c| c.price_idr)
                    .min()
            } else {
                wide.iter().map(|c| c.price_idr).min()
            };
        }
    }

    let request_id = if p.persist {
        let id = db::new_id();
        let menu_ids: Vec<Uuid> = items.iter().map(|i| i.menu_id).collect();
        db::recs::insert_request(
            &state.db,
            &db::recs::NewRequest {
                id,
                user_id: uctx.user_id,
                budget_idr: p.budget_idr,
                lat: p.lat,
                lng: p.lng,
                meal_slot: recommend::slot_label(slot),
                result_menu_ids: &menu_ids,
            },
        )
        .await?;
        Some(id)
    } else {
        None
    };

    let has_osm = items.iter().any(|i| i.data_source == "osm");
    let has_grab = items
        .iter()
        .any(|i| i.data_source == "grab" || i.grab_merchant_id.is_some());
    let attribution = match (has_osm, has_grab) {
        (true, true) => {
            Some("Data peta © kontributor OpenStreetMap · Data menu & harga dari GrabFood.")
        }
        (false, true) => Some(crate::grab::ATTRIBUTION),
        (true, false) => Some(OSM_ATTRIBUTION),
        (false, false) => None,
    };
    Ok(RecommendationData {
        request_id,
        context: ContextDto {
            budget_idr: p.budget_idr,
            meal_slot: recommend::slot_label(slot),
            needs_this_meal: needs_dto(needs),
            remaining_today: needs_dto(remaining),
            searched_radius_m: used_radius,
            active_guard_rules: if p.medical_guard {
                active_rule_keys(&rules, &uctx.medical)
            } else {
                Vec::new()
            },
        },
        items,
        fallback,
        min_price_nearby_idr,
        home_recipes,
        attribution,
        disclaimer: DISCLAIMER,
    })
}

/// Home recipes within budget that pass Medical Guard (`exclude` rules), best protein per Rupiah first.
async fn recipe_fallback(
    state: &AppState,
    uctx: &UserCtx,
    budget: i64,
    medical_guard: bool,
) -> Result<Vec<RecipeDto>, AppError> {
    if budget <= 0 {
        return Ok(Vec::new());
    }
    let rules = state.rules();
    let mut rows = db::recs::recipes(&state.db, Some(budget), true).await?;
    if medical_guard {
        rows.retain(|r| {
            let tags = r.tags.iter().cloned().collect();
            let mut assessment = medical::assess_menu(&rules, &uctx.medical, Some(&tags));
            if !uctx.medical.avoid_foods.is_empty() {
                let steps_txt = r.steps.as_ref().map(|v| v.to_string()).unwrap_or_default();
                let text = medical::food_haystack([r.title.as_str(), steps_txt.as_str()]);
                assessment = medical::apply_avoid_foods(assessment, &uctx.medical, &text);
            }
            !assessment.is_excluded()
        });
    }
    rows.sort_by(|a, b| {
        let ra = f64::from(a.protein_g) / (a.cost_idr.max(1) as f64);
        let rb = f64::from(b.protein_g) / (b.cost_idr.max(1) as f64);
        rb.total_cmp(&ra)
    });
    Ok(rows
        .into_iter()
        .take(5)
        .map(|r| RecipeDto {
            recipe_id: r.id,
            title: r.title,
            cost_idr: r.cost_idr,
            nutrition: NutritionDto::new(r.calories, r.protein_g, r.carbs_g, r.fat_g),
            needs_rice_cooker: r.needs_rice_cooker,
            tags: r.tags,
            steps: r.steps,
        })
        .collect())
}

fn rate_limit(state: &AppState, user: &AuthUser) -> Result<(), AppError> {
    state
        .limiter
        .check(&format!("rec:{}", user.id), 30, Duration::from_secs(60))
}

fn check_limit(limit: Option<usize>) -> Result<usize, AppError> {
    let l = limit.unwrap_or(5);
    if (1..=20).contains(&l) {
        Ok(l)
    } else {
        Err(AppError::field("limit", "harus 1–20"))
    }
}

// ---- handlers --------------------------------------------------------------------------------

/// Recommendations for a budget typed by the user (main dashboard flow).
#[utoipa::path(
    post, path = "/recommendations/search", tag = "recommendations", security(("bearer" = [])),
    request_body = SearchRequest,
    responses(
        (status = 200, description = "Ranked recommendations (or a fallback)", body = ApiResponse<RecommendationData>),
        (status = 409, description = "PROFILE_REQUIRED", body = crate::error::ErrorBody),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
        (status = 429, description = "30 requests/minute exceeded", body = crate::error::ErrorBody),
    )
)]
async fn search(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<SearchRequest>,
) -> ApiResult<RecommendationData> {
    rate_limit(&state, &user)?;
    let mut errs: Vec<(&str, String)> = Vec::new();
    if !(MIN_BUDGET..=MAX_BUDGET).contains(&req.budget_idr) {
        errs.push(("budget_idr", format!("harus {MIN_BUDGET}–{MAX_BUDGET}")));
    }
    if let Err(AppError::Validation(f)) = validate_location(req.lat, req.lng) {
        errs.extend(
            f.into_iter()
                .map(|(k, v)| (if k == "lat" { "lat" } else { "lng" }, v)),
        );
    }
    let slot = match req.meal_slot.as_deref() {
        None => None,
        Some(s) => match recommend::parse_slot(s) {
            Some(slot) => Some(slot),
            None => {
                errs.push(("meal_slot", "harus Pagi, Siang, atau Malam".into()));
                None
            }
        },
    };
    let radius = req.radius_m.unwrap_or(recommend::DEFAULT_RADIUS_M);
    if !(100..=recommend::MAX_RADIUS_M).contains(&radius) {
        errs.push(("radius_m", "harus 100–5000".into()));
    }
    let limit = match check_limit(req.limit) {
        Ok(l) => l,
        Err(_) => {
            errs.push(("limit", "harus 1–20".into()));
            5
        }
    };
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    ok(run_search(
        &state,
        &uctx,
        &SearchParams {
            budget_idr: req.budget_idr,
            lat: req.lat,
            lng: req.lng,
            slot,
            radius_m: radius,
            limit,
            persist: true,
            query_terms: Vec::new(),
            sort: SortIntent::Default,
            max_per_vendor: Some(1),
            medical_guard: req.medical_guard.unwrap_or(true),
        },
    )
    .await?)
}

/// Automatic recommendations using today's remaining daily budget.
#[utoipa::path(
    get, path = "/recommendations/today", tag = "recommendations", security(("bearer" = [])),
    params(TodayQuery),
    responses(
        (status = 200, description = "Recommendations", body = ApiResponse<RecommendationData>),
        (status = 429, description = "Rate limited", body = crate::error::ErrorBody),
    )
)]
async fn today(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<TodayQuery>,
) -> ApiResult<RecommendationData> {
    rate_limit(&state, &user)?;
    validate_location(q.lat, q.lng)?;
    let limit = check_limit(q.limit)?;
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let spent = db::tracker::day_total(&state.db, user.id, uctx.local_today())
        .await?
        .spent_idr;
    let budget = (uctx.profile.daily_budget_idr - spent).max(0);
    ok(run_search(
        &state,
        &uctx,
        &SearchParams {
            budget_idr: budget,
            lat: q.lat,
            lng: q.lng,
            slot: None,
            radius_m: state.config.nearby_default_radius_m,
            limit,
            persist: true,
            query_terms: Vec::new(),
            sort: SortIntent::Default,
            max_per_vendor: Some(1),
            medical_guard: q.medical_guard.unwrap_or(true),
        },
    )
    .await?)
}
