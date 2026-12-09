//! Weekly wellbeing score: one number that blends meal regularity, nutrition, budget and mood,
//! plus rule-based observations that link eating patterns with mood.
//!
//! Pure and deterministic. The observations describe tendencies in the user's own week ("cenderung"),
//! never causes, and never give medical advice.

use chrono::NaiveDate;
use serde::Serialize;

use crate::report::DayStat;

/// Mean mood/stress of one calendar day (from one or more check-ins).
#[derive(Debug, Clone, PartialEq)]
pub struct MoodDay {
    pub date: NaiveDate,
    /// 1.0 (very low) to 5.0 (very good).
    pub mood: f64,
    /// 1.0 (calm) to 5.0 (very stressed), when reported.
    pub stress: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Components {
    /// % of elapsed days with at least two meals logged (skipping meals is what triggers gastritis).
    pub regularity: i32,
    /// How close the average calories and protein are to target (0–100).
    pub nutrition: i32,
    /// 100 while within the weekly budget, falling as spending exceeds it.
    pub budget: i32,
    /// Mean mood mapped to 0–100; `None` without check-ins.
    pub mood: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wellbeing {
    /// 0–100, `None` when nothing was logged or checked in yet this week.
    pub score: Option<i32>,
    /// `seimbang` (≥ 75), `cukup` (50–74) or `perlu_perhatian` (< 50); `None` with the score.
    pub level: Option<&'static str>,
    pub components: Components,
    pub mood_logged_days: u32,
    pub avg_mood: Option<f64>,
    pub avg_stress: Option<f64>,
    pub insights: Vec<String>,
}

const W_REGULARITY: f64 = 35.0;
const W_NUTRITION: f64 = 30.0;
const W_BUDGET: f64 = 15.0;
const W_MOOD: f64 = 20.0;

/// Minimum days on each side before a meal/mood comparison is worth showing.
const MIN_DAYS_PER_SIDE: usize = 2;
/// Mood difference (on the 1–5 scale) that counts as a visible pattern.
const MOOD_GAP: f64 = 0.7;

fn pct(x: f64) -> i32 {
    x.clamp(0.0, 100.0).round() as i32
}

pub fn compute(
    week_start: NaiveDate,
    today: NaiveDate,
    meals: &[DayStat],
    moods: &[MoodDay],
    target_kcal: f64,
    target_protein_g: f64,
    weekly_budget_idr: i64,
) -> Wellbeing {
    let week_end = week_start + chrono::Duration::days(6);
    let elapsed = if today < week_start {
        0.0
    } else {
        ((today.min(week_end) - week_start).num_days() + 1) as f64
    };
    let in_week = |d: NaiveDate| d >= week_start && d <= week_end;
    let logged: Vec<&DayStat> = meals
        .iter()
        .filter(|d| d.entries > 0 && in_week(d.date))
        .collect();
    let moods: Vec<&MoodDay> = moods.iter().filter(|m| in_week(m.date)).collect();

    let regularity = if elapsed == 0.0 {
        0
    } else {
        pct(logged.iter().filter(|d| d.entries >= 2).count() as f64 / elapsed * 100.0)
    };

    let nutrition = if logged.is_empty() {
        0
    } else {
        let n = logged.len() as f64;
        let avg_kcal = logged.iter().map(|d| d.calories).sum::<f64>() / n;
        let avg_protein = logged.iter().map(|d| d.protein_g).sum::<f64>() / n;
        // 100 at target, falling 2 points per % away; protein only penalised when short.
        let kcal = 100.0 - ((avg_kcal / target_kcal.max(1.0)) - 1.0).abs() * 200.0;
        let protein = (avg_protein / target_protein_g.max(1.0) * 100.0).min(100.0);
        pct(kcal * 0.6 + protein * 0.4)
    };

    let spent: i64 = logged.iter().map(|d| d.spent_idr).sum();
    let budget = if weekly_budget_idr <= 0 || spent <= weekly_budget_idr {
        100
    } else {
        pct(100.0 - (spent - weekly_budget_idr) as f64 / weekly_budget_idr as f64 * 200.0)
    };

    let avg_mood =
        (!moods.is_empty()).then(|| moods.iter().map(|m| m.mood).sum::<f64>() / moods.len() as f64);
    let stresses: Vec<f64> = moods.iter().filter_map(|m| m.stress).collect();
    let avg_stress =
        (!stresses.is_empty()).then(|| stresses.iter().sum::<f64>() / stresses.len() as f64);
    let mood_component = avg_mood.map(|m| pct((m - 1.0) / 4.0 * 100.0));

    let has_data = !logged.is_empty() || !moods.is_empty();
    let (score, level) = if has_data {
        let mut total = f64::from(regularity) * W_REGULARITY
            + f64::from(nutrition) * W_NUTRITION
            + f64::from(budget) * W_BUDGET;
        let mut weight = W_REGULARITY + W_NUTRITION + W_BUDGET;
        if let Some(m) = mood_component {
            total += f64::from(m) * W_MOOD;
            weight += W_MOOD;
        }
        let s = (total / weight).round() as i32;
        let level = match s {
            75.. => "seimbang",
            50..=74 => "cukup",
            _ => "perlu_perhatian",
        };
        (Some(s), Some(level))
    } else {
        (None, None)
    };

    Wellbeing {
        score,
        level,
        components: Components {
            regularity,
            nutrition,
            budget,
            mood: mood_component,
        },
        mood_logged_days: moods.len() as u32,
        avg_mood: avg_mood.map(|m| (m * 10.0).round() / 10.0),
        avg_stress: avg_stress.map(|m| (m * 10.0).round() / 10.0),
        insights: insights(&logged, &moods, avg_mood, avg_stress),
    }
}

fn insights(
    logged: &[&DayStat],
    moods: &[&MoodDay],
    avg_mood: Option<f64>,
    avg_stress: Option<f64>,
) -> Vec<String> {
    let mut out = Vec::new();

    // Eating pattern vs mood, on days that have both.
    let entries_on = |d: NaiveDate| logged.iter().find(|l| l.date == d).map_or(0, |l| l.entries);
    let (few, regular): (Vec<f64>, Vec<f64>) =
        moods.iter().fold((vec![], vec![]), |(mut f, mut r), m| {
            if entries_on(m.date) >= 2 {
                r.push(m.mood);
            } else {
                f.push(m.mood);
            }
            (f, r)
        });
    if few.len() >= MIN_DAYS_PER_SIDE && regular.len() >= MIN_DAYS_PER_SIDE {
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let (f, r) = (mean(&few), mean(&regular));
        if r - f >= MOOD_GAP {
            out.push(format!(
                "Di hari kamu makan kurang dari 2 kali, moodmu cenderung lebih rendah ({f:.1} vs {r:.1} di hari makan teratur). Coba jaga jam makan, terutama sarapan."
            ));
        } else if f - r >= MOOD_GAP {
            out.push("Moodmu tidak lebih baik di hari makan teratur minggu ini, jadi mungkin ada hal lain yang memengaruhi. Pola ini baru dari beberapa hari data.".to_string());
        }
    }

    if avg_stress.is_some_and(|s| s >= 4.0) {
        out.push("Tingkat stresmu tinggi minggu ini. Makan teratur dan cukup minum membantu tubuh menghadapinya; sisihkan juga waktu istirahat.".to_string());
    }

    // Three or more low-mood days: a gentle pointer to people, not a diagnosis.
    if moods.iter().filter(|m| m.mood <= 2.0).count() >= 3 {
        out.push("Beberapa hari ini moodmu rendah. Kalau terasa berat, bicaralah dengan orang yang kamu percaya, atau konselor lewat Healing119.id (telepon 119 ekstensi 8).".to_string());
    } else if avg_mood.is_some_and(|m| m >= 4.0) && !logged.is_empty() {
        out.push("Moodmu bagus minggu ini. Pertahankan ritme makanmu.".to_string());
    }

    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }
    fn meal(day: u32, entries: u32, kcal: f64) -> DayStat {
        DayStat {
            date: d(day),
            entries,
            calories: kcal,
            protein_g: 60.0,
            spent_idr: 25_000,
        }
    }
    fn mood(day: u32, m: f64) -> MoodDay {
        MoodDay {
            date: d(day),
            mood: m,
            stress: None,
        }
    }

    #[test]
    fn no_data_means_no_score() {
        let w = compute(d(7), d(9), &[], &[], 2000.0, 60.0, 210_000);
        assert_eq!(w.score, None);
        assert_eq!(w.level, None);
        assert!(w.insights.is_empty());
    }

    #[test]
    fn perfect_week_scores_high_and_mood_is_optional() {
        let meals: Vec<_> = (7..=9).map(|x| meal(x, 3, 2000.0)).collect();
        let w = compute(d(7), d(9), &meals, &[], 2000.0, 60.0, 210_000);
        assert_eq!(w.components.regularity, 100);
        assert_eq!(w.components.mood, None);
        assert_eq!(w.score, Some(100));
        assert_eq!(w.level, Some("seimbang"));
    }

    #[test]
    fn mood_changes_the_blend_and_skipped_meals_lower_regularity() {
        let meals = vec![meal(7, 3, 2000.0), meal(8, 1, 900.0), meal(9, 3, 2000.0)];
        let moods = vec![mood(7, 1.0), mood(8, 1.0), mood(9, 2.0)];
        let with = compute(d(7), d(9), &meals, &moods, 2000.0, 60.0, 210_000);
        let without = compute(d(7), d(9), &meals, &[], 2000.0, 60.0, 210_000);
        assert_eq!(with.components.regularity, 67);
        assert!(
            with.score < without.score,
            "low mood must pull the score down"
        );
        assert!((0..=100).contains(&with.score.unwrap()));
    }

    #[test]
    fn overspending_only_hurts_the_budget_component() {
        let meals: Vec<_> = (7..=9).map(|x| meal(x, 3, 2000.0)).collect();
        let w = compute(d(7), d(9), &meals, &[], 2000.0, 60.0, 50_000); // spent 75k of 50k
        assert_eq!(w.components.budget, 0);
        assert_eq!(w.components.regularity, 100);
    }

    #[test]
    fn links_skipped_meals_with_lower_mood_without_claiming_cause() {
        let meals = vec![
            meal(7, 1, 800.0),
            meal(8, 0, 0.0),
            meal(9, 3, 2000.0),
            meal(10, 3, 2000.0),
        ];
        let moods = vec![mood(7, 2.0), mood(8, 2.0), mood(9, 4.0), mood(10, 5.0)];
        let w = compute(d(7), d(10), &meals, &moods, 2000.0, 60.0, 210_000);
        let first = &w.insights[0];
        assert!(first.contains("cenderung"), "{first}");
        assert!(first.contains("2.0 vs 4.5"), "{first}");
    }

    #[test]
    fn three_low_mood_days_point_to_the_verified_helpline() {
        let moods = vec![mood(7, 1.0), mood(8, 2.0), mood(9, 2.0)];
        let w = compute(d(7), d(9), &[], &moods, 2000.0, 60.0, 210_000);
        assert!(w.insights.iter().any(|i| i.contains("119 ekstensi 8")));
    }

    #[test]
    fn days_outside_the_week_are_ignored() {
        let w = compute(
            d(7),
            d(9),
            &[meal(1, 3, 2000.0)],
            &[mood(1, 5.0)],
            2000.0,
            60.0,
            1,
        );
        assert_eq!(w.score, None);
    }
}
