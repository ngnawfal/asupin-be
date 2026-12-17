//! Mode Tanggal Tua: budget-constrained multi-day meal plan (plan §9).

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::State;
use chrono::{DateTime, Utc};
use domain::{
    medical,
    recommend::MAX_RADIUS_M,
    survival::{self, MealSlot, OptionKind, SurvivalError, SurvivalInput, SurvivalOption},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use super::lokamakan::validate_location;
use crate::{
    auth::AuthUser,
    ctx,
    dto::{NutritionDto, DISCLAIMER},
    error::AppError,
    guard::MenuTags,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
    validation::ValidatedJson,
};

const SOLVE_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_RADIUS_M: u32 = 2_000;
const MAX_SOLVER_MENUS: usize = 45;

/// Reduces large candidate pools (e.g. 300+ Maps/GrabFood menus) to a diverse set of at most
/// `MAX_SOLVER_MENUS` options so the ILP solver finishes well under timeout even for 14-day plans.
/// Keeps the cheapest options, highest protein-per-Rupiah options, and highest calorie-per-Rupiah
/// options without losing budget feasibility.
fn prune_menu_options(mut menus: Vec<SurvivalOption>) -> Vec<SurvivalOption> {
    if menus.len() <= MAX_SOLVER_MENUS {
        return menus;
    }
    let mut picked_ids = std::collections::HashSet::with_capacity(MAX_SOLVER_MENUS);
    let mut out = Vec::with_capacity(MAX_SOLVER_MENUS);

    // 1. Cheapest 15 (guarantees minimum-budget feasibility)
    menus.sort_by_key(|m| (m.price_idr, -m.calories));
    for m in menus.iter().take(15) {
        if picked_ids.insert(m.id.clone()) {
            out.push(m.clone());
        }
    }

    // 2. Best protein per Rupiah (up to 15)
    menus.sort_by(|a, b| {
        let ra = f64::from(a.protein_g) / (a.price_idr.max(1) as f64);
        let rb = f64::from(b.protein_g) / (b.price_idr.max(1) as f64);
        rb.total_cmp(&ra)
    });
    for m in &menus {
        if out.len() >= 30 {
            break;
        }
        if picked_ids.insert(m.id.clone()) {
            out.push(m.clone());
        }
    }

    // 3. Best calories per Rupiah for remaining slots (up to MAX_SOLVER_MENUS)
    menus.sort_by(|a, b| {
        let ra = f64::from(a.calories) / (a.price_idr.max(1) as f64);
        let rb = f64::from(b.calories) / (b.price_idr.max(1) as f64);
        rb.total_cmp(&ra)
    });
    for m in &menus {
        if out.len() >= MAX_SOLVER_MENUS {
            break;
        }
        if picked_ids.insert(m.id.clone()) {
            out.push(m.clone());
        }
    }
    out
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create_plan))
        .routes(routes!(latest_plan))
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct SurvivalRequest {
    /// Money left to live on (Rupiah).
    #[schema(example = 60000)]
    pub remaining_budget_idr: i64,
    /// 1–14.
    #[schema(example = 3)]
    pub days_count: u32,
    /// Enables rice-cooker recipes.
    #[serde(default)]
    pub has_rice_cooker: bool,
    #[schema(example = -6.9825)]
    pub lat: f64,
    #[schema(example = 110.4093)]
    pub lng: f64,
    /// Search radius for warung menus; default 2000, max 5000.
    pub radius_m: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PlannedMealDto {
    #[schema(example = "Siang")]
    pub slot: String,
    /// `menu` (warung) | `recipe` (masak kos)
    pub kind: String,
    /// Menu or recipe id.
    pub id: String,
    pub title: String,
    pub price_idr: i64,
    pub nutrition: NutritionDto,
    /// Cooking steps in order for `recipe` meals; empty for warung menus (and for plans saved
    /// before steps were included).
    #[serde(default)]
    pub steps: Vec<String>,
    /// `true` when this recipe needs a rice cooker.
    #[serde(default)]
    pub needs_rice_cooker: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PlannedDayDto {
    pub day: u32,
    pub meals: Vec<PlannedMealDto>,
    pub total_cost_idr: i64,
    pub total_calories: i32,
    pub total_protein_g: f32,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SurvivalPlanData {
    pub plan_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub remaining_budget_idr: i64,
    pub days: Vec<PlannedDayDto>,
    pub total_cost_idr: i64,
    pub budget_left_idr: i64,
    /// Mean daily nutrition score, 0–100.
    pub min_nutrition_score: f32,
    /// `true` when the calorie floor had to be lowered to fit the budget.
    pub relaxed: bool,
    pub notes: Vec<String>,
    pub disclaimer: String,
}

fn slot_str(s: MealSlot) -> &'static str {
    domain::recommend::slot_label(s)
}

fn parse_slots(v: &[String]) -> Vec<MealSlot> {
    v.iter()
        .filter_map(|s| domain::recommend::parse_slot(s))
        .collect()
}

/// Build a plan from nearby menus and home recipes that pass Medical Guard.
#[utoipa::path(
    post, path = "/planner/survival-mode", tag = "planner", security(("bearer" = [])),
    request_body = SurvivalRequest,
    responses(
        (status = 200, description = "Plan", body = ApiResponse<SurvivalPlanData>),
        (status = 422, description = "Validation error or INFEASIBLE_PLAN (details.min_budget_needed_idr)", body = crate::error::ErrorBody),
    )
)]
async fn create_plan(
    State(state): State<AppState>,
    user: AuthUser,
    ValidatedJson(req): ValidatedJson<SurvivalRequest>,
) -> ApiResult<SurvivalPlanData> {
    let mut errs: Vec<(&str, String)> = Vec::new();
    if !(1_000..=5_000_000).contains(&req.remaining_budget_idr) {
        errs.push(("remaining_budget_idr", "harus 1.000–5.000.000".into()));
    }
    if !(1..=14).contains(&req.days_count) {
        errs.push(("days_count", "harus 1–14".into()));
    }
    let radius = req.radius_m.unwrap_or(DEFAULT_RADIUS_M);
    if !(100..=MAX_RADIUS_M).contains(&radius) {
        errs.push(("radius_m", "harus 100–5000".into()));
    }
    if let Err(AppError::Validation(f)) = validate_location(req.lat, req.lng) {
        errs.extend(
            f.into_iter()
                .map(|(k, v)| (if k == "lat" { "lat" } else { "lng" }, v)),
        );
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    state
        .limiter
        .check(&format!("planner:{}", user.id), 15, Duration::from_secs(60))?;
    crate::coverage::ensure_area(&state, req.lat, req.lng, radius).await;
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let rules = state.rules();

    // Options: nearby menus + home recipes, both filtered by Medical Guard (incl. avoid_foods).
    let cands = db::lokamakan::menu_candidates(
        &state.db,
        req.lat,
        req.lng,
        radius,
        Some(req.remaining_budget_idr),
        None,
        300,
    )
    .await?;
    let ids: Vec<Uuid> = cands.iter().map(|c| c.menu_id).collect();
    let tags = MenuTags::load(&state, &ids, &uctx.medical).await?;
    let raw_menus: Vec<SurvivalOption> = cands
        .into_iter()
        .filter(|c| {
            !tags
                .assess(&rules, &uctx.medical, c.menu_id, c.is_estimate)
                .is_excluded()
        })
        .map(|c| SurvivalOption {
            id: c.menu_id.to_string(),
            kind: OptionKind::Menu,
            title: format!("{} — {}", c.menu_name, c.vendor_name),
            price_idr: c.price_idr,
            calories: c.calories,
            protein_g: c.protein_g,
            carbs_g: c.carbs_g,
            fat_g: c.fat_g,
            slots: vec![MealSlot::Pagi, MealSlot::Siang, MealSlot::Malam],
            group: survival::main_ingredient(&c.menu_name).map(str::to_owned),
        })
        .collect();
    let mut options = prune_menu_options(raw_menus);
    let recipes = db::recs::recipes(
        &state.db,
        Some(req.remaining_budget_idr),
        req.has_rice_cooker,
    )
    .await?;
    // Steps by option id, so the plan can show how to cook each recipe it picked.
    let mut recipe_info: HashMap<String, (Vec<String>, bool)> = HashMap::new();
    for r in recipes {
        let tagset = r.tags.iter().cloned().collect();
        let mut assessment = medical::assess_menu(&rules, &uctx.medical, Some(&tagset));
        if !uctx.medical.avoid_foods.is_empty() {
            let steps_txt = r.steps.as_ref().map(|v| v.to_string()).unwrap_or_default();
            let text = medical::food_haystack([r.title.as_str(), steps_txt.as_str()]);
            assessment = medical::apply_avoid_foods(assessment, &uctx.medical, &text);
        }
        if assessment.is_excluded() {
            continue;
        }
        let mut slots = parse_slots(&r.suitable_slots);
        if slots.is_empty() {
            slots = vec![MealSlot::Pagi, MealSlot::Siang, MealSlot::Malam];
        }
        let steps: Vec<String> = r
            .steps
            .as_ref()
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        recipe_info.insert(r.id.to_string(), (steps, r.needs_rice_cooker));
        let group = survival::main_ingredient(&r.title).map(str::to_owned);
        options.push(SurvivalOption {
            id: r.id.to_string(),
            kind: OptionKind::Recipe,
            title: r.title,
            price_idr: r.cost_idr,
            calories: r.calories,
            protein_g: r.protein_g,
            carbs_g: r.carbs_g,
            fat_g: r.fat_g,
            slots,
            group,
        });
    }

    let input = SurvivalInput {
        remaining_budget_idr: req.remaining_budget_idr,
        days: req.days_count,
        bmr_kcal: f64::from(uctx.profile.bmr_kcal),
        tdee_kcal: f64::from(uctx.profile.tdee_kcal),
        weight_kg: f64::from(uctx.profile.weight_kg),
        options,
    };
    let too_slow = || {
        AppError::Unavailable("Perhitungan rencana terlalu lama, coba kurangi jumlah hari".into())
    };
    // The variety search can blow up on tight budgets. If it misses the deadline, fall back to
    // the plain model (no variety limits), which is cheap, so the user still gets a plan.
    let full_input = input.clone();
    let solved = match tokio::time::timeout(
        SOLVE_TIMEOUT,
        tokio::task::spawn_blocking(move || survival::solve(&full_input)),
    )
    .await
    {
        Ok(joined) => joined.map_err(|e| AppError::Internal(e.into()))?,
        Err(_) => {
            tracing::warn!(
                days = input.days,
                budget = input.remaining_budget_idr,
                "variety solve timed out; falling back to the basic model"
            );
            tokio::time::timeout(
                SOLVE_TIMEOUT,
                tokio::task::spawn_blocking(move || survival::solve_basic(&input)),
            )
            .await
            .map_err(|_| too_slow())?
            .map_err(|e| AppError::Internal(e.into()))?
        }
    };

    let plan = match solved {
        Ok(p) => p,
        Err(SurvivalError::Infeasible {
            min_budget_needed_idr,
        }) => {
            return Err(AppError::Infeasible {
                message: match min_budget_needed_idr {
                    Some(m) => format!(
                        "Budget tidak cukup untuk {} hari. Perkiraan minimal {}.",
                        req.days_count,
                        domain::money::format_idr(m)
                    ),
                    None => "Tidak ada menu yang cocok di sekitar untuk menyusun rencana.".into(),
                },
                details: json!({ "min_budget_needed_idr": min_budget_needed_idr }),
            });
        }
        Err(SurvivalError::InvalidInput(m)) => return Err(AppError::ValidationMessage(m)),
    };

    let data = SurvivalPlanData {
        plan_id: db::new_id(),
        created_at: Utc::now(),
        remaining_budget_idr: req.remaining_budget_idr,
        total_cost_idr: plan.total_cost_idr,
        budget_left_idr: req.remaining_budget_idr - plan.total_cost_idr,
        min_nutrition_score: (plan.min_nutrition_score * 10.0).round() / 10.0,
        relaxed: plan.relaxed,
        notes: plan.notes,
        disclaimer: DISCLAIMER.to_string(),
        days: plan
            .days
            .into_iter()
            .map(|d| PlannedDayDto {
                day: d.day,
                total_cost_idr: d.total_cost_idr,
                total_calories: d.total_calories,
                total_protein_g: (d.total_protein_g * 10.0).round() / 10.0,
                meals: d
                    .meals
                    .into_iter()
                    .map(|m| {
                        let (steps, needs_rice_cooker) = match m.option.kind {
                            OptionKind::Recipe => {
                                recipe_info.get(&m.option.id).cloned().unwrap_or_default()
                            }
                            OptionKind::Menu => Default::default(),
                        };
                        PlannedMealDto {
                            slot: slot_str(m.slot).to_string(),
                            kind: match m.option.kind {
                                OptionKind::Menu => "menu",
                                OptionKind::Recipe => "recipe",
                            }
                            .to_string(),
                            id: m.option.id,
                            title: m.option.title,
                            price_idr: m.option.price_idr,
                            nutrition: NutritionDto::new(
                                m.option.calories,
                                m.option.protein_g,
                                m.option.carbs_g,
                                m.option.fat_g,
                            ),
                            steps,
                            needs_rice_cooker,
                        }
                    })
                    .collect(),
            })
            .collect(),
    };
    db::planner::insert_plan(
        &state.db,
        data.plan_id,
        user.id,
        req.remaining_budget_idr,
        req.days_count as i32,
        req.has_rice_cooker,
        &serde_json::to_value(&data).map_err(|e| AppError::Internal(e.into()))?,
    )
    .await?;
    ok(data)
}

/// The most recent plan.
#[utoipa::path(
    get, path = "/planner/survival-mode/latest", tag = "planner", security(("bearer" = [])),
    responses(
        (status = 200, description = "Latest plan", body = ApiResponse<SurvivalPlanData>),
        (status = 404, description = "No plan yet", body = crate::error::ErrorBody),
    )
)]
async fn latest_plan(State(state): State<AppState>, user: AuthUser) -> ApiResult<SurvivalPlanData> {
    let (_, value, _) = db::planner::latest_plan(&state.db, user.id)
        .await?
        .ok_or(AppError::NotFound("Rencana"))?;
    let data: SurvivalPlanData =
        serde_json::from_value(value).map_err(|e| AppError::Internal(e.into()))?;
    ok(data)
}
