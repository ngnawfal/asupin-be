//! Nutrition profile, medical profile, weight history and meal reminders.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use domain::{
    medical::UserMedical,
    nutrition::{Activity, Gender, Goal, NutritionTargets},
};
use sqlx::{FromRow, PgConnection, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Profile {
    pub user_id: Uuid,
    pub height_cm: f32,
    pub weight_kg: f32,
    pub birth_date: NaiveDate,
    pub gender: Gender,
    pub activity: Activity,
    pub goal: Goal,
    pub daily_budget_idr: i64,
    /// False while the budget is still the Rp30.000 default the user never chose.
    pub daily_budget_set: bool,
    pub other_conditions_note: Option<String>,
    pub computed_age: i16,
    pub bmr_kcal: i32,
    pub tdee_kcal: i32,
    pub target_kcal: i32,
    pub target_carbs_g: i32,
    pub target_protein_g: i32,
    pub target_fat_g: i32,
    pub updated_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct ProfileRow {
    user_id: Uuid,
    height_cm: f32,
    weight_kg: f32,
    birth_date: NaiveDate,
    gender: String,
    activity_level: String,
    goal: String,
    daily_budget_idr: i64,
    daily_budget_set: bool,
    other_conditions_note: Option<String>,
    computed_age: i16,
    bmr_kcal: i32,
    tdee_kcal: i32,
    target_kcal: i32,
    target_carbs_g: i32,
    target_protein_g: i32,
    target_fat_g: i32,
    updated_at: DateTime<Utc>,
}

impl TryFrom<ProfileRow> for Profile {
    type Error = sqlx::Error;
    fn try_from(r: ProfileRow) -> Result<Self, Self::Error> {
        let dec = |e: domain::nutrition::ParseEnumError| sqlx::Error::Decode(Box::new(e));
        Ok(Profile {
            user_id: r.user_id,
            height_cm: r.height_cm,
            weight_kg: r.weight_kg,
            birth_date: r.birth_date,
            gender: r.gender.parse().map_err(dec)?,
            activity: r.activity_level.parse().map_err(dec)?,
            goal: r.goal.parse().map_err(dec)?,
            daily_budget_idr: r.daily_budget_idr,
            daily_budget_set: r.daily_budget_set,
            other_conditions_note: r.other_conditions_note,
            computed_age: r.computed_age,
            bmr_kcal: r.bmr_kcal,
            tdee_kcal: r.tdee_kcal,
            target_kcal: r.target_kcal,
            target_carbs_g: r.target_carbs_g,
            target_protein_g: r.target_protein_g,
            target_fat_g: r.target_fat_g,
            updated_at: r.updated_at,
        })
    }
}

const PROFILE_COLS: &str = "user_id, height_cm, weight_kg, birth_date, gender::text AS gender,
    activity_level::text AS activity_level, goal::text AS goal, daily_budget_idr, daily_budget_set,
    other_conditions_note, computed_age, bmr_kcal, tdee_kcal, target_kcal, target_carbs_g,
    target_protein_g, target_fat_g, updated_at";

pub async fn get_profile<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<Profile>, sqlx::Error> {
    let row: Option<ProfileRow> = sqlx::query_as(&format!(
        "SELECT {PROFILE_COLS} FROM nutri_profiles WHERE user_id = $1"
    ))
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    row.map(Profile::try_from).transpose()
}

/// Everything needed to (re)write a profile row; targets come from `domain::nutrition`.
#[derive(Debug, Clone)]
pub struct ProfileWrite {
    pub height_cm: f64,
    pub weight_kg: f64,
    pub birth_date: NaiveDate,
    pub gender: Gender,
    pub activity: Activity,
    pub goal: Goal,
    pub daily_budget_idr: i64,
    /// True when the user chose the budget; never flips back to false on an update.
    pub budget_set: bool,
    pub other_conditions_note: Option<String>,
    /// Age the targets were computed for.
    pub age: u8,
    pub targets: NutritionTargets,
}

pub async fn upsert_profile<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    p: &ProfileWrite,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO nutri_profiles
           (user_id, height_cm, weight_kg, birth_date, gender, activity_level, goal,
            daily_budget_idr, other_conditions_note, computed_age, bmr_kcal, tdee_kcal,
            target_kcal, target_carbs_g, target_protein_g, target_fat_g, daily_budget_set, updated_at)
         VALUES ($1,$2,$3,$4,$5::gender,$6::activity_level,$7::goal,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17, now())
         ON CONFLICT (user_id) DO UPDATE SET
           height_cm = EXCLUDED.height_cm, weight_kg = EXCLUDED.weight_kg,
           birth_date = EXCLUDED.birth_date, gender = EXCLUDED.gender,
           activity_level = EXCLUDED.activity_level, goal = EXCLUDED.goal,
           daily_budget_idr = EXCLUDED.daily_budget_idr,
           daily_budget_set = nutri_profiles.daily_budget_set OR EXCLUDED.daily_budget_set,
           other_conditions_note = EXCLUDED.other_conditions_note,
           computed_age = EXCLUDED.computed_age, bmr_kcal = EXCLUDED.bmr_kcal,
           tdee_kcal = EXCLUDED.tdee_kcal, target_kcal = EXCLUDED.target_kcal,
           target_carbs_g = EXCLUDED.target_carbs_g, target_protein_g = EXCLUDED.target_protein_g,
           target_fat_g = EXCLUDED.target_fat_g, updated_at = now()",
    )
    .bind(user_id)
    .bind(p.height_cm as f32)
    .bind(p.weight_kg as f32)
    .bind(p.birth_date)
    .bind(p.gender.as_str())
    .bind(p.activity.as_str())
    .bind(p.goal.as_str())
    .bind(p.daily_budget_idr)
    .bind(&p.other_conditions_note)
    .bind(i16::from(p.age))
    .bind(p.targets.bmr.round() as i32)
    .bind(p.targets.tdee.round() as i32)
    .bind(p.targets.target_kcal.round() as i32)
    .bind(p.targets.carbs_g.round() as i32)
    .bind(p.targets.protein_g.round() as i32)
    .bind(p.targets.fat_g.round() as i32)
    .bind(p.budget_set)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn insert_weight<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    weight_kg: f64,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO weight_history (id, user_id, weight_kg) VALUES ($1, $2, $3)")
        .bind(crate::new_id())
        .bind(user_id)
        .bind(weight_kg as f32)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn get_medical(db: &sqlx::PgPool, user_id: Uuid) -> Result<UserMedical, sqlx::Error> {
    let conditions: Vec<String> = sqlx::query_scalar(
        "SELECT condition_code FROM user_conditions WHERE user_id = $1 ORDER BY condition_code",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    let allergens: Vec<String> = sqlx::query_scalar(
        "SELECT allergen_code FROM user_allergies WHERE user_id = $1 ORDER BY allergen_code",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    let avoid_foods: Vec<String> = sqlx::query_scalar(
        "SELECT keyword FROM user_avoid_foods WHERE user_id = $1 ORDER BY keyword",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(UserMedical {
        conditions,
        allergens,
        avoid_foods,
    })
}

/// Replaces the user's free-text avoided foods (callers normalise them first).
pub async fn replace_avoid_foods(
    conn: &mut PgConnection,
    user_id: Uuid,
    keywords: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM user_avoid_foods WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO user_avoid_foods (user_id, keyword)
         SELECT $1, k FROM unnest($2::text[]) AS k ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(keywords)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// Replaces the user's condition and allergy lists (callers validate codes first).
pub async fn replace_medical(
    conn: &mut PgConnection,
    user_id: Uuid,
    conditions: &[String],
    allergies: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM user_conditions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM user_allergies WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO user_conditions (user_id, condition_code)
         SELECT $1, c FROM unnest($2::text[]) AS c ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(conditions)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO user_allergies (user_id, allergen_code)
         SELECT $1, a FROM unnest($2::text[]) AS a ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(allergies)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---- reminders ------------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct Reminder {
    pub slot: String,
    pub local_time: NaiveTime,
    pub enabled: bool,
}

pub async fn get_reminders<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Vec<Reminder>, sqlx::Error> {
    sqlx::query_as(
        "SELECT slot, local_time, enabled FROM meal_reminders WHERE user_id = $1
         ORDER BY local_time",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
}

pub async fn replace_reminders(
    conn: &mut PgConnection,
    user_id: Uuid,
    reminders: &[Reminder],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM meal_reminders WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    for r in reminders {
        sqlx::query(
            "INSERT INTO meal_reminders (id, user_id, slot, local_time, enabled)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(crate::new_id())
        .bind(user_id)
        .bind(&r.slot)
        .bind(r.local_time)
        .bind(r.enabled)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
