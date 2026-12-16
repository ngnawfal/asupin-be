//! Smart recommendation: slot logic, hybrid scoring, diversification and reason text (plan §8).

use std::collections::HashMap;
use std::hash::Hash;

use serde::{Deserialize, Serialize};

use crate::money::format_idr;
pub use crate::survival::MealSlot;

pub const DEFAULT_RADIUS_M: u32 = 1_500;
pub const MAX_RADIUS_M: u32 = 5_000;
/// Walking speed used for `walk_minutes` (m/min, ≈ 4.8 km/h).
const WALK_M_PER_MIN: f32 = 80.0;
/// A meal is never assumed to need less than this, keeping relative error terms finite when the
/// user already ate past the daily target.
const MIN_MEAL_KCAL: f64 = 300.0;
const MIN_MEAL_PROTEIN_G: f64 = 12.0;

pub const SLOTS: [MealSlot; 3] = [MealSlot::Pagi, MealSlot::Siang, MealSlot::Malam];

/// Slot by local hour: 04:00–10:59 Pagi, 11:00–16:59 Siang, 17:00–03:59 Malam.
pub fn slot_for_hour(hour: u32) -> MealSlot {
    match hour {
        4..=10 => MealSlot::Pagi,
        11..=16 => MealSlot::Siang,
        _ => MealSlot::Malam,
    }
}

pub fn slot_label(slot: MealSlot) -> &'static str {
    match slot {
        MealSlot::Pagi => "Pagi",
        MealSlot::Siang => "Siang",
        MealSlot::Malam => "Malam",
    }
}

pub fn parse_slot(s: &str) -> Option<MealSlot> {
    match s.to_ascii_lowercase().as_str() {
        "pagi" => Some(MealSlot::Pagi),
        "siang" => Some(MealSlot::Siang),
        "malam" => Some(MealSlot::Malam),
        _ => None,
    }
}

