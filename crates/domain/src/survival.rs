//! Survival ("Mode Tanggal Tua") planner.
//!
//! Chooses exactly one option (warung menu or home recipe) for every
//! day/slot so that the whole plan fits the remaining budget while meeting
//! daily calorie and protein floors. The problem is modelled as a 0/1 ILP
//! (`x[d][s][k]`) and solved with `good_lp` + `microlp`.
//!
//! # Nutrition score (`skor_gizi`)
//!
//! For an option `k` used in a slot, with per-slot targets
//! `kcal_target = TDEE / 3` and `protein_target = protein_floor / 3`:
//!
//! ```text
//! kcal_score    = max(0, 1 - |kcal - kcal_target| / kcal_target)   // closeness
//! protein_score = min(1, protein / protein_target)                 // attainment
//! skor_gizi     = 0.5 * kcal_score + 0.5 * protein_score           // 0..=1
//! ```
//!
//! The objective maximises `Σ x·skor_gizi − λ·Σ x·price` with a small `λ`
//! so that, among equally nutritious plans, the cheaper one wins.
//!
//! # Floors and relaxation
//!
//! * calorie floor = `max(0.8·TDEE, BMR)`, protein floor = `0.8 g · weight`
//! * variety is tried in tiers: every meal a different option (each option at
//!   most once overall), then at most twice, then at most three times, then no limit. The
//!   first tier that is feasible wins, so a plan only repeats a dish when the
//!   budget and the available options force it.
//! * while variety is enforced (the first two tiers) one main-ingredient family (telur, ayam, tempe,
//!   ...) may fill at most one meal per day on average, so a plan is not eggs all week.
//! * variety is worth more than the full calorie floor: every limited variety tier is tried at
//!   each calorie floor `0.8·TDEE → 0.7·TDEE → BMR` (never below BMR) before the plan is
//!   allowed to repeat a dish without limit. A guest with a narrow pool (GERD plus a rice cooker)
//!   therefore gets different meals at a lower calorie floor, not one meal nine times.

use std::collections::HashMap;

use good_lp::{microlp, variable, Expression, ProblemVariables, Solution, SolverModel, Variable};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Slots per day, in plan order.
const SLOTS: [MealSlot; 3] = [MealSlot::Pagi, MealSlot::Siang, MealSlot::Malam];
/// Maximum candidates kept per slot before building the model.
const MAX_OPTIONS_PER_SLOT: usize = 60;
/// Candidates kept per slot by nutrition-per-price ratio.
const TOP_BY_RATIO: usize = 36;
/// Candidates kept per slot by each "extreme" criterion (cheapest, kcal/price,
/// protein/price). These keep the model able to reach feasibility.
const TOP_BY_EXTREME: usize = 8;
/// Price penalty per rupiah in the objective (tie-breaker towards cheaper plans).
const PRICE_LAMBDA: f64 = 1e-5;
/// Smoothing added to prices when computing ratios (avoids division by zero).
const RATIO_PRICE_SMOOTHING: f64 = 500.0;
/// Daily protein floor per kilogram of body weight, in grams.
const PROTEIN_G_PER_KG: f64 = 0.8;
/// Maximum number of times one option may be used across all days in the second variety tier.
const MAX_REPEATS_TOTAL: usize = 2;
/// Variety tiers, strictest first: `Some(n)` = one option at most `n` times overall (and at most
/// once per day); `None` = no variety limit.
const VARIETY_LADDER: [Option<usize>; 4] = [Some(1), Some(MAX_REPEATS_TOTAL), Some(3), None];
/// The "at most three uses" tier is skipped above this many days: on 10- and 14-day plans its
/// branch-and-bound search did not finish within the API's time limit (7 days: ~0.7 s).
const MAX_DAYS_FOR_THIRD_TIER: u32 = 7;
/// Row scaling for numerical stability of the solver.
const PRICE_SCALE: f64 = 1_000.0;
const KCAL_SCALE: f64 = 100.0;

/// Meal slot of a day.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MealSlot {
    /// Breakfast.
    Pagi,
    /// Lunch.
    Siang,
    /// Dinner.
    Malam,
}

impl MealSlot {
    fn index(self) -> usize {
        match self {
            Self::Pagi => 0,
            Self::Siang => 1,
            Self::Malam => 2,
        }
    }
}

/// Where an option comes from.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    /// A nearby warung menu item.
    Menu,
    /// A home-cooked boarding-house recipe.
    Recipe,
}

/// A selectable meal option.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurvivalOption {
    /// Unique identifier (menu or recipe id).
    pub id: String,
    /// Menu or recipe.
    pub kind: OptionKind,
    /// Display title.
    pub title: String,
    /// Price in rupiah.
    pub price_idr: i64,
    /// Energy in kcal.
    pub calories: i32,
    /// Protein in grams.
    pub protein_g: f32,
    /// Carbohydrates in grams.
    pub carbs_g: f32,
    /// Fat in grams.
    pub fat_g: f32,
    /// Slots where this option may be used.
    pub slots: Vec<MealSlot>,
    /// Main-ingredient family (see [`main_ingredient`]); `None` = not capped.
    #[serde(default)]
    pub group: Option<String>,
}

