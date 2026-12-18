//! Per-request user context shared by handlers (profile, medical profile, local time).

use std::str::FromStr;

use chrono::{NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use db::profile::{Profile, ProfileWrite};
use domain::{
    medical::UserMedical,
    nutrition::{self, Activity, BodyInput, Gender, Goal},
};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

pub const DEFAULT_TZ: Tz = chrono_tz::Asia::Jakarta;

pub struct UserCtx {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub tz: Tz,
    pub profile: Profile,
    pub medical: UserMedical,
}

impl UserCtx {
    pub fn local_now(&self) -> NaiveDateTime {
        Utc::now().with_timezone(&self.tz).naive_local()
    }
    pub fn local_today(&self) -> NaiveDate {
        self.local_now().date()
    }
}

pub fn parse_tz(name: &str) -> Tz {
    Tz::from_str(name).unwrap_or(DEFAULT_TZ)
}

/// Builds the row to persist for the given body data, computing age (from `birth_date` on
/// `today`) and nutrition targets. Field problems come back as a 422 error.
#[allow(clippy::too_many_arguments)]
pub fn build_profile_write(
    height_cm: f64,
    weight_kg: f64,
    birth_date: NaiveDate,
    gender: Gender,
    activity: Activity,
    goal: Goal,
    daily_budget_idr: i64,
    other_conditions_note: Option<String>,
    today: NaiveDate,
) -> Result<(ProfileWrite, Option<String>), AppError> {
    let mut errs: Vec<(String, String)> = Vec::new();
    if birth_date > today {
        errs.push(("birth_date".into(), "tidak boleh di masa depan".into()));
    }
    let age = nutrition::age_on(birth_date, today);
    if birth_date <= today {
        errs.extend(
            nutrition::validate_body(height_cm, weight_kg, age)
                .into_iter()
                .map(|(k, v)| (k.to_string(), v)),
        );
    } else {
        errs.extend(
            nutrition::validate_body(height_cm, weight_kg, nutrition::MIN_AGE)
                .into_iter()
                .map(|(k, v)| (k.to_string(), v)),
        );
    }
    if !(nutrition::MIN_DAILY_BUDGET_IDR..=nutrition::MAX_DAILY_BUDGET_IDR)
        .contains(&daily_budget_idr)
    {
        errs.push((
            "daily_budget_idr".into(),
            format!(
                "harus {}–{}",
                nutrition::MIN_DAILY_BUDGET_IDR,
                nutrition::MAX_DAILY_BUDGET_IDR
            ),
        ));
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    let targets = nutrition::compute_targets(&BodyInput {
        height_cm,
        weight_kg,
        age,
        gender,
        activity,
        goal,
    });
    let notice = targets.notice.clone();
    Ok((
        ProfileWrite {
            height_cm,
            weight_kg,
            birth_date,
            gender,
            activity,
            goal,
            daily_budget_idr,
            budget_set: false,
            other_conditions_note,
            age,
            targets,
        },
        notice,
    ))
}

/// Loads the caller's context. Fails with `PROFILE_REQUIRED` when no profile exists. Targets are
/// recomputed transparently when the user's age changed since they were stored (birthday).
pub async fn load_user_ctx(state: &AppState, user_id: Uuid) -> Result<UserCtx, AppError> {
    let user = db::users::find_by_id(&state.db, user_id)
        .await?
        .ok_or(AppError::Unauthorized)?;
    let tz = parse_tz(&user.timezone);
    let mut profile = db::profile::get_profile(&state.db, user_id)
        .await?
        .ok_or(AppError::ProfileRequired)?;
    let medical = db::profile::get_medical(&state.db, user_id).await?;

    let today = Utc::now().with_timezone(&tz).date_naive();
    let age = nutrition::age_on(profile.birth_date, today);
    if i16::from(age) != profile.computed_age {
        if let Ok((write, _)) = build_profile_write(
            f64::from(profile.height_cm),
            f64::from(profile.weight_kg),
            profile.birth_date,
            profile.gender,
            profile.activity,
            profile.goal,
            profile.daily_budget_idr,
            profile.other_conditions_note.clone(),
            today,
        ) {
            db::profile::upsert_profile(&state.db, user_id, &write).await?;
            if let Some(p) = db::profile::get_profile(&state.db, user_id).await? {
                profile = p;
            }
        }
    }
    Ok(UserCtx {
        user_id,
        display_name: user.display_name,
        tz,
        profile,
        medical,
    })
}