/// Meals left today including the current slot (Pagi 3, Siang 2, Malam 1).
pub fn slots_left(slot: MealSlot) -> u32 {
    match slot {
        MealSlot::Pagi => 3,
        MealSlot::Siang => 2,
        MealSlot::Malam => 1,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Needs {
    pub calories: f64,
    pub protein_g: f64,
}

/// Nutrition still needed today (`target - eaten`); may be negative if the user overate.
pub fn remaining_today(
    target_kcal: f64,
    target_protein_g: f64,
    eaten_kcal: f64,
    eaten_protein_g: f64,
) -> Needs {
    Needs {
        calories: target_kcal - eaten_kcal,
        protein_g: target_protein_g - eaten_protein_g,
    }
}

/// `remaining_today / meals left today`, floored at a sane minimum per meal.
pub fn needs_this_meal(remaining: Needs, slot: MealSlot) -> Needs {
    let n = f64::from(slots_left(slot));
    Needs {
        calories: (remaining.calories / n).max(MIN_MEAL_KCAL),
        protein_g: (remaining.protein_g / n).max(MIN_MEAL_PROTEIN_G),
    }
}

/// Radii to try, widening from `start`: `start → 3 km → 5 km` (only larger values).
pub fn radius_ladder(start: u32) -> Vec<u32> {
    let mut v = vec![start];
    for r in [3_000, MAX_RADIUS_M] {
        if r > start {
            v.push(r);
        }
    }
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Weights {
    pub nutrition: f32,
    pub budget: f32,
    pub proximity: f32,
    pub preference: f32,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            nutrition: 0.40,
            budget: 0.25,
            proximity: 0.20,
            preference: 0.15,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub calories: i32,
    pub protein_g: f32,
    pub price_idr: i64,
    pub distance_m: f32,
    /// `0..=1`, see [`preference_from_counts`]; `0` for new users.
    pub preference: f32,
    /// Medical Guard penalty (`0..=1`).
    pub penalty: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreParts {
    pub nutrition_fit: f32,
    pub budget_fit: f32,
    pub proximity: f32,
    pub preference: f32,
    pub penalty: f32,
    /// Final score, clamped to `0..=1`.
    pub score: f32,
}

fn rel_fit(need: f64, have: f64) -> f64 {
    (1.0 - (need - have).abs() / need).clamp(0.0, 1.0)
}

/// Nutrition fit: `1 − mean(|need − menu| / need)` over calories and protein, clamped `0..=1`.
pub fn nutrition_fit(needs: Needs, calories: i32, protein_g: f32) -> f32 {
    let cal = rel_fit(needs.calories, f64::from(calories));
    let pro = rel_fit(needs.protein_g, f64::from(protein_g));
    ((cal + pro) / 2.0) as f32
}

/// Budget fit: cheaper is better but a menu that exactly uses the budget still scores `0.2`.
pub fn budget_fit(price_idr: i64, budget_idr: i64) -> f32 {
    if budget_idr <= 0 {
        return 0.0;
    }
    (1.0 - 0.8 * price_idr as f64 / budget_idr as f64).clamp(0.0, 1.0) as f32
}

/// `exp(−distance / 800 m)`.
pub fn proximity(distance_m: f32) -> f32 {
    (-distance_m.max(0.0) / 800.0).exp()
}

/// Normalises a 30-day visit/choice count by the user's maximum count.
pub fn preference_from_counts(count: u32, max_count: u32) -> f32 {
    if max_count == 0 {
        0.0
    } else {
        (count as f32 / max_count as f32).clamp(0.0, 1.0)
    }
}

pub fn score(c: &Candidate, needs: Needs, budget_idr: i64, w: &Weights) -> ScoreParts {
    let nutrition_fit = nutrition_fit(needs, c.calories, c.protein_g);
    let budget_fit = budget_fit(c.price_idr, budget_idr);
    let proximity = proximity(c.distance_m);
    let preference = c.preference.clamp(0.0, 1.0);
    let penalty = c.penalty.clamp(0.0, 1.0);
    let raw = w.nutrition * nutrition_fit
        + w.budget * budget_fit
        + w.proximity * proximity
        + w.preference * preference
        - penalty;
    ScoreParts {
        nutrition_fit,
        budget_fit,
        proximity,
        preference,
        penalty,
        score: raw.clamp(0.0, 1.0),
    }
}

/// Sorts by score (desc; ties keep input order) and keeps at most `max_per_key` items per key
/// (e.g. per vendor), up to `limit` items overall.
pub fn select_diversified<T, K: Hash + Eq>(
    mut items: Vec<(f32, T)>,
    limit: usize,
    max_per_key: usize,
    key: impl Fn(&T) -> K,
) -> Vec<(f32, T)> {
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut per_key: HashMap<K, usize> = HashMap::new();
    let mut out = Vec::with_capacity(limit.min(items.len()));
    for item in items {
        if out.len() >= limit {
            break;
        }
        let used = per_key.entry(key(&item.1)).or_insert(0);
        if *used < max_per_key {
            *used += 1;
            out.push(item);
        }
    }
    out
}

pub fn walk_minutes(distance_m: f32) -> u32 {
    ((distance_m / WALK_M_PER_MIN).round() as u32).max(1)
}

/// Display tags that do not depend on the user's medical profile.
pub fn display_tags(protein_g: f32, price_idr: i64, budget_idr: i64) -> Vec<&'static str> {
    let mut tags = Vec::new();
    if protein_g >= 20.0 {
        tags.push("Tinggi Protein");
    }
    if budget_idr > 0 && price_idr as f64 <= 0.7 * budget_idr as f64 {
        tags.push("Ramah Budget");
    }
    tags
}

pub struct ReasonInput<'a> {
    pub slot: MealSlot,
    pub needs: Needs,
    pub protein_g: f32,
    pub price_idr: i64,
    pub budget_idr: i64,
    pub distance_m: f32,
    /// Conditions the menu is verified safe for, e.g. `["maag"]` (lowercase noun).
    pub safe_for: &'a [&'a str],
    pub warnings: usize,
}

/// Short Indonesian rationale shown to the user (template-based; an LLM may rewrite it).
pub fn reason(r: &ReasonInput<'_>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let coverage = (f64::from(r.protein_g) / r.needs.protein_g * 100.0).round() as i64;
    if r.protein_g >= 1.0 {
        let slot = slot_label(r.slot).to_lowercase();
        if coverage >= 100 {
            parts.push(format!(
                "Protein {:.0} g mencukupi kebutuhan makan {slot}mu",
                r.protein_g
            ));
        } else {
            parts.push(format!(
                "Protein {:.0} g menutup {coverage}% kebutuhan makan {slot}mu",
                r.protein_g
            ));
        }
    }
    if !r.safe_for.is_empty() {
        parts.push(format!("aman untuk {}", r.safe_for.join(" dan ")));
    } else if r.warnings > 0 {
        parts.push("perhatikan peringatan medisnya".to_string());
    }
    let left = r.budget_idr - r.price_idr;
    if left > 0 {
        parts.push(format!("masih sisa {}", format_idr(left)));
    }
    if parts.len() < 2 {
        parts.push(format!("hanya {:.0} m dari lokasimu", r.distance_m));
    }
    let last = parts.pop().unwrap_or_default();
    let head = parts.join(", ");
    if head.is_empty() {
        format!("{}.", capitalize(&last))
    } else {
        format!("{}, dan {last}.", capitalize(&head))
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn needs() -> Needs {
        Needs {
            calories: 740.0,
            protein_g: 37.0,
        }
    }

    fn cand(cal: i32, protein: f32, price: i64, dist: f32) -> Candidate {
        Candidate {
            calories: cal,
            protein_g: protein,
            price_idr: price,
            distance_m: dist,
            preference: 0.0,
            penalty: 0.0,
        }
    }

    #[test]
    fn slots_follow_local_hour() {
        assert_eq!(slot_for_hour(7), MealSlot::Pagi);
        assert_eq!(slot_for_hour(10), MealSlot::Pagi);
        assert_eq!(slot_for_hour(11), MealSlot::Siang);
        assert_eq!(slot_for_hour(15), MealSlot::Siang);
        assert_eq!(slot_for_hour(16), MealSlot::Siang);
        assert_eq!(slot_for_hour(17), MealSlot::Malam);
        assert_eq!(parse_slot("SIANG"), Some(MealSlot::Siang));
        assert_eq!(parse_slot("brunch"), None);
    }

    #[test]
    fn needs_split_remaining_across_slots_left() {
        let rem = Needs {
            calories: 1480.0,
            protein_g: 74.0,
        };
        let n = needs_this_meal(rem, MealSlot::Siang);
        assert_eq!(n.calories, 740.0);
        assert_eq!(n.protein_g, 37.0);
        // overate: floored, never zero or negative
        let n = needs_this_meal(
            Needs {
                calories: -200.0,
                protein_g: -5.0,
            },
            MealSlot::Malam,
        );
        assert_eq!(n.calories, MIN_MEAL_KCAL);
        assert_eq!(n.protein_g, MIN_MEAL_PROTEIN_G);
    }

    #[test]
    fn radius_ladder_widens() {
        assert_eq!(radius_ladder(1500), [1500, 3000, 5000]);
        assert_eq!(radius_ladder(3500), [3500, 5000]);
        assert_eq!(radius_ladder(5000), [5000]);
    }

    #[test]
    fn better_matching_menu_scores_higher() {
        let w = Weights::default();
        let good = score(&cand(740, 37.0, 15_000, 200.0), needs(), 20_000, &w);
        let bad = score(&cand(200, 3.0, 15_000, 200.0), needs(), 20_000, &w);
        assert!(good.score > bad.score);
        let near = score(&cand(740, 37.0, 15_000, 100.0), needs(), 20_000, &w);
        let far = score(&cand(740, 37.0, 15_000, 2_000.0), needs(), 20_000, &w);
        assert!(near.score > far.score);
        let cheap = score(&cand(740, 37.0, 8_000, 200.0), needs(), 20_000, &w);
        let pricey = score(&cand(740, 37.0, 20_000, 200.0), needs(), 20_000, &w);
        assert!(cheap.score > pricey.score);
        assert!(pricey.budget_fit > 0.0);
    }

    #[test]
    fn medical_penalty_lowers_score() {
        let w = Weights::default();
        let mut c = cand(740, 37.0, 15_000, 200.0);
        let clean = score(&c, needs(), 20_000, &w);
        c.penalty = 0.6;
        let penalised = score(&c, needs(), 20_000, &w);
        assert!(penalised.score < clean.score - 0.5);
    }

    #[test]
    fn diversification_caps_per_vendor() {
        let items = vec![
            (0.9, ("a", 1)),
            (0.8, ("a", 2)),
            (0.7, ("a", 3)),
            (0.6, ("b", 4)),
            (0.5, ("c", 5)),
        ];
        let out = select_diversified(items, 4, 2, |t| t.0);
        let ids: Vec<_> = out.iter().map(|(_, t)| t.1).collect();
        assert_eq!(ids, [1, 2, 4, 5]);
    }

    #[test]
    fn reason_matches_blueprint_style() {
        let text = reason(&ReasonInput {
            slot: MealSlot::Siang,
            needs: needs(),
            protein_g: 34.0,
            price_idr: 16_000,
            budget_idr: 20_000,
            distance_m: 280.0,
            safe_for: &["maag"],
            warnings: 0,
        });
        assert_eq!(
            text,
            "Protein 34 g menutup 92% kebutuhan makan siangmu, aman untuk maag, dan masih sisa Rp4.000."
        );
    }

    #[test]
    fn reason_falls_back_to_distance() {
        let text = reason(&ReasonInput {
            slot: MealSlot::Malam,
            needs: needs(),
            protein_g: 0.0,
            price_idr: 20_000,
            budget_idr: 20_000,
            distance_m: 120.0,
            safe_for: &[],
            warnings: 0,
        });
        assert_eq!(text, "Hanya 120 m dari lokasimu.");
    }

    #[test]
    fn display_tags_and_walk() {
        assert_eq!(
            display_tags(25.0, 10_000, 20_000),
            ["Tinggi Protein", "Ramah Budget"]
        );
        assert!(display_tags(10.0, 19_000, 20_000).is_empty());
        assert_eq!(walk_minutes(280.0), 4);
        assert_eq!(walk_minutes(5.0), 1);
    }

    #[test]
    fn preference_normalises() {
        assert_eq!(preference_from_counts(0, 0), 0.0);
        assert_eq!(preference_from_counts(3, 6), 0.5);
        assert_eq!(preference_from_counts(9, 6), 1.0);
    }

    proptest! {
        #[test]
        fn score_is_always_in_unit_interval(
            cal in 0i32..3000, protein in 0f32..150.0, price in 0i64..200_000,
            dist in 0f32..10_000.0, pref in 0f32..2.0, pen in 0f32..3.0,
            budget in 1i64..500_000,
        ) {
            let c = Candidate { calories: cal, protein_g: protein, price_idr: price, distance_m: dist, preference: pref, penalty: pen };
            let s = score(&c, needs(), budget, &Weights::default());
            prop_assert!((0.0..=1.0).contains(&s.score));
            prop_assert!((0.0..=1.0).contains(&s.nutrition_fit));
            prop_assert!((0.0..=1.0).contains(&s.budget_fit));
        }
    }
}
