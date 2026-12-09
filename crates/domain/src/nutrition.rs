//! Nutrition engine: age, BMR (Mifflin-St Jeor), TDEE and macro targets (plan §5).
//!
//! Everything is computed in `f64`; rounding happens only at the edges (DB / API).

use std::{fmt, str::FromStr};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

pub const MIN_HEIGHT_CM: f64 = 100.0;
pub const MAX_HEIGHT_CM: f64 = 250.0;
pub const MIN_WEIGHT_KG: f64 = 25.0;
pub const MAX_WEIGHT_KG: f64 = 300.0;
pub const MIN_AGE: u8 = 15;
pub const MAX_AGE: u8 = 80;
pub const MIN_DAILY_BUDGET_IDR: i64 = 5_000;
pub const MAX_DAILY_BUDGET_IDR: i64 = 500_000;

/// Calorie adjustment applied for `Goal::Cutting` / `Goal::Bulking`.
const GOAL_KCAL_DELTA: f64 = 300.0;
/// Minors may not cut more than this below TDEE.
const MINOR_MAX_DEFICIT: f64 = 200.0;
/// Safe adult minimum daily calorie intake during cutting (Academy of Nutrition and Dietetics).
const SAFE_MIN_KCAL_FEMALE: f64 = 1200.0;
const SAFE_MIN_KCAL_MALE: f64 = 1500.0;
/// WHO/RDA minimum protein (g/kg) and safe upper bound for active adults (g/kg).
const MIN_PROTEIN_G_PER_KG: f64 = 0.8;
const MAX_PROTEIN_G_PER_KG: f64 = 2.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    pub fn as_str(self) -> &'static str {
        match self {
            Gender::Male => "male",
            Gender::Female => "female",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Gender::Male => "Laki-laki",
            Gender::Female => "Perempuan",
        }
    }
    pub const ALL: [Gender; 2] = [Gender::Male, Gender::Female];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Sedentary,
    Light,
    Moderate,
    Active,
    VeryActive,
}

impl Activity {
    /// Levels offered to the user at registration (`very_active` stays valid but is not listed).
    pub const REGISTER_OPTIONS: [Activity; 4] = [
        Activity::Sedentary,
        Activity::Light,
        Activity::Moderate,
        Activity::Active,
    ];

