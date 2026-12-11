//! Pure scan post-processing: detections → portions → nutrition → Medical Guard (plan §7.1 steps 6–9).

use std::collections::{HashMap, HashSet};

use db::scans::FoodItemRow;
use domain::medical::{apply_avoid_foods, assess_menu, food_haystack, RuleSet, UserMedical};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;
use vision::{portion, Portion, RawDetection};

use crate::dto::{r1, NutritionDto, WarningDto, DISCLAIMER};

/// Dataset class used for plate detection (optional).
pub const PLATE_LABEL: &str = "plate";
/// Below this confidence an item is flagged `low_confidence`.
pub const LOW_CONFIDENCE: f32 = 0.5;

/// A food the user can pick instead of (or search for next to) a detection: nutrition per 100 g,
/// a typical portion and the Medical Guard verdict for this user.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FoodChoice {
    pub item_id: Uuid,
    pub name: String,
    /// Model confidence for scan alternatives; absent for search results.
    pub confidence: Option<f32>,
    pub default_portion_g: f32,
    pub per_100g: NutritionDto,
    /// `null` = unverified.
    pub medical_safe: Option<bool>,
    pub medical_warnings: Vec<WarningDto>,
}

/// Medical Guard verdict for one food table entry.
fn assess_food(
    rules: &RuleSet,
    user: &UserMedical,
    food: &FoodItemRow,
) -> domain::medical::MenuAssessment {
    let tags: HashSet<String> = food.tags.iter().cloned().collect();
    let mut a = assess_menu(rules, user, Some(&tags));
    if !user.avoid_foods.is_empty() {
        a = apply_avoid_foods(a, user, &food_haystack([food.name.as_str()]));
    }
    a
}