/// Main-ingredient family of a dish, from the words of its title (first match wins).
///
/// Used to keep a plan from being built around one protein, for example five egg dishes out of
/// nine meals. Unrecognised titles return `None` and are never capped.
pub fn main_ingredient(title: &str) -> Option<&'static str> {
    const FAMILIES: [(&str, &[&str]); 10] = [
        ("telur", &["telur"]),
        ("ayam", &["ayam"]),
        ("daging", &["kornet", "sapi", "daging", "rendang", "bakso"]),
        (
            "ikan",
            &[
                "ikan", "lele", "nila", "tongkol", "teri", "sarden", "tuna", "udang", "cumi",
                "bandeng",
            ],
        ),
        ("tempe", &["tempe"]),
        ("tahu", &["tahu"]),
        ("kacang", &["kacang"]),
        ("mie", &["mie", "bakmi", "bihun", "kwetiau"]),
        ("oat", &["oat", "oatmeal"]),
        ("umbi", &["singkong", "ubi", "kentang"]),
    ];
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    FAMILIES
        .iter()
        .find(|(_, keys)| keys.iter().any(|k| words.contains(k)))
        .map(|(family, _)| *family)
}

/// Solver input. `options` must already be filtered by the Medical Guard and
/// the rice-cooker requirement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurvivalInput {
    /// Remaining budget for the whole period, in rupiah.
    pub remaining_budget_idr: i64,
    /// Number of days to plan (1..=14).
    pub days: u32,
    /// Basal metabolic rate in kcal/day.
    pub bmr_kcal: f64,
    /// Total daily energy expenditure in kcal/day.
    pub tdee_kcal: f64,
    /// Body weight in kg.
    pub weight_kg: f64,
    /// Candidate options.
    pub options: Vec<SurvivalOption>,
}

/// One planned meal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlannedMeal {
    /// Slot of the meal.
    pub slot: MealSlot,
    /// Chosen option.
    pub option: SurvivalOption,
}

/// Plan for one day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DayPlan {
    /// 1-based day number.
    pub day: u32,
    /// Meals in Pagi, Siang, Malam order.
    pub meals: Vec<PlannedMeal>,
    /// Sum of meal prices.
    pub total_cost_idr: i64,
    /// Sum of meal calories.
    pub total_calories: i32,
    /// Sum of meal protein in grams.
    pub total_protein_g: f32,
}

/// Complete survival plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurvivalPlan {
    /// Per-day plans.
    pub days: Vec<DayPlan>,
    /// Total cost over all days.
    pub total_cost_idr: i64,
    /// Mean daily nutrition score, 0..=100.
    pub min_nutrition_score: f32,
    /// True when the calorie floor had to be lowered.
    pub relaxed: bool,
    /// Human-readable notes (Indonesian).
    pub notes: Vec<String>,
}

/// Errors returned by [`solve`].
#[derive(Debug, Error)]
pub enum SurvivalError {
    /// The input failed validation.
    #[error("input tidak valid: {0}")]
    InvalidInput(String),
    /// No plan satisfies the constraints, even after relaxation.
    #[error("tidak ada rencana yang memenuhi batas gizi dengan anggaran ini")]
    Infeasible {
        /// Minimum budget at which a plan exists, when one exists at all.
        min_budget_needed_idr: Option<i64>,
    },
}

/// A pruned candidate for a slot.
#[derive(Copy, Clone)]
struct Candidate {
    /// Index into `SurvivalInput::options`.
    option: usize,
    /// `skor_gizi` of the option in this slot, 0..=1.
    score: f64,
}

/// Floors and constraint set of one solver attempt.
#[derive(Copy, Clone)]
struct Attempt {
    kcal_floor: f64,
    protein_floor: f64,
    /// See [`VARIETY_LADDER`].
    max_uses: Option<usize>,
}

/// What the model optimises.
#[derive(Copy, Clone)]
enum Goal {
    /// Maximise nutrition score, penalising price, within `budget`.
    BestPlan { budget: i64 },
    /// Minimise total price, ignoring the budget.
    CheapestPlan,
}

/// Selected candidate index (into the slot's candidate list) per day and slot.
type Selection = Vec<[usize; 3]>;

/// Computes `skor_gizi` (0..=1) of an option for a slot target.
fn nutrition_score(option: &SurvivalOption, kcal_target: f64, protein_target: f64) -> f64 {
    let kcal_score = if kcal_target > 0.0 {
        (1.0 - (f64::from(option.calories) - kcal_target).abs() / kcal_target).max(0.0)
    } else {
        1.0
    };
    let protein_score = if protein_target > 0.0 {
        (f64::from(option.protein_g) / protein_target).min(1.0)
    } else {
        1.0
    };
    0.5 * kcal_score + 0.5 * protein_score
}

