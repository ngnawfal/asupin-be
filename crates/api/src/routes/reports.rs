//! Weekly report (SCR-09).

use axum::extract::{Query, State};
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate};
use domain::{
    report::{advice, summarize, DayStat},
    wellbeing::{self, MoodDay},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::AuthUser,
    ctx,
    dto::r1,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(weekly))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct WeeklyQuery {
    /// First day of the 7-day window (`YYYY-MM-DD`); defaults to this week's Monday.
    pub week_start: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DayPoint {
    pub date: NaiveDate,
    pub entries: i64,
    pub calories: i64,
    pub protein_g: f32,
    pub spent_idr: i64,
    pub burned_calories: i64,
    pub distance_km: f32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WeeklyReport {
    pub week_start: NaiveDate,
    pub week_end: NaiveDate,
    pub days: Vec<DayPoint>,
    pub target_kcal: i32,
    pub target_protein_g: i32,
    pub avg_calories: i32,
    pub avg_protein_g: f32,
    /// Average calories as % of target.
    pub avg_calories_pct_of_target: i32,
    pub total_spent_idr: i64,
    pub weekly_budget_idr: i64,
    /// True while the budget is the Rp30.000 default the user never chose.
    pub budget_is_default: bool,
    pub total_burned_calories: i64,
    pub total_distance_km: f32,
    pub total_activity_sessions: i64,
    /// % of days with ≥ 2 entries and calories within ±15 % of target.
    pub consistency_score: i32,
    pub logged_days: u32,
    pub advice: Vec<String>,
    /// Wellbeing score blending meal regularity, nutrition, budget and mood.
    pub wellbeing: WellbeingDto,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WellbeingComponents {
    /// % of finished days (since your first activity this week) with at least two meals;
    /// `null` until a day has finished or today already has two meals.
    pub regularity: Option<i32>,
    /// `null` until a day has finished.
    pub nutrition: Option<i32>,
    pub budget: i32,
    /// `null` without mood check-ins this week.
    pub mood: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WellbeingDto {
    /// 0–100; `null` until there is enough data (a finished day, or two meals today).
    pub score: Option<i32>,
    /// `seimbang` (≥ 75) | `cukup` (50–74) | `perlu_perhatian` (< 50).
    pub level: Option<&'static str>,
    pub components: WellbeingComponents,
    /// Days with at least one mood check-in.
    pub mood_logged_days: u32,
    pub avg_mood: Option<f64>,
    pub avg_stress: Option<f64>,
    /// Up to 3 observations, worded as tendencies, never as causes.
    pub insights: Vec<String>,
}

impl From<wellbeing::Wellbeing> for WellbeingDto {
    fn from(w: wellbeing::Wellbeing) -> Self {
        Self {
            score: w.score,
            level: w.level,
            components: WellbeingComponents {
                regularity: w.components.regularity,
                nutrition: w.components.nutrition,
                budget: w.components.budget,
                mood: w.components.mood,
            },
            mood_logged_days: w.mood_logged_days,
            avg_mood: w.avg_mood,
            avg_stress: w.avg_stress,
            insights: w.insights,
        }
    }
}

/// Weekly report: averages vs target, spending, consistency score and advice.
#[utoipa::path(
    get, path = "/reports/weekly", tag = "reports", security(("bearer" = [])),
    params(WeeklyQuery),
    responses((status = 200, description = "Report", body = ApiResponse<WeeklyReport>))
)]
async fn weekly(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<WeeklyQuery>,
) -> ApiResult<WeeklyReport> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let p = &uctx.profile;
    let today = uctx.local_today();
    let week_start = q.week_start.unwrap_or_else(|| {
        today - ChronoDuration::days(i64::from(today.weekday().num_days_from_monday()))
    });
    let week_end = week_start + ChronoDuration::days(6);
    let rows = db::tracker::daily_totals(&state.db, user.id, week_start, week_end).await?;
    let burned_rows = db::activity::daily_burned(&state.db, user.id, week_start, week_end).await?;
    let total_burned_calories: i64 = burned_rows.iter().map(|b| b.calories_burned).sum();
    let total_distance_m: f64 = burned_rows.iter().map(|b| b.distance_m).sum();
    let total_activity_sessions: i64 = burned_rows.iter().map(|b| b.sessions).sum();
    let stats: Vec<DayStat> = rows
        .iter()
        .filter_map(|r| {
            Some(DayStat {
                date: r.local_date?,
                entries: r.entries as u32,
                calories: r.calories as f64,
                protein_g: r.protein_g,
                spent_idr: r.spent_idr,
            })
        })
        .collect();
    let s = summarize(
        week_start,
        today,
        &stats,
        f64::from(p.target_kcal),
        f64::from(p.target_protein_g),
    );
    let weekly_budget = p.daily_budget_idr * 7;
    let moods: Vec<MoodDay> = db::mood::daily_means(&state.db, user.id, week_start, week_end)
        .await?
        .into_iter()
        .map(|m| MoodDay {
            date: m.local_date,
            mood: m.mood,
            stress: m.stress,
        })
        .collect();
    let well = wellbeing::compute(
        week_start,
        today,
        &stats,
        &moods,
        f64::from(p.target_kcal),
        f64::from(p.target_protein_g),
        weekly_budget,
    );
    // Union food-log dates and activity-only dates so exercise-only days are never dropped.
    let mut all_dates: std::collections::BTreeSet<NaiveDate> = std::collections::BTreeSet::new();
    for r in &rows {
        if let Some(d) = r.local_date {
            all_dates.insert(d);
        }
    }
    for b in &burned_rows {
        if let Some(d) = b.local_date {
            all_dates.insert(d);
        }
    }
    let days: Vec<DayPoint> = all_dates
        .into_iter()
        .map(|d| {
            let r = rows.iter().find(|x| x.local_date == Some(d));
            let b = burned_rows.iter().find(|x| x.local_date == Some(d));
            DayPoint {
                date: d,
                entries: r.map_or(0, |x| x.entries),
                calories: r.map_or(0, |x| x.calories),
                protein_g: r.map_or(0.0, |x| r1(x.protein_g as f32)),
                spent_idr: r.map_or(0, |x| x.spent_idr),
                burned_calories: b.map_or(0, |x| x.calories_burned),
                distance_km: r1((b.map_or(0.0, |x| x.distance_m) / 1000.0) as f32),
            }
        })
        .collect();

    ok(WeeklyReport {
        week_start,
        week_end,
        days,
        target_kcal: p.target_kcal,
        target_protein_g: p.target_protein_g,
        avg_calories: s.avg_calories.round() as i32,
        avg_protein_g: r1(s.avg_protein_g as f32),
        avg_calories_pct_of_target: (s.avg_calories / f64::from(p.target_kcal.max(1)) * 100.0)
            .round() as i32,
        total_spent_idr: s.total_spent_idr,
        weekly_budget_idr: weekly_budget,
        budget_is_default: !p.daily_budget_set,
        total_burned_calories,
        total_distance_km: r1((total_distance_m / 1000.0) as f32),
        total_activity_sessions,
        consistency_score: s.consistency_score.round() as i32,
        logged_days: s.logged_days,
        advice: advice(&s, f64::from(p.target_kcal), weekly_budget),
        wellbeing: well.into(),
    })
}
