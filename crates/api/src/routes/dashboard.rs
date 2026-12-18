//! Dashboard summary (SCR-03).

use axum::extract::{Query, State};
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use super::{
    activity::{build_recommendation_from_totals, ActivityRecommendationDto},
    education::TipDto,
    lokamakan::validate_location,
    recommendations::{run_search, RecItem, SearchParams},
    tracker::TotalsDto,
};
use crate::{
    auth::AuthUser,
    ctx,
    dto::r1,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(summary))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct SummaryQuery {
    /// Optional location; when both are given the top recommendation is included.
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MacroTotals {
    pub calories: i64,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BudgetDto {
    pub daily_budget_idr: i64,
    /// True while the budget is the Rp30.000 default the user never chose.
    pub is_default: bool,
    pub spent_today_idr: i64,
    pub remaining_today_idr: i64,
    pub weekly_budget_idr: i64,
    pub spent_week_idr: i64,
    pub remaining_week_idr: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TodayActivitySummary {
    pub sessions: i64,
    pub calories_burned: i64,
    pub distance_km: f32,
    pub duration_sec: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SummaryData {
    pub date: NaiveDate,
    pub name: Option<String>,
    pub targets: MacroTotals,
    pub consumed: TotalsDto,
    /// Target minus consumed (negative = over target).
    pub remaining: MacroTotals,
    /// Today's recorded exercise activity summary.
    pub activity_today: TodayActivitySummary,
    /// Consumed minus burned today.
    pub net_calories: i64,
    /// Target minus net_calories.
    pub net_remaining_calories: i64,
    /// Nutrition-aware exercise suggestion (especially highlighted on surplus).
    pub exercise_recommendation: Option<ActivityRecommendationDto>,
    pub budget: BudgetDto,
    /// Best pick for the remaining daily budget (needs `lat` & `lng`).
    pub top_recommendation: Option<RecItem>,
    pub tip: Option<TipDto>,
}

/// Today's consumption vs targets, remaining budget, one recommendation and one tip.
#[utoipa::path(
    get, path = "/dashboard/summary", tag = "dashboard", security(("bearer" = [])),
    params(SummaryQuery),
    responses(
        (status = 200, description = "Summary", body = ApiResponse<SummaryData>),
        (status = 409, description = "PROFILE_REQUIRED", body = crate::error::ErrorBody),
    )
)]
async fn summary(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<SummaryQuery>,
) -> ApiResult<SummaryData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let p = &uctx.profile;
    let today = uctx.local_today();
    let week_start =
        today - ChronoDuration::days(i64::from(today.weekday().num_days_from_monday()));
    let (days, tips, user_row, burned) = tokio::try_join!(
        db::tracker::daily_totals(
            &state.db,
            user.id,
            week_start,
            week_start + ChronoDuration::days(6),
        ),
        db::education::list_tips(
            &state.db,
            user.id,
            &uctx.medical.conditions,
            p.goal.as_str(),
            None,
            1,
            0,
        ),
        db::users::find_by_id(&state.db, user.id),
        db::activity::day_burned(&state.db, user.id, today),
    )?;
    let t = days
        .iter()
        .find(|d| d.local_date == Some(today))
        .cloned()
        .unwrap_or_default();
    let spent_week: i64 = days.iter().map(|d| d.spent_idr).sum();
    let weekly_budget = p.daily_budget_idr * 7;
    let remaining_today = p.daily_budget_idr - t.spent_idr;

    let top_recommendation = match (q.lat, q.lng) {
        (Some(lat), Some(lng)) if remaining_today > 0 => {
            validate_location(lat, lng)?;
            run_search(
                &state,
                &uctx,
                &SearchParams {
                    budget_idr: remaining_today,
                    lat,
                    lng,
                    slot: None,
                    radius_m: state.config.nearby_default_radius_m,
                    limit: 1,
                    persist: false,
                    query_terms: Vec::new(),
                    sort: crate::routes::recommendations::SortIntent::Default,
                    max_per_vendor: Some(1),
                    medical_guard: true,
                },
            )
            .await?
            .items
            .into_iter()
            .next()
        }
        _ => None,
    };
    let tip = tips.into_iter().next().map(TipDto::from);
    let net_calories = t.calories - burned.calories_burned;
    let exercise_recommendation = Some(build_recommendation_from_totals(&uctx, today, &t, &burned));

    ok(SummaryData {
        date: today,
        name: user_row.and_then(|u| u.display_name),
        targets: MacroTotals {
            calories: i64::from(p.target_kcal),
            protein_g: p.target_protein_g as f32,
            carbs_g: p.target_carbs_g as f32,
            fat_g: p.target_fat_g as f32,
        },
        consumed: (&t).into(),
        remaining: MacroTotals {
            calories: i64::from(p.target_kcal) - t.calories,
            protein_g: r1(p.target_protein_g as f32 - t.protein_g as f32),
            carbs_g: r1(p.target_carbs_g as f32 - t.carbs_g as f32),
            fat_g: r1(p.target_fat_g as f32 - t.fat_g as f32),
        },
        activity_today: TodayActivitySummary {
            sessions: burned.sessions,
            calories_burned: burned.calories_burned,
            distance_km: r1((burned.distance_m / 1000.0) as f32),
            duration_sec: burned.duration_sec,
        },
        net_calories,
        net_remaining_calories: i64::from(p.target_kcal) - net_calories,
        exercise_recommendation,
        budget: BudgetDto {
            daily_budget_idr: p.daily_budget_idr,
            is_default: !p.daily_budget_set,
            spent_today_idr: t.spent_idr,
            remaining_today_idr: remaining_today,
            weekly_budget_idr: weekly_budget,
            spent_week_idr: spent_week,
            remaining_week_idr: weekly_budget - spent_week,
        },
        top_recommendation,
        tip,
    })
}