fn validate(input: &SurvivalInput) -> Result<(), SurvivalError> {
    let invalid = |msg: &str| Err(SurvivalError::InvalidInput(msg.to_owned()));
    if !(1..=14).contains(&input.days) {
        return invalid("jumlah hari harus antara 1 dan 14");
    }
    if input.remaining_budget_idr < 0 {
        return invalid("sisa anggaran tidak boleh negatif");
    }
    if input.options.is_empty() {
        return invalid("daftar pilihan menu tidak boleh kosong");
    }
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if !positive(input.bmr_kcal) || !positive(input.tdee_kcal) || !positive(input.weight_kg) {
        return invalid("BMR, TDEE, dan berat badan harus bernilai positif");
    }
    let mut seen = std::collections::HashSet::new();
    for option in &input.options {
        if option.price_idr < 0 {
            return invalid("harga pilihan menu tidak boleh negatif");
        }
        if option.calories < 0 || !option.protein_g.is_finite() || option.protein_g < 0.0 {
            return invalid("kalori dan protein pilihan menu tidak boleh negatif");
        }
        if !seen.insert(option.id.as_str()) {
            return invalid("id pilihan menu harus unik");
        }
    }
    Ok(())
}

/// Takes the indices of the `n` best entries by `key` (descending) into `keep`.
fn keep_top(keep: &mut [bool], keys: &[f64], n: usize) {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by(|&a, &b| keys[b].total_cmp(&keys[a]).then(a.cmp(&b)));
    for &i in order.iter().take(n) {
        keep[i] = true;
    }
}

