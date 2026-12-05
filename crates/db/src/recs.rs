//! Recommendation requests, preference signals and home recipes.

use std::collections::HashMap;

use chrono::NaiveDate;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

pub struct NewRequest<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub budget_idr: i64,
    pub lat: f64,
    pub lng: f64,
    pub meal_slot: &'a str,
    pub result_menu_ids: &'a [Uuid],
}

pub async fn insert_request<'e>(
    db: impl PgExecutor<'e>,
    r: &NewRequest<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO recommendation_requests (id, user_id, budget_idr, location, meal_slot, result_menu_ids)
         VALUES ($1, $2, $3, ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography, $6, $7)",
    )
    .bind(r.id)
    .bind(r.user_id)
    .bind(r.budget_idr)
    .bind(r.lat)
    .bind(r.lng)
    .bind(r.meal_slot)
    .bind(r.result_menu_ids)
    .execute(db)
    .await
    .map(|_| ())
}

/// Marks which menu the user picked from a recommendation (only the owner's request).
pub async fn set_chosen<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    request_id: Uuid,
    menu_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE recommendation_requests SET chosen_menu_id = $3 WHERE id = $1 AND user_id = $2",
    )
    .bind(request_id)
    .bind(user_id)
    .bind(menu_id)
    .execute(db)
    .await
    .map(|r| r.rows_affected() > 0)
}

/// How often the user logged each vendor since `since` (vendor id → count).
pub async fn vendor_preference_counts<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    since: NaiveDate,
) -> Result<HashMap<Uuid, u32>, sqlx::Error> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT m.vendor_id, COUNT(*) FROM food_logs l JOIN menus m ON m.id = l.menu_id
         WHERE l.user_id = $1 AND l.local_date >= $2 GROUP BY m.vendor_id",
    )
    .bind(user_id)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(v, c)| (v, c as u32)).collect())
}

#[derive(Debug, Clone, FromRow)]
pub struct RecipeRow {
    pub id: Uuid,
    pub title: String,
    pub cost_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
    pub needs_rice_cooker: bool,
    pub suitable_slots: Vec<String>,
    pub steps: Option<serde_json::Value>,
    pub tags: Vec<String>,
}

/// Home recipes costing at most `max_cost` (and, when `rice_cooker` is false, not needing one).
pub async fn recipes<'e>(
    db: impl PgExecutor<'e>,
    max_cost: Option<i64>,
    has_rice_cooker: bool,
) -> Result<Vec<RecipeRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.title, r.cost_idr, r.calories, r.protein_g, r.carbs_g, r.fat_g,
                r.needs_rice_cooker, r.suitable_slots, r.steps,
                COALESCE(array_agg(rt.tag_code) FILTER (WHERE rt.tag_code IS NOT NULL), '{}') AS tags
         FROM recipes r LEFT JOIN recipe_tags rt ON rt.recipe_id = r.id
         WHERE ($1::bigint IS NULL OR r.cost_idr <= $1) AND ($2 OR NOT r.needs_rice_cooker)
         GROUP BY r.id ORDER BY r.cost_idr, r.title",
    )
    .bind(max_cost)
    .bind(has_rice_cooker)
    .fetch_all(db)
    .await
}