pub fn food_choice(
    rules: &RuleSet,
    user: &UserMedical,
    food: &FoodItemRow,
    confidence: Option<f32>,
) -> FoodChoice {
    let a = assess_food(rules, user, food);
    FoodChoice {
        item_id: food.id,
        name: food.name.clone(),
        confidence,
        default_portion_g: food.default_portion_g,
        per_100g: nutrition_for(food, 100.0),
        medical_safe: a.medical_safe,
        medical_warnings: crate::dto::warnings(&a),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScanItem {
    pub item_id: Uuid,
    pub name: String,
    pub label: String,
    pub confidence: f32,
    pub low_confidence: bool,
    /// `[x1, y1, x2, y2]` in original image pixels.
    pub bbox: [f32; 4],
    /// `kecil` | `sedang` | `besar`
    #[schema(value_type = String, example = "sedang")]
    pub portion: Portion,
    pub estimated_grams: f32,
    pub nutrition: NutritionDto,
    /// `null` = unverified.
    pub medical_safe: Option<bool>,
    pub medical_warnings: Vec<WarningDto>,
    /// Up to 4 other foods the model considered, best first ("Bukan ini?").
    #[serde(default)]
    pub alternatives: Vec<FoodChoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScanMedical {
    /// `false` when any detected item breaks an `exclude` rule (e.g. an allergy).
    pub safe: bool,
    pub warnings: Vec<WarningDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScanResult {
    pub scan_id: Uuid,
    pub model_version: String,
    pub plate_detected: bool,
    pub items: Vec<ScanItem>,
    /// Detected labels that have no nutrition mapping yet.
    pub unrecognized_labels: Vec<String>,
    pub total_nutrition: NutritionDto,
    pub medical: ScanMedical,
    /// Always `true`: portions are estimates from a 2D photo; the user must confirm.
    pub needs_confirmation: bool,
    pub limitations: String,
    pub disclaimer: String,
}

pub const LIMITATIONS: &str = "Porsi diperkirakan dari foto 2D dan bisa meleset (tinggi nasi atau kuah tidak terukur). Cek dan koreksi sebelum disimpan.";

/// Scales per-100 g nutrition to `grams`.
pub fn nutrition_for(food: &FoodItemRow, grams: f32) -> NutritionDto {
    let k = grams / 100.0;
    NutritionDto::new(
        (food.kcal_per_100g * k).round() as i32,
        food.protein_per_100g * k,
        food.carbs_per_100g * k,
        food.fat_per_100g * k,
    )
}

pub struct Built {
    pub plate_detected: bool,
    pub items: Vec<ScanItem>,
    pub unrecognized: Vec<String>,
}

/// Converts detections into portioned, nutrition-mapped, guarded items.
pub fn build_items(
    dets: &[RawDetection],
    img_w: u32,
    img_h: u32,
    foods: &HashMap<String, FoodItemRow>,
    rules: &RuleSet,
    user: &UserMedical,
    conf_threshold: f32,
) -> Built {
    let kept: Vec<&RawDetection> = dets
        .iter()
        .filter(|d| d.confidence >= conf_threshold)
        .collect();
    // Largest detected plate, if any.
    let plate = kept
        .iter()
        .filter(|d| d.label == PLATE_LABEL)
        .max_by(|a, b| area(&a.bbox).total_cmp(&area(&b.bbox)))
        .map(|d| d.bbox);
    let food_dets: Vec<&&RawDetection> = kept.iter().filter(|d| d.label != PLATE_LABEL).collect();
    let boxes: Vec<[f32; 4]> = food_dets.iter().map(|d| d.bbox).collect();
    let plate_bbox = plate.unwrap_or_else(|| portion::plate_bbox_fallback(&boxes, img_w, img_h));

    let mut items = Vec::new();
    let mut unrecognized: Vec<String> = Vec::new();
    for d in food_dets {
        let Some(food) = foods.get(&d.label) else {
            if !unrecognized.contains(&d.label) {
                unrecognized.push(d.label.clone());
            }
            continue;
        };
        let (_, p) = portion::estimate(&d.bbox, &plate_bbox);
        let grams = portion::estimated_grams(food.default_portion_g, p);
        let a = assess_food(rules, user, food);
        let alternatives = d
            .alternatives
            .iter()
            .filter(|alt| alt.label != d.label)
            .filter_map(|alt| {
                foods.get(&alt.label).map(|f| {
                    food_choice(
                        rules,
                        user,
                        f,
                        Some((alt.confidence * 100.0).round() / 100.0),
                    )
                })
            })
            .take(4)
            .collect();
        items.push(ScanItem {
            item_id: food.id,
            name: food.name.clone(),
            label: d.label.clone(),
            confidence: (d.confidence * 100.0).round() / 100.0,
            low_confidence: d.confidence < LOW_CONFIDENCE,
            bbox: d.bbox,
            portion: p,
            estimated_grams: r1(grams),
            nutrition: nutrition_for(food, grams),
            medical_safe: a.medical_safe,
            medical_warnings: crate::dto::warnings(&a),
            alternatives,
        });
    }
    Built {
        plate_detected: plate.is_some(),
        items,
        unrecognized,
    }
}

fn area(b: &[f32; 4]) -> f32 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

pub fn total_nutrition(items: &[ScanItem]) -> NutritionDto {
    NutritionDto::new(
        items.iter().map(|i| i.nutrition.calories).sum(),
        items.iter().map(|i| i.nutrition.protein_g).sum(),
        items.iter().map(|i| i.nutrition.carbs_g).sum(),
        items.iter().map(|i| i.nutrition.fat_g).sum(),
    )
}

pub fn medical_summary(items: &[ScanItem]) -> ScanMedical {
    let mut seen = HashSet::new();
    let warnings: Vec<WarningDto> = items
        .iter()
        .flat_map(|i| i.medical_warnings.iter())
        .filter(|w| seen.insert(w.rule_key.clone()))
        .cloned()
        .collect();
    ScanMedical {
        safe: items.iter().all(|i| i.medical_safe != Some(false)),
        warnings,
    }
}

pub fn assemble(scan_id: Uuid, model_version: String, built: Built) -> ScanResult {
    ScanResult {
        scan_id,
        model_version,
        plate_detected: built.plate_detected,
        total_nutrition: total_nutrition(&built.items),
        medical: medical_summary(&built.items),
        items: built.items,
        unrecognized_labels: built.unrecognized,
        needs_confirmation: true,
        limitations: LIMITATIONS.to_string(),
        disclaimer: DISCLAIMER.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::medical::{GuardAction, GuardRule};

    fn food(label: &str, tags: &[&str], portion_g: f32) -> FoodItemRow {
        FoodItemRow {
            id: Uuid::now_v7(),
            name: label.to_string(),
            yolo_label: Some(label.to_string()),
            default_portion_g: portion_g,
            kcal_per_100g: 200.0,
            protein_per_100g: 10.0,
            carbs_per_100g: 20.0,
            fat_per_100g: 5.0,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn det(label: &str, conf: f32, bbox: [f32; 4]) -> RawDetection {
        RawDetection {
            class_id: 0,
            label: label.into(),
            confidence: conf,
            bbox,
            alternatives: Vec::new(),
        }
    }

    fn rules() -> RuleSet {
        RuleSet::new(vec![GuardRule {
            condition: Some("gerd".into()),
            allergen: None,
            tag: "spicy".into(),
            action: GuardAction::Penalize,
            penalty: 0.6,
            rule_key: "avoid_spicy".into(),
            message: "Pedas".into(),
        }])
    }

    fn foods() -> HashMap<String, FoodItemRow> {
        ["nasi_putih", "telur_dadar", "sambal"]
            .iter()
            .map(|l| {
                let tags: &[&str] = if *l == "sambal" { &["spicy"] } else { &[] };
                (l.to_string(), food(l, tags, 100.0))
            })
            .collect()
    }

    #[test]
    fn rice_egg_sambal_for_gerd_warns_and_sizes_portions() {
        let user = UserMedical {
            conditions: vec!["gerd".into()],
            ..Default::default()
        };
        let dets = [
            det("plate", 0.9, [0.0, 0.0, 400.0, 400.0]),
            det("nasi_putih", 0.9, [10.0, 10.0, 210.0, 210.0]), // 40000/160000 = .25 -> besar
            det("telur_dadar", 0.8, [220.0, 10.0, 300.0, 100.0]), // 7200/160000 = .045 -> kecil
            det("sambal", 0.4, [300.0, 300.0, 330.0, 330.0]),   // below threshold
            det("kerupuk_aneh", 0.9, [1.0, 1.0, 20.0, 20.0]),
        ];
        let b = build_items(&dets, 400, 400, &foods(), &rules(), &user, 0.5);
        assert!(b.plate_detected);
        assert_eq!(b.items.len(), 2);
        assert_eq!(b.unrecognized, ["kerupuk_aneh"]);
        assert_eq!(b.items[0].portion, Portion::Besar);
        assert_eq!(b.items[1].portion, Portion::Kecil);
        assert_eq!(b.items[0].estimated_grams, 140.0);
        assert_eq!(b.items[1].estimated_grams, 70.0);
        assert_eq!(b.items[0].nutrition.calories, 280);

        // now with a confident sambal: GERD warning appears but stays "safe"
        let dets2 = [
            det("nasi_putih", 0.9, [0.0, 0.0, 100.0, 100.0]),
            det("sambal", 0.9, [100.0, 0.0, 130.0, 30.0]),
        ];
        let r = assemble(
            Uuid::now_v7(),
            "t".into(),
            build_items(&dets2, 400, 400, &foods(), &rules(), &user, 0.35),
        );
        assert!(!r.plate_detected);
        assert!(r.medical.safe);
        assert_eq!(r.medical.warnings.len(), 1);
        assert_eq!(r.medical.warnings[0].rule_key, "avoid_spicy");
        assert!(r.needs_confirmation);
    }

    #[test]
    fn low_confidence_flag_and_empty_scan() {
        let user = UserMedical::default();
        let dets = [det("nasi_putih", 0.45, [0.0, 0.0, 100.0, 100.0])];
        let b = build_items(&dets, 200, 200, &foods(), &rules(), &user, 0.35);
        assert!(b.items[0].low_confidence);
        let empty = assemble(
            Uuid::now_v7(),
            "t".into(),
            build_items(&[], 200, 200, &foods(), &rules(), &user, 0.35),
        );
        assert!(empty.items.is_empty());
        assert_eq!(empty.total_nutrition.calories, 0);
    }
}