/// Builds the pruned candidate list of every slot.
fn build_candidates(
    input: &SurvivalInput,
    kcal_target: f64,
    protein_target: f64,
) -> [Vec<Candidate>; 3] {
    let mut result: [Vec<Candidate>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for slot in SLOTS {
        let all: Vec<Candidate> = input
            .options
            .iter()
            .enumerate()
            .filter(|(_, o)| o.slots.contains(&slot))
            .map(|(i, o)| Candidate {
                option: i,
                score: nutrition_score(o, kcal_target, protein_target),
            })
            .collect();
        if all.len() <= MAX_OPTIONS_PER_SLOT {
            result[slot.index()] = all;
            continue;
        }
        let smoothed =
            |c: &Candidate| input.options[c.option].price_idr as f64 + RATIO_PRICE_SMOOTHING;
        let ratio: Vec<f64> = all.iter().map(|c| c.score / smoothed(c)).collect();
        let cheap: Vec<f64> = all.iter().map(|c| -smoothed(c)).collect();
        let kcal: Vec<f64> = all
            .iter()
            .map(|c| f64::from(input.options[c.option].calories) / smoothed(c))
            .collect();
        let protein: Vec<f64> = all
            .iter()
            .map(|c| f64::from(input.options[c.option].protein_g) / smoothed(c))
            .collect();
        let mut keep = vec![false; all.len()];
        keep_top(&mut keep, &ratio, TOP_BY_RATIO);
        keep_top(&mut keep, &cheap, TOP_BY_EXTREME);
        keep_top(&mut keep, &kcal, TOP_BY_EXTREME);
        keep_top(&mut keep, &protein, TOP_BY_EXTREME);
        result[slot.index()] = all
            .into_iter()
            .zip(keep)
            .filter_map(|(c, k)| k.then_some(c))
            .collect();
    }
    result
}

/// Builds and solves one model. `None` means infeasible.
fn solve_model(
    input: &SurvivalInput,
    candidates: &[Vec<Candidate>; 3],
    attempt: Attempt,
    goal: Goal,
) -> Option<Selection> {
    let days = input.days as usize;
    let mut problem = ProblemVariables::new();
    // vars[d][s][j] pairs with candidates[s][j].
    let vars: Vec<[Vec<Variable>; 3]> = (0..days)
        .map(|_| {
            std::array::from_fn(|s| problem.add_vector(variable().binary(), candidates[s].len()))
        })
        .collect();

    let price = |c: &Candidate| input.options[c.option].price_idr as f64;
    let mut objective = Expression::with_capacity(days * 3 * MAX_OPTIONS_PER_SLOT);
    for day_vars in &vars {
        for (s, slot_vars) in day_vars.iter().enumerate() {
            for (var, cand) in slot_vars.iter().zip(&candidates[s]) {
                let coeff = match goal {
                    Goal::BestPlan { .. } => cand.score - PRICE_LAMBDA * price(cand),
                    Goal::CheapestPlan => price(cand) / PRICE_SCALE,
                };
                objective.add_mul(coeff, *var);
            }
        }
    }
    let unsolved = match goal {
        Goal::BestPlan { .. } => problem.maximise(objective),
        Goal::CheapestPlan => problem.minimise(objective),
    };
    let mut model = unsolved.using(microlp);

    // Exactly one option per day and slot.
    for day_vars in &vars {
        for slot_vars in day_vars {
            let mut one = Expression::with_capacity(slot_vars.len());
            for var in slot_vars {
                one.add_mul(1.0, *var);
            }
            model.add_constraint(one.eq(1.0));
        }
    }

    // Total budget.
    if let Goal::BestPlan { budget } = goal {
        let mut spend = Expression::with_capacity(days * 3 * MAX_OPTIONS_PER_SLOT);
        for day_vars in &vars {
            for (s, slot_vars) in day_vars.iter().enumerate() {
                for (var, cand) in slot_vars.iter().zip(&candidates[s]) {
                    spend.add_mul(price(cand) / PRICE_SCALE, *var);
                }
            }
        }
        model.add_constraint(spend.leq(budget as f64 / PRICE_SCALE));
    }

    // Daily calorie and protein floors.
    for day_vars in &vars {
        let mut kcal = Expression::with_capacity(3 * MAX_OPTIONS_PER_SLOT);
        let mut protein = Expression::with_capacity(3 * MAX_OPTIONS_PER_SLOT);
        for (s, slot_vars) in day_vars.iter().enumerate() {
            for (var, cand) in slot_vars.iter().zip(&candidates[s]) {
                let option = &input.options[cand.option];
                kcal.add_mul(f64::from(option.calories) / KCAL_SCALE, *var);
                protein.add_mul(f64::from(option.protein_g), *var);
            }
        }
        model.add_constraint(kcal.geq(attempt.kcal_floor / KCAL_SCALE));
        model.add_constraint(protein.geq(attempt.protein_floor));
    }

    // Variety: once per day, at most `max_uses` times overall.
    if let Some(max_uses) = attempt.max_uses {
        let mut overall: HashMap<usize, Vec<Variable>> = HashMap::new();
        for day_vars in &vars {
            let mut daily: HashMap<usize, Vec<Variable>> = HashMap::new();
            for (s, slot_vars) in day_vars.iter().enumerate() {
                for (var, cand) in slot_vars.iter().zip(&candidates[s]) {
                    daily.entry(cand.option).or_default().push(*var);
                    overall.entry(cand.option).or_default().push(*var);
                }
            }
            for group in daily.into_values().filter(|g| g.len() > 1) {
                let mut sum = Expression::with_capacity(group.len());
                for var in group {
                    sum.add_mul(1.0, var);
                }
                model.add_constraint(sum.leq(1.0));
            }
        }
        for group in overall.into_values().filter(|g| g.len() > max_uses) {
            let mut sum = Expression::with_capacity(group.len());
            for var in group {
                sum.add_mul(1.0, var);
            }
            model.add_constraint(sum.leq(max_uses as f64));
        }

        // One main-ingredient family fills at most `days` meals (one per day on average).
        let mut by_family: HashMap<&str, Vec<Variable>> = HashMap::new();
        for day_vars in &vars {
            for (s, slot_vars) in day_vars.iter().enumerate() {
                for (var, cand) in slot_vars.iter().zip(&candidates[s]) {
                    if let Some(family) = input.options[cand.option].group.as_deref() {
                        by_family.entry(family).or_default().push(*var);
                    }
                }
            }
        }
        for group in by_family.into_values().filter(|g| g.len() > days) {
            let mut sum = Expression::with_capacity(group.len());
            for var in group {
                sum.add_mul(1.0, var);
            }
            model.add_constraint(sum.leq(days as f64));
        }
    }

    // Every solver failure (infeasible, or an internal limit on a degenerate
    // model) means "no plan for this attempt"; callers fall through the ladder.
    let solution = model.solve().ok()?;
    let selection = vars
        .iter()
        .map(|day_vars| {
            std::array::from_fn(|s| {
                day_vars[s]
                    .iter()
                    .position(|v| solution.value(*v) > 0.5)
                    .unwrap_or(0)
            })
        })
        .collect::<Selection>();
    // A binary assignment that picked nothing would be silently wrong; the
    // equality constraints make this impossible for a feasible solution, but
    // verify cheaply.
    let all_chosen = vars.iter().zip(&selection).all(|(day_vars, sel)| {
        (0..3).all(|s| {
            day_vars[s]
                .get(sel[s])
                .is_some_and(|v| solution.value(*v) > 0.5)
        })
    });
    all_chosen.then_some(selection)
}

/// Assembles the public plan from a solver selection.
fn build_plan(
    input: &SurvivalInput,
    candidates: &[Vec<Candidate>; 3],
    selection: &Selection,
    relaxed: bool,
    notes: Vec<String>,
) -> SurvivalPlan {
    let mut days = Vec::with_capacity(selection.len());
    let mut total_cost = 0_i64;
    let mut score_sum = 0.0;
    for (d, sel) in selection.iter().enumerate() {
        let mut meals = Vec::with_capacity(3);
        let (mut cost, mut calories, mut protein) = (0_i64, 0_i32, 0_f32);
        let mut day_score = 0.0;
        for (s, slot) in SLOTS.into_iter().enumerate() {
            let cand = candidates[s][sel[s]];
            let option = &input.options[cand.option];
            cost += option.price_idr;
            calories += option.calories;
            protein += option.protein_g;
            day_score += cand.score;
            meals.push(PlannedMeal {
                slot,
                option: option.clone(),
            });
        }
        total_cost += cost;
        score_sum += day_score / 3.0;
        days.push(DayPlan {
            day: d as u32 + 1,
            meals,
            total_cost_idr: cost,
            total_calories: calories,
            total_protein_g: protein,
        });
    }
    let mean = score_sum / selection.len() as f64;
    SurvivalPlan {
        days,
        total_cost_idr: total_cost,
        min_nutrition_score: (mean * 100.0) as f32,
        relaxed,
        notes,
    }
}

/// Solves the survival plan.
///
/// Returns [`SurvivalError::InvalidInput`] for bad input and
/// [`SurvivalError::Infeasible`] when no plan fits even after dropping the
/// variety constraints and lowering the calorie floor down to BMR.
pub fn solve(input: &SurvivalInput) -> Result<SurvivalPlan, SurvivalError> {
    solve_with(input, &VARIETY_LADDER)
}

/// Fast fallback for when [`solve`] takes too long: one model without any variety limit (the
/// plan says so in its notes). It is the last tier of [`solve`], which is cheap on its own.
pub fn solve_basic(input: &SurvivalInput) -> Result<SurvivalPlan, SurvivalError> {
    solve_with(input, &[None])
}

fn solve_with(
    input: &SurvivalInput,
    ladder: &[Option<usize>],
) -> Result<SurvivalPlan, SurvivalError> {
    validate(input)?;

    let protein_floor = PROTEIN_G_PER_KG * input.weight_kg;
    let kcal_target = input.tdee_kcal / 3.0;
    let protein_target = protein_floor / 3.0;
    let candidates = build_candidates(input, kcal_target, protein_target);

    // Calorie floor ladder: 0.8*TDEE -> 0.7*TDEE -> BMR, never below BMR.
    let mut floors: Vec<f64> = Vec::with_capacity(3);
    for floor in [
        (0.8 * input.tdee_kcal).max(input.bmr_kcal),
        (0.7 * input.tdee_kcal).max(input.bmr_kcal),
        input.bmr_kcal,
    ] {
        if floors.last().is_none_or(|&last| floor < last) {
            floors.push(floor);
        }
    }

    let no_plan = candidates.iter().any(Vec::is_empty);
    if !no_plan {
        let goal = Goal::BestPlan {
            budget: input.remaining_budget_idr,
        };
        // Limited-variety tiers first (at every calorie floor), the unlimited tier last.
        for unlimited in [false, true] {
            for (level, &kcal_floor) in floors.iter().enumerate() {
                for &max_uses in ladder.iter().filter(|u| u.is_none() == unlimited) {
                    if max_uses == Some(3) && input.days > MAX_DAYS_FOR_THIRD_TIER {
                        continue;
                    }
                    let attempt = Attempt {
                        kcal_floor,
                        protein_floor,
                        max_uses,
                    };
                    let Some(selection) = solve_model(input, &candidates, attempt, goal) else {
                        continue;
                    };
                    let mut notes = Vec::new();
                    if max_uses.is_none() {
                        notes.push(
                            "Variasi menu tidak bisa dipenuhi dengan anggaran dan pilihan yang \
                             tersedia, jadi menu yang sama bisa muncul lebih dari sekali."
                                .to_owned(),
                        );
                    }
                    let relaxed = level > 0;
                    if relaxed {
                        notes.push(format!(
                            "Anggaran terlalu ketat untuk target kalori normal, jadi batas kalori \
                             harian diturunkan menjadi {} kkal.",
                            kcal_floor.round() as i64
                        ));
                    }
                    return Ok(build_plan(input, &candidates, &selection, relaxed, notes));
                }
            }
        }
    }

    // Minimum budget: cheapest plan at the lowest floor without variety, which
    // is the least demanding configuration the ladder can reach.
    let min_budget_needed_idr = if no_plan {
        None
    } else {
        let attempt = Attempt {
            kcal_floor: *floors.last().unwrap_or(&input.bmr_kcal),
            protein_floor,
            max_uses: None,
        };
        solve_model(input, &candidates, attempt, Goal::CheapestPlan).map(|selection| {
            selection
                .iter()
                .map(|sel| {
                    (0..3)
                        .map(|s| input.options[candidates[s][sel[s]].option].price_idr)
                        .sum::<i64>()
                })
                .sum()
        })
    };
    Err(SurvivalError::Infeasible {
        min_budget_needed_idr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn option(id: &str, price: i64, kcal: i32, protein: f32, slots: &[MealSlot]) -> SurvivalOption {
        SurvivalOption {
            id: id.to_owned(),
            kind: OptionKind::Menu,
            title: id.to_owned(),
            price_idr: price,
            calories: kcal,
            protein_g: protein,
            carbs_g: kcal as f32 * 0.1,
            fat_g: kcal as f32 * 0.03,
            slots: slots.to_vec(),
            group: None,
        }
    }

    /// ~100 deterministic options with prices 4k..15k, mixed menus/recipes.
    fn blueprint_options() -> Vec<SurvivalOption> {
        let mut state = 12_345_u64;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as f64 / f64::from(1_u32 << 31)
        };
        (0..100)
            .map(|i| {
                let price = 4_000 + (next() * 11_000.0) as i64 / 500 * 500;
                let thousands = price as f64 / 1_000.0;
                let slots = match i % 4 {
                    0 => vec![MealSlot::Pagi],
                    1 => vec![MealSlot::Siang, MealSlot::Malam],
                    _ => SLOTS.to_vec(),
                };
                let mut o = option(
                    &format!("opt-{i}"),
                    price,
                    (300.0 + 55.0 * thousands + next() * 120.0) as i32,
                    (10.0 + 1.8 * thousands + next() * 6.0) as f32,
                    &slots,
                );
                if i % 3 == 0 {
                    o.kind = OptionKind::Recipe;
                }
                o
            })
            .collect()
    }

    fn blueprint_input(budget: i64, days: u32) -> SurvivalInput {
        SurvivalInput {
            remaining_budget_idr: budget,
            days,
            bmr_kcal: 1612.5,
            tdee_kcal: 2217.0,
            weight_kg: 65.0,
            options: blueprint_options(),
        }
    }

    fn assert_variety(plan: &SurvivalPlan) {
        let mut overall: HashMap<&str, usize> = HashMap::new();
        for day in &plan.days {
            let mut daily: HashMap<&str, usize> = HashMap::new();
            for meal in &day.meals {
                *daily.entry(meal.option.id.as_str()).or_default() += 1;
                *overall.entry(meal.option.id.as_str()).or_default() += 1;
            }
            assert!(
                daily.values().all(|&n| n == 1),
                "repeat within day {}",
                day.day
            );
        }
        assert!(
            overall.values().all(|&n| n <= 2),
            "option used more than twice"
        );
    }

    #[test]
    fn blueprint_example_is_feasible_and_fast() {
        let input = blueprint_input(60_000, 3);
        let started = Instant::now();
        let plan = solve(&input).expect("feasible");
        assert!(
            started.elapsed().as_secs_f64() < 1.0,
            "took {:?}",
            started.elapsed()
        );

        assert!(!plan.relaxed);
        assert!(plan.total_cost_idr <= 60_000);
        assert_eq!(plan.days.len(), 3);
        let summed: i64 = plan.days.iter().map(|d| d.total_cost_idr).sum();
        assert_eq!(summed, plan.total_cost_idr);
        for (i, day) in plan.days.iter().enumerate() {
            assert_eq!(day.day, i as u32 + 1);
            let slots: Vec<MealSlot> = day.meals.iter().map(|m| m.slot).collect();
            assert_eq!(slots, SLOTS);
            for meal in &day.meals {
                assert!(meal.option.slots.contains(&meal.slot));
            }
            assert!(f64::from(day.total_calories) >= 0.8 * 2217.0);
            assert!(f64::from(day.total_protein_g) >= 0.8 * 65.0 - 1e-3);
        }
        assert!((0.0..=100.0).contains(&plan.min_nutrition_score));
        assert!(plan.min_nutrition_score > 30.0);
        assert_variety(&plan);
    }

    #[test]
    fn tiny_budget_is_infeasible_with_min_budget() {
        let err = solve(&blueprint_input(10_000, 3)).unwrap_err();
        let SurvivalError::Infeasible {
            min_budget_needed_idr: Some(needed),
        } = err
        else {
            panic!("expected infeasible with min budget, got {err:?}");
        };
        assert!(needed > 10_000);
        // The reported minimum must itself be achievable.
        let plan = solve(&blueprint_input(needed, 3)).expect("min budget is sufficient");
        assert!(plan.total_cost_idr <= needed);
        // And one step lower must not be.
        assert!(solve(&blueprint_input(needed - 1, 3)).is_err());
    }

    #[test]
    fn missing_slot_options_are_infeasible_without_min_budget() {
        let input = SurvivalInput {
            remaining_budget_idr: 100_000,
            days: 1,
            bmr_kcal: 1500.0,
            tdee_kcal: 2000.0,
            weight_kg: 60.0,
            options: vec![option(
                "a",
                5_000,
                600,
                20.0,
                &[MealSlot::Pagi, MealSlot::Siang],
            )],
        };
        assert!(matches!(
            solve(&input),
            Err(SurvivalError::Infeasible {
                min_budget_needed_idr: None
            })
        ));
    }

    fn three_slot_options(kcal: i32) -> Vec<SurvivalOption> {
        (0..3)
            .map(|i| option(&format!("o{i}"), 5_000 + i * 500, kcal, 20.0, &SLOTS))
            .collect()
    }

    #[test]
    fn calorie_floor_is_relaxed_to_70_percent_tdee() {
        // 3 x 520 = 1560: below 0.8*2200 = 1760 but above 0.7*2200 = 1540.
        let input = SurvivalInput {
            remaining_budget_idr: 50_000,
            days: 1,
            bmr_kcal: 1000.0,
            tdee_kcal: 2200.0,
            weight_kg: 60.0,
            options: three_slot_options(520),
        };
        let plan = solve(&input).expect("feasible after relaxation");
        assert!(plan.relaxed);
        assert!(plan.days[0].total_calories >= 1540);
        assert!(plan.notes.iter().any(|n| n.contains("1540")));
    }

    #[test]
    fn calorie_floor_is_relaxed_down_to_bmr_but_not_below() {
        let mut input = SurvivalInput {
            remaining_budget_idr: 50_000,
            days: 1,
            bmr_kcal: 1400.0,
            tdee_kcal: 2200.0,
            weight_kg: 60.0,
            options: three_slot_options(480), // 1440 kcal/day
        };
        let plan = solve(&input).expect("feasible at BMR floor");
        assert!(plan.relaxed);
        assert!(plan.days[0].total_calories >= 1400);

        // Below BMR is never accepted.
        input.options = three_slot_options(450); // 1350 < BMR
        assert!(matches!(
            solve(&input),
            Err(SurvivalError::Infeasible { .. })
        ));
    }

    #[test]
    fn variety_is_enforced_and_dropped_only_when_needed() {
        // One excellent cheap option and several decent ones: without variety
        // the planner would repeat the excellent one all day.
        let mut options = vec![option("star", 4_000, 800, 40.0, &SLOTS)];
        options.extend((0..8).map(|i| option(&format!("alt{i}"), 6_000, 700, 25.0, &SLOTS)));
        let input = SurvivalInput {
            remaining_budget_idr: 200_000,
            days: 3,
            bmr_kcal: 1500.0,
            tdee_kcal: 2000.0,
            weight_kg: 60.0,
            options,
        };
        let plan = solve(&input).expect("feasible");
        assert!(plan.notes.is_empty());
        assert_variety(&plan);

        // Only two options for nine meals: three different meals a day are impossible, so the
        // variety limits cannot hold at any tier.
        let tight = SurvivalInput {
            options: three_slot_options(700).into_iter().take(2).collect(),
            ..input
        };
        let plan = solve(&tight).expect("feasible once variety is dropped");
        assert!(!plan.relaxed);
        assert!(plan.notes.iter().any(|n| n.contains("Variasi")));
        assert_eq!(plan.days.len(), 3);
    }

    #[test]
    fn variety_is_preferred_over_the_full_calorie_floor() {
        // One heavy option meets the full floor but can only be used on its own for every meal;
        // six lighter ones only reach the floor when it is lowered. The plan must pick the
        // varied meals at the lower floor instead of repeating the heavy one nine times.
        let mut options = vec![option("heavy", 4_000, 700, 25.0, &SLOTS)];
        options.extend((0..6).map(|i| option(&format!("light{i}"), 5_000, 550, 25.0, &SLOTS)));
        let input = SurvivalInput {
            remaining_budget_idr: 300_000,
            days: 3,
            bmr_kcal: 1500.0,
            tdee_kcal: 2400.0,
            weight_kg: 60.0,
            options,
        };
        let plan = solve(&input).expect("feasible");
        assert!(plan.relaxed, "the calorie floor must be lowered to keep variety");
        assert!(
            !plan.notes.iter().any(|n| n.contains("Variasi")),
            "variety must be kept"
        );
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for meal in plan.days.iter().flat_map(|d| &d.meals) {
            *uses.entry(meal.option.id.as_str()).or_default() += 1;
        }
        // Nine meals with at most three uses each: the heavy option cannot fill the plan.
        assert!(uses.values().all(|&n| n <= 3), "no option more than three times: {uses:?}");
    }

    #[test]
    fn every_meal_is_a_different_option_when_the_pool_allows_it() {
        // 24 options for 2 days x 3 slots: nothing has to repeat, so nothing may.
        let options: Vec<SurvivalOption> = (0..24)
            .map(|i| {
                option(
                    &format!("o{i}"),
                    5_000 + (i as i64 % 4) * 500,
                    600 + (i % 5) * 20,
                    22.0 + (i % 3) as f32,
                    &SLOTS,
                )
            })
            .collect();
        let input = SurvivalInput {
            remaining_budget_idr: 60_000,
            days: 2,
            bmr_kcal: 1500.0,
            tdee_kcal: 2000.0,
            weight_kg: 60.0,
            options,
        };
        let plan = solve(&input).expect("feasible");
        let ids: std::collections::HashSet<&str> = plan
            .days
            .iter()
            .flat_map(|d| d.meals.iter().map(|m| m.option.id.as_str()))
            .collect();
        assert_eq!(ids.len(), 6, "all six meals must be different options");
        assert!(plan.notes.is_empty());
    }

    #[test]
    fn long_plans_degrade_gradually_instead_of_repeating_one_dish() {
        // Nine options for seven days: "at most twice" would need 11 distinct, "at most three
        // times" needs 7, so the plan must settle on three uses rather than drop all variety.
        let options: Vec<SurvivalOption> = (0..9)
            .map(|i| option(&format!("o{i}"), 6_000, 650, 25.0, &SLOTS))
            .collect();
        let input = SurvivalInput {
            remaining_budget_idr: 400_000,
            days: 7,
            bmr_kcal: 1500.0,
            tdee_kcal: 2000.0,
            weight_kg: 60.0,
            options,
        };
        let plan = solve(&input).expect("feasible");
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for meal in plan.days.iter().flat_map(|d| &d.meals) {
            *uses.entry(meal.option.id.as_str()).or_default() += 1;
        }
        assert!(uses.values().all(|&n| n <= 3), "{uses:?}");
        for day in &plan.days {
            let ids: std::collections::HashSet<&str> =
                day.meals.iter().map(|m| m.option.id.as_str()).collect();
            assert_eq!(ids.len(), 3, "repeat within day {}", day.day);
        }
    }

    #[test]
    fn solve_basic_gives_a_plan_without_variety_and_says_so() {
        let plan = solve_basic(&blueprint_input(60_000, 3)).expect("feasible");
        assert_eq!(plan.days.len(), 3);
        assert!(plan.total_cost_idr <= 60_000);
        assert!(plan.notes.iter().any(|n| n.contains("Variasi")));
    }

    #[test]
    fn main_ingredient_reads_the_family_from_the_title() {
        assert_eq!(main_ingredient("Nasi Orek Tempe Telur"), Some("telur"));
        assert_eq!(main_ingredient("Nasi Ayam Suwir Kecap"), Some("ayam"));
        assert_eq!(main_ingredient("Nasi Tumis Tahu Kecap"), Some("tahu"));
        assert_eq!(main_ingredient("Nasi Teri Tumis Bawang"), Some("ikan"));
        assert_eq!(main_ingredient("Nasi Kornet Telur"), Some("telur"));
        assert_eq!(main_ingredient("Nasi Kornet"), Some("daging"));
        // whole words only: "materi" must not read as "teri"
        assert_eq!(main_ingredient("Materi Kuliah"), None);
        assert_eq!(main_ingredient("Gado-gado"), None);
    }

    #[test]
    fn one_ingredient_family_cannot_fill_the_plan() {
        // Six excellent egg dishes against six slightly weaker dishes of other families.
        let mut options: Vec<SurvivalOption> = (0..6)
            .map(|i| {
                let mut o = option(&format!("telur{i}"), 5_000, 800, 40.0, &SLOTS);
                o.group = Some("telur".into());
                o
            })
            .collect();
        for (i, family) in ["ayam", "tempe", "tahu", "ikan", "kacang", "mie"]
            .into_iter()
            .enumerate()
        {
            let mut o = option(&format!("lain{i}"), 6_000, 700, 30.0, &SLOTS);
            o.group = Some(family.into());
            options.push(o);
        }
        let input = SurvivalInput {
            remaining_budget_idr: 200_000,
            days: 2,
            bmr_kcal: 1500.0,
            tdee_kcal: 2000.0,
            weight_kg: 60.0,
            options,
        };
        let plan = solve(&input).expect("feasible");
        let eggs = plan
            .days
            .iter()
            .flat_map(|d| &d.meals)
            .filter(|m| m.option.id.starts_with("telur"))
            .count();
        assert!(eggs <= 2, "{eggs} egg meals in a 2-day plan");
    }

    #[test]
    fn a_two_week_plan_still_solves_quickly_across_the_variety_tiers() {
        let input = blueprint_input(14 * 28_000, 14);
        let started = Instant::now();
        let plan = solve(&input).expect("feasible");
        assert!(
            started.elapsed().as_secs_f64() < 5.0,
            "took {:?}",
            started.elapsed()
        );
        assert_eq!(plan.days.len(), 14);
        assert_variety(&plan);
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        let base = blueprint_input(60_000, 3);
        let cases: Vec<SurvivalInput> = vec![
            SurvivalInput {
                days: 0,
                ..base.clone()
            },
            SurvivalInput {
                days: 15,
                ..base.clone()
            },
            SurvivalInput {
                remaining_budget_idr: -1,
                ..base.clone()
            },
            SurvivalInput {
                options: vec![],
                ..base.clone()
            },
            SurvivalInput {
                weight_kg: 0.0,
                ..base.clone()
            },
            SurvivalInput {
                tdee_kcal: f64::NAN,
                ..base.clone()
            },
            {
                let mut c = base.clone();
                c.options[0].price_idr = -5;
                c
            },
            {
                let mut c = base.clone();
                c.options[1].id = c.options[0].id.clone();
                c
            },
        ];
        for case in cases {
            assert!(matches!(solve(&case), Err(SurvivalError::InvalidInput(_))));
        }
    }

    #[test]
    fn pruning_keeps_the_cheapest_option_reachable() {
        // 200 options per slot force pruning; the only way to afford the plan
        // is to use the cheap high-calorie options, which pruning must keep.
        let mut options: Vec<SurvivalOption> = (0..200)
            .map(|i| option(&format!("exp{i}"), 12_000 + i, 500, 20.0, &SLOTS))
            .collect();
        options.extend((0..4).map(|i| option(&format!("cheap{i}"), 3_000, 600, 20.0, &SLOTS)));
        let input = SurvivalInput {
            remaining_budget_idr: 15_000,
            days: 1,
            bmr_kcal: 1500.0,
            tdee_kcal: 1800.0,
            weight_kg: 50.0,
            options,
        };
        let plan = solve(&input).expect("cheap options reachable");
        assert!(plan.total_cost_idr <= input.remaining_budget_idr);
    }
}
