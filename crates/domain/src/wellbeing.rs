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
    /// % of days since the first activity this week with at least two meals logged (skipping
    /// meals is what triggers gastritis).
    /// `None` until a day has finished (or today already has two meals).
    pub regularity: Option<i32>,
    /// How close the average calories and protein are to target (0–100).
    /// `None` until a day has finished.
    pub nutrition: Option<i32>,
    /// 100 while within the weekly budget, falling as spending exceeds it.
    pub budget: i32,
    /// Mean mood as a share of the 1–5 scale (1 → 20, 3 → 60, 5 → 100), so even the lowest
    /// check-in counts as data instead of reading as 0; `None` without check-ins.
    pub mood: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wellbeing {
    /// 0–100, `None` until there is enough data (a finished day, or two meals today).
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
/// A day counts as regular with at least this many logged meals.
const MIN_MEALS_PER_DAY: u32 = 2;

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
    let in_week = |d: NaiveDate| d >= week_start && d <= week_end;
    let logged: Vec<&DayStat> = meals
        .iter()
        .filter(|d| d.entries > 0 && in_week(d.date))
        .collect();
    let moods: Vec<&MoodDay> = moods.iter().filter(|m| in_week(m.date)).collect();

    // Count days from the user's first activity this week, not from Monday: someone who starts
    // tracking on Wednesday must not be marked down for Monday and Tuesday.
    let first_active = logged
        .iter()
        .map(|d| d.date)
        .chain(moods.iter().map(|m| m.date))
        .min();
    // Days that are over. Today is still in progress: it counts only once it already qualifies,
    // so a lunch-time snapshot ("1 meal, 27 % of the calories") is never scored as a failure.
    let finished_end = if today > week_end {
        week_end + chrono::Duration::days(1)
    } else {
        today
    };
    let entries_on = |d: NaiveDate| logged.iter().find(|l| l.date == d).map_or(0, |l| l.entries);
    let today_in_week = in_week(today);
    let today_qualifies = today_in_week && entries_on(today) >= MIN_MEALS_PER_DAY;

    let regularity = first_active.and_then(|start| {
        let finished = (finished_end - start).num_days().max(0);
        let denom = finished + i64::from(today_qualifies);
        if denom == 0 {
            return None;
        }
        let ok = logged
            .iter()
            .filter(|d| d.date >= start && d.date < finished_end && d.entries >= MIN_MEALS_PER_DAY)
            .count() as i64
            + i64::from(today_qualifies);
        Some(pct(ok as f64 / denom as f64 * 100.0))
    });

    // Nutrition is judged on finished days only (a day's total means little before it ends).
    let finished_logged: Vec<&&DayStat> = logged.iter().filter(|d| d.date < finished_end).collect();
    let nutrition = (!finished_logged.is_empty()).then(|| {
        let n = finished_logged.len() as f64;
        let avg_kcal = finished_logged.iter().map(|d| d.calories).sum::<f64>() / n;
        let avg_protein = finished_logged.iter().map(|d| d.protein_g).sum::<f64>() / n;
        // 100 at target, falling 2 points per % away; protein only penalised when short.
        let kcal = 100.0 - ((avg_kcal / target_kcal.max(1.0)) - 1.0).abs() * 200.0;
        let protein = (avg_protein / target_protein_g.max(1.0) * 100.0).min(100.0);
        pct(kcal * 0.6 + protein * 0.4)
    });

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
    let mood_component = avg_mood.map(|m| pct(m / 5.0 * 100.0));

    // A score needs at least one behavioural component (regularity or nutrition). Components
    // without data are left out and the remaining weights are renormalised, so a new user is
    // never scored on things that have not happened yet.
    let parts = [
        (regularity, W_REGULARITY),
        (nutrition, W_NUTRITION),
        (Some(budget), W_BUDGET),
        (mood_component, W_MOOD),
    ];
    let behavioural = regularity.is_some() || nutrition.is_some();
    let (score, level) = if behavioural && !logged.is_empty() {
        let (total, weight) = parts
            .iter()
            .filter_map(|(v, w)| v.map(|v| (f64::from(v) * w, *w)))
            .fold((0.0, 0.0), |(t, w), (vt, vw)| (t + vt, w + vw));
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
        assert_eq!(w.components.regularity, Some(100));
        assert_eq!(w.components.mood, None);
        assert_eq!(w.score, Some(100));
        assert_eq!(w.level, Some("seimbang"));
    }

    #[test]
    fn the_lowest_mood_still_registers_and_moves_the_score() {
        // Two finished days with a single meal each: low regularity and nutrition, full budget.
        let meals = vec![meal(7, 1, 800.0), meal(8, 1, 800.0)];
        let before = compute(d(7), d(9), &meals, &[], 2000.0, 60.0, 210_000);
        let after = compute(d(7), d(9), &meals, &[mood(8, 1.0)], 2000.0, 60.0, 210_000);
        assert!(before.score.is_some() && after.score.is_some());
        assert_eq!(after.components.mood, Some(20));
        assert_ne!(
            before.score, after.score,
            "a mood 1 check-in must change the score"
        );
        assert_eq!(
            compute(d(7), d(9), &meals, &[mood(8, 5.0)], 2000.0, 60.0, 210_000)
                .components
                .mood,
            Some(100)
        );
    }

    #[test]
    fn mood_changes_the_blend_and_skipped_meals_lower_regularity() {
        let meals = vec![meal(7, 3, 2000.0), meal(8, 1, 900.0), meal(9, 3, 2000.0)];
        let moods = vec![mood(7, 1.0), mood(8, 1.0), mood(9, 2.0)];
        let with = compute(d(7), d(9), &meals, &moods, 2000.0, 60.0, 210_000);
        let without = compute(d(7), d(9), &meals, &[], 2000.0, 60.0, 210_000);
        assert_eq!(with.components.regularity, Some(67));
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
        assert_eq!(w.components.regularity, Some(100));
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
    fn mood_alone_gives_no_score_but_keeps_the_mood_component() {
        let w = compute(d(7), d(9), &[], &[mood(9, 2.0)], 2000.0, 60.0, 210_000);
        assert_eq!(w.score, None);
        assert_eq!(w.components.mood, Some(40));
    }

    #[test]
    fn a_midweek_start_is_not_penalised_for_earlier_days() {
        // first meals logged on Wednesday the 9th, today is Wednesday
        let w = compute(
            d(7),
            d(9),
            &[meal(9, 3, 2000.0)],
            &[],
            2000.0,
            60.0,
            210_000,
        );
        assert_eq!(w.components.regularity, Some(100));
        assert_eq!(w.components.nutrition, None, "today is not finished yet");
        assert_eq!(w.score, Some(100));
    }

    #[test]
    fn a_lunchtime_snapshot_is_not_scored_as_a_failure() {
        // one small meal so far today, nothing before: no judgement yet
        let w = compute(d(7), d(9), &[meal(9, 1, 650.0)], &[], 2400.0, 60.0, 210_000);
        assert_eq!(w.components.regularity, None);
        assert_eq!(w.components.nutrition, None);
        assert_eq!(w.score, None);
        // yesterday finished badly and today is still open: only yesterday is judged
        let w = compute(
            d(7),
            d(9),
            &[meal(8, 1, 500.0), meal(9, 1, 650.0)],
            &[],
            2400.0,
            60.0,
            210_000,
        );
        assert_eq!(w.components.regularity, Some(0));
        assert!(w.score.is_some());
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
