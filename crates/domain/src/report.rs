//! Weekly report maths: averages, consistency score and rule-based advice (plan §10).

use chrono::NaiveDate;
use serde::Serialize;

/// Totals for one logged day.
#[derive(Debug, Clone, PartialEq)]
pub struct DayStat {
    pub date: NaiveDate,
    pub entries: u32,
    pub calories: f64,
    pub protein_g: f64,
    pub spent_idr: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeeklySummary {
    /// Mean over days that have at least one log.
    pub avg_calories: f64,
    pub avg_protein_g: f64,
    pub total_spent_idr: i64,
    pub logged_days: u32,
    /// Days of the week that have already started (denominator of the consistency score).
    pub elapsed_days: u32,
    /// % of elapsed days with ≥ 2 entries and calories within ±15 % of target (0–100).
    pub consistency_score: f64,
    /// Days (logged) with protein below 80 % of target.
    pub low_protein_days: u32,
}

const CALORIE_TOLERANCE: f64 = 0.15;
const MIN_ENTRIES_FOR_CONSISTENCY: u32 = 2;

pub fn summarize(
    week_start: NaiveDate,
    today: NaiveDate,
    days: &[DayStat],
    target_kcal: f64,
    target_protein_g: f64,
) -> WeeklySummary {
    let week_end = week_start + chrono::Duration::days(6);
    let elapsed_days = if today < week_start {
        0
    } else {
        ((today.min(week_end) - week_start).num_days() + 1) as u32
    };
    let logged: Vec<&DayStat> = days
        .iter()
        .filter(|d| d.entries > 0 && d.date >= week_start && d.date <= week_end)
        .collect();
    let n = logged.len() as f64;
    let avg = |f: fn(&DayStat) -> f64| {
        if n == 0.0 {
            0.0
        } else {
            logged.iter().map(|d| f(d)).sum::<f64>() / n
        }
    };
    let consistent = logged
        .iter()
        .filter(|d| {
            d.entries >= MIN_ENTRIES_FOR_CONSISTENCY
                && (d.calories - target_kcal).abs() <= CALORIE_TOLERANCE * target_kcal
        })
        .count() as f64;
    WeeklySummary {
        avg_calories: avg(|d| d.calories),
        avg_protein_g: avg(|d| d.protein_g),
        total_spent_idr: logged.iter().map(|d| d.spent_idr).sum(),
        logged_days: logged.len() as u32,
        elapsed_days,
        consistency_score: if elapsed_days == 0 {
            0.0
        } else {
            consistent / f64::from(elapsed_days) * 100.0
        },
        low_protein_days: logged
            .iter()
            .filter(|d| d.protein_g < 0.8 * target_protein_g)
            .count() as u32,
    }
}

/// Up to three short Indonesian suggestions from simple rules.
pub fn advice(s: &WeeklySummary, target_kcal: f64, weekly_budget_idr: i64) -> Vec<String> {
    let mut out = Vec::new();
    if s.logged_days == 0 {
        return vec!["Belum ada catatan minggu ini. Catat makananmu agar laporan dan rekomendasi lebih akurat.".into()];
    }
    if s.low_protein_days >= 4 {
        out.push("Protein sering di bawah target. Tambah telur atau tempe di makan siang.".into());
    }
    if s.avg_calories < 0.85 * target_kcal {
        out.push("Kalori rata-rata di bawah target. Tambah porsi nasi atau camilan sehat seperti pisang.".into());
    } else if s.avg_calories > 1.15 * target_kcal {
        out.push("Kalori rata-rata melebihi target. Kurangi gorengan dan minuman manis.".into());
    }
    if weekly_budget_idr > 0 && s.total_spent_idr > weekly_budget_idr {
        out.push("Pengeluaran makan melebihi budget mingguan. Coba masak sendiri atau pakai Mode Tanggal Tua.".into());
    }
    if s.logged_days < 4 {
        out.push("Catat makanan lebih rutin (minimal 4 hari) supaya laporan lebih akurat.".into());
    }
    if out.is_empty() {
        out.push("Pola makanmu minggu ini sudah baik. Pertahankan!".into());
    }
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap() // 2026-03-02 is a Monday
    }

    fn stat(day: u32, entries: u32, kcal: f64, protein: f64, spent: i64) -> DayStat {
        DayStat {
            date: d(day),
            entries,
            calories: kcal,
            protein_g: protein,
            spent_idr: spent,
        }
    }

    #[test]
    fn consistency_counts_days_in_band_over_elapsed_days() {
        let days = [
            stat(2, 3, 2200.0, 110.0, 40_000), // ok
            stat(3, 1, 2200.0, 110.0, 20_000), // too few entries
            stat(4, 3, 1500.0, 60.0, 30_000),  // off target
            stat(5, 2, 2400.0, 100.0, 35_000), // within +15 %
        ];
        let s = summarize(d(2), d(5), &days, 2217.0, 111.0);
        assert_eq!(s.elapsed_days, 4);
        assert_eq!(s.logged_days, 4);
        assert!((s.consistency_score - 50.0).abs() < 1e-9);
        assert_eq!(s.total_spent_idr, 125_000);
        assert_eq!(s.low_protein_days, 1);
    }

    #[test]
    fn empty_week_is_zero_not_nan() {
        let s = summarize(d(2), d(8), &[], 2000.0, 100.0);
        assert_eq!(s.avg_calories, 0.0);
        assert_eq!(s.consistency_score, 0.0);
        assert_eq!(s.elapsed_days, 7);
        assert_eq!(advice(&s, 2000.0, 100_000).len(), 1);
    }

    #[test]
    fn protein_advice_after_four_low_days() {
        let days: Vec<_> = (2..=6).map(|x| stat(x, 3, 2200.0, 60.0, 30_000)).collect();
        let s = summarize(d(2), d(8), &days, 2217.0, 111.0);
        let a = advice(&s, 2217.0, 210_000);
        assert!(a[0].contains("telur atau tempe"));
        assert!(a.len() <= 3);
    }

    #[test]
    fn overspend_and_future_week() {
        let days = [stat(2, 3, 2200.0, 111.0, 300_000)];
        let s = summarize(d(2), d(2), &days, 2217.0, 111.0);
        assert!(advice(&s, 2217.0, 210_000)
            .iter()
            .any(|x| x.contains("budget mingguan")));
        let future = summarize(d(9), d(2), &[], 2217.0, 111.0);
        assert_eq!(future.elapsed_days, 0);
    }
}