    pub fn factor(self) -> f64 {
        match self {
            Activity::Sedentary => 1.2,
            Activity::Light => 1.375,
            Activity::Moderate => 1.55,
            Activity::Active => 1.725,
            Activity::VeryActive => 1.9,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Activity::Sedentary => "sedentary",
            Activity::Light => "light",
            Activity::Moderate => "moderate",
            Activity::Active => "active",
            Activity::VeryActive => "very_active",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Activity::Sedentary => {
                "Kebanyakan duduk (kuliah/kerja di depan laptop, jarang olahraga)"
            }
            Activity::Light => "Aktivitas ringan (jalan kaki ke kampus, olahraga 1–3×/minggu)",
            Activity::Moderate => "Cukup aktif (olahraga 3–5×/minggu)",
            Activity::Active => "Sangat aktif (olahraga berat 6–7×/minggu / kerja fisik)",
            Activity::VeryActive => "Atlet / pekerja fisik berat setiap hari",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    Cutting,
    #[default]
    Maintain,
    Bulking,
}

impl Goal {
    pub fn as_str(self) -> &'static str {
        match self {
            Goal::Cutting => "cutting",
            Goal::Maintain => "maintain",
            Goal::Bulking => "bulking",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nilai tidak dikenal: {0}")]
pub struct ParseEnumError(pub String);

macro_rules! impl_from_str {
    ($ty:ty { $($s:literal => $v:expr),+ $(,)? }) => {
        impl FromStr for $ty {
            type Err = ParseEnumError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($s => Ok($v),)+
                    other => Err(ParseEnumError(other.to_string())),
                }
            }
        }
        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

impl_from_str!(Gender { "male" => Gender::Male, "female" => Gender::Female });
impl_from_str!(Activity {
    "sedentary" => Activity::Sedentary,
    "light" => Activity::Light,
    "moderate" => Activity::Moderate,
    "active" => Activity::Active,
    "very_active" => Activity::VeryActive,
});
impl_from_str!(Goal {
    "cutting" => Goal::Cutting,
    "maintain" => Goal::Maintain,
    "bulking" => Goal::Bulking,
});

/// Completed years between `birth_date` and `today`. Returns 0 when `birth_date` is in the future.
pub fn age_on(birth_date: NaiveDate, today: NaiveDate) -> u8 {
    if birth_date > today {
        return 0;
    }
    let mut years = today.year() - birth_date.year();
    if (today.month(), today.day()) < (birth_date.month(), birth_date.day()) {
        years -= 1;
    }
    years.clamp(0, u8::MAX as i32) as u8
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyInput {
    pub height_cm: f64,
    pub weight_kg: f64,
    /// Derive with [`age_on`]; never persisted.
    pub age: u8,
    pub gender: Gender,
    pub activity: Activity,
    pub goal: Goal,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NutritionTargets {
    pub bmr: f64,
    pub tdee: f64,
    pub target_kcal: f64,
    pub protein_g: f64,
    pub fat_g: f64,
    pub carbs_g: f64,
    /// Human-readable remark (Indonesian), e.g. when a cutting goal was softened for a minor.
    pub notice: Option<String>,
}

/// Field-level validation problems; keys are request field names.
pub type FieldErrors = Vec<(&'static str, String)>;

/// Validates raw body measurements. `age` is the computed age in years.
pub fn validate_body(height_cm: f64, weight_kg: f64, age: u8) -> FieldErrors {
    let mut errs = FieldErrors::new();
    if !(MIN_HEIGHT_CM..=MAX_HEIGHT_CM).contains(&height_cm) {
        errs.push((
            "height_cm",
            format!("harus {MIN_HEIGHT_CM:.0}–{MAX_HEIGHT_CM:.0}"),
        ));
    }
    if !(MIN_WEIGHT_KG..=MAX_WEIGHT_KG).contains(&weight_kg) {
        errs.push((
            "weight_kg",
            format!("harus {MIN_WEIGHT_KG:.0}–{MAX_WEIGHT_KG:.0}"),
        ));
    }
    if !(MIN_AGE..=MAX_AGE).contains(&age) {
        errs.push((
            "birth_date",
            format!("usia harus {MIN_AGE}–{MAX_AGE} tahun"),
        ));
    }
    errs
}

/// Mifflin-St Jeor basal metabolic rate (kcal/day).
pub fn bmr(height_cm: f64, weight_kg: f64, age: u8, gender: Gender) -> f64 {
    let base = 10.0 * weight_kg + 6.25 * height_cm - 5.0 * f64::from(age);
    match gender {
        Gender::Male => base + 5.0,
        Gender::Female => base - 161.0,
    }
}

pub fn compute_targets(input: &BodyInput) -> NutritionTargets {
    let bmr = bmr(input.height_cm, input.weight_kg, input.age, input.gender);
    let tdee = bmr * input.activity.factor();

    let mut notice = None;
    let mut target_kcal = match input.goal {
        Goal::Cutting => tdee - GOAL_KCAL_DELTA,
        Goal::Maintain => tdee,
        Goal::Bulking => tdee + GOAL_KCAL_DELTA,
    };
    if input.goal == Goal::Cutting {
        if input.age < 18 {
            let floor = tdee - MINOR_MAX_DEFICIT;
            if target_kcal < floor {
                target_kcal = floor;
                notice = Some(
                    "Usia di bawah 18 tahun: defisit kalori dibatasi agar pertumbuhan tidak terganggu."
                        .to_string(),
                );
            }
        }
        // Never push a cutting target below the safe clinical minimum (unless TDEE itself is lower).
        let safe_floor = match input.gender {
            Gender::Male => SAFE_MIN_KCAL_MALE,
            Gender::Female => SAFE_MIN_KCAL_FEMALE,
        }
        .min(tdee);
        if target_kcal < safe_floor {
            target_kcal = safe_floor;
            if notice.is_none() {
                notice = Some(
                    "Target kalori disesuaikan ke batas minimum aman harian agar kebutuhan gizi tetap terpenuhi."
                        .to_string(),
                );
            }
        }
    }

    let (raw_protein_g, fat_share) = match input.goal {
        Goal::Cutting => ((2.0 * input.weight_kg).min(0.30 * target_kcal / 4.0), 0.25),
        Goal::Maintain => (0.20 * target_kcal / 4.0, 0.30),
        Goal::Bulking => (1.8 * input.weight_kg, 0.25),
    };
    // Enforce WHO RDA floor (0.8 g/kg) and safe adult ceiling (2.2 g/kg), capped at 35% of kcal.
    let protein_g = raw_protein_g
        .max(MIN_PROTEIN_G_PER_KG * input.weight_kg)
        .min(MAX_PROTEIN_G_PER_KG * input.weight_kg)
        .min(0.35 * target_kcal / 4.0);
    let fat_g = fat_share * target_kcal / 9.0;
    let carbs_g = ((target_kcal - protein_g * 4.0 - fat_g * 9.0) / 4.0).max(0.0);

    NutritionTargets {
        bmr,
        tdee,
        target_kcal,
        protein_g,
        fat_g,
        carbs_g,
        notice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn blueprint(goal: Goal) -> BodyInput {
        BodyInput {
            height_cm: 170.0,
            weight_kg: 65.0,
            age: 21,
            gender: Gender::Male,
            activity: Activity::Light,
            goal,
        }
    }

    #[test]
    fn age_counts_completed_years() {
        assert_eq!(age_on(d(2005, 3, 14), d(2026, 3, 13)), 20);
        assert_eq!(age_on(d(2005, 3, 14), d(2026, 3, 14)), 21);
        assert_eq!(age_on(d(2004, 2, 29), d(2025, 2, 28)), 20);
        assert_eq!(age_on(d(2004, 2, 29), d(2025, 3, 1)), 21);
        assert_eq!(age_on(d(2030, 1, 1), d(2026, 1, 1)), 0);
    }

    #[test]
    fn blueprint_example_matches_formula_not_the_blueprint_typo() {
        let t = compute_targets(&blueprint(Goal::Maintain));
        assert_relative_eq!(t.bmr, 1612.5, epsilon = 1e-9);
        assert_relative_eq!(t.tdee, 2217.1875, epsilon = 1e-9);
        assert_relative_eq!(t.target_kcal, 2217.1875, epsilon = 1e-9);
        assert_eq!(t.protein_g.round() as i32, 111);
        assert_eq!(t.fat_g.round() as i32, 74);
        assert_eq!(t.carbs_g.round() as i32, 277);
        assert!(t.notice.is_none());
    }

    #[test]
    fn female_offset() {
        let b = bmr(160.0, 55.0, 25, Gender::Female);
        assert_relative_eq!(b, 550.0 + 1000.0 - 125.0 - 161.0, epsilon = 1e-9);
    }

    #[test]
    fn macros_always_sum_to_target() {
        for goal in [Goal::Cutting, Goal::Maintain, Goal::Bulking] {
            for gender in Gender::ALL {
                let t = compute_targets(&BodyInput {
                    gender,
                    goal,
                    ..blueprint(goal)
                });
                let kcal = t.protein_g * 4.0 + t.carbs_g * 4.0 + t.fat_g * 9.0;
                assert_relative_eq!(kcal, t.target_kcal, epsilon = 1e-6);
            }
        }
    }

    #[test]
    fn goals_shift_calories() {
        let m = compute_targets(&blueprint(Goal::Maintain));
        let c = compute_targets(&blueprint(Goal::Cutting));
        let b = compute_targets(&blueprint(Goal::Bulking));
        assert_relative_eq!(c.target_kcal, m.target_kcal - 300.0, epsilon = 1e-9);
        assert_relative_eq!(b.target_kcal, m.target_kcal + 300.0, epsilon = 1e-9);
        // cutting protein: min(2.0 g/kg, 30 % kcal) = 130 g vs 0.3*1917/4 = 143.8 -> 130
        assert_relative_eq!(c.protein_g, 130.0, epsilon = 1e-9);
        assert_relative_eq!(b.protein_g, 117.0, epsilon = 1e-9);
    }

    #[test]
    fn minors_cannot_cut_aggressively() {
        let t = compute_targets(&BodyInput {
            age: 16,
            ..blueprint(Goal::Cutting)
        });
        assert_relative_eq!(t.target_kcal, t.tdee - 200.0, epsilon = 1e-9);
        assert!(t.notice.is_some());
        let adult = compute_targets(&blueprint(Goal::Cutting));
        assert!(adult.notice.is_none());
    }

    #[test]
    fn cutting_respects_safe_calorie_floor_and_macro_conservation() {
        // Petite sedentary female: TDEE ~1426, TDEE-300 = 1126 -> clamped to 1200 kcal floor.
        let female = compute_targets(&BodyInput {
            height_cm: 152.0,
            weight_kg: 44.0,
            age: 22,
            gender: Gender::Female,
            activity: Activity::Sedentary,
            goal: Goal::Cutting,
        });
        assert_relative_eq!(female.target_kcal, SAFE_MIN_KCAL_FEMALE, epsilon = 1e-6);
        assert!(female.notice.is_some());
        assert!(female.protein_g >= MIN_PROTEIN_G_PER_KG * 44.0);
        let recon = female.protein_g * 4.0 + female.carbs_g * 4.0 + female.fat_g * 9.0;
        assert_relative_eq!(recon, female.target_kcal, epsilon = 1e-6);

        // Lean sedentary male: TDEE ~1668, TDEE-300 = 1368 -> clamped to 1500 kcal floor.
        let male = compute_targets(&BodyInput {
            height_cm: 162.0,
            weight_kg: 50.0,
            age: 25,
            gender: Gender::Male,
            activity: Activity::Sedentary,
            goal: Goal::Cutting,
        });
        assert_relative_eq!(male.target_kcal, SAFE_MIN_KCAL_MALE, epsilon = 1e-6);
        assert!(male.notice.is_some());
    }

    #[test]
    fn validation_reports_each_field() {
        assert!(validate_body(170.0, 65.0, 21).is_empty());
        let errs = validate_body(90.0, 400.0, 10);
        let keys: Vec<_> = errs.iter().map(|(k, _)| *k).collect();
        assert_eq!(keys, ["height_cm", "weight_kg", "birth_date"]);
    }

    #[test]
    fn enums_round_trip_through_strings() {
        for a in [
            Activity::Sedentary,
            Activity::Light,
            Activity::Moderate,
            Activity::Active,
            Activity::VeryActive,
        ] {
            assert_eq!(a.as_str().parse::<Activity>().unwrap(), a);
        }
        assert!("nope".parse::<Goal>().is_err());
    }
}
