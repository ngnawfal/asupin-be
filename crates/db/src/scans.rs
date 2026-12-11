//! Quick Food Scan records.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct ScanRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub image_key: String,
    pub model_version: String,
    pub raw_detections: Value,
    pub result: Value,
    pub corrections: Option<Value>,
    pub confirmed: bool,
    pub created_at: DateTime<Utc>,
}

const COLS: &str =
    "id, user_id, image_key, model_version, raw_detections, result, corrections, confirmed, created_at";

pub async fn insert_scan<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    user_id: Uuid,
    image_key: &str,
    model_version: &str,
    raw_detections: &Value,
    result: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO food_scans (id, user_id, image_key, model_version, raw_detections, result)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(user_id)
    .bind(image_key)
    .bind(model_version)
    .bind(raw_detections)
    .bind(result)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn get_scan<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<ScanRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLS} FROM food_scans WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
}

/// Marks a scan confirmed exactly once (returns `false` if it already was).
pub async fn mark_confirmed<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
    corrections: &Value,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE food_scans SET confirmed = true, corrections = $3
         WHERE id = $1 AND user_id = $2 AND NOT confirmed",
    )
    .bind(id)
    .bind(user_id)
    .bind(corrections)
    .execute(db)
    .await
    .map(|r| r.rows_affected() > 0)
}

pub async fn scan_owned<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM food_scans WHERE id = $1 AND user_id = $2)")
        .bind(id)
        .bind(user_id)
        .fetch_one(db)
        .await
}

/// Scan images past retention (`days`) whose owner did not consent to training use.
pub async fn expired_scans<'e>(
    db: impl PgExecutor<'e>,
    days: i32,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.id, s.image_key FROM food_scans s JOIN users u ON u.id = s.user_id
         WHERE NOT u.consent_training AND s.created_at < now() - make_interval(days => $1)",
    )
    .bind(days)
    .fetch_all(db)
    .await
}

pub async fn delete_scans<'e>(db: impl PgExecutor<'e>, ids: &[Uuid]) -> Result<u64, sqlx::Error> {
    sqlx::query("DELETE FROM food_scans WHERE id = ANY($1)")
        .bind(ids)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

/// Food item lookup by YOLO label (nutrition per 100 g + default portion + tags).
#[derive(Debug, Clone, FromRow)]
pub struct FoodItemRow {
    pub id: Uuid,
    pub name: String,
    pub yolo_label: Option<String>,
    pub default_portion_g: f32,
    pub kcal_per_100g: f32,
    pub protein_per_100g: f32,
    pub carbs_per_100g: f32,
    pub fat_per_100g: f32,
    pub tags: Vec<String>,
}

const ITEM_SELECT: &str = "
SELECT fi.id, fi.name, fi.yolo_label, fi.default_portion_g, fi.kcal_per_100g, fi.protein_per_100g,
       fi.carbs_per_100g, fi.fat_per_100g,
       COALESCE(array_agg(t.tag_code) FILTER (WHERE t.tag_code IS NOT NULL), '{}') AS tags
FROM food_items fi LEFT JOIN food_item_tags t ON t.food_item_id = fi.id";

pub async fn items_by_yolo_labels<'e>(
    db: impl PgExecutor<'e>,
    labels: &[String],
) -> Result<Vec<FoodItemRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{ITEM_SELECT} WHERE fi.yolo_label = ANY($1) GROUP BY fi.id"
    ))
    .bind(labels)
    .fetch_all(db)
    .await
}

pub async fn items_by_ids<'e>(
    db: impl PgExecutor<'e>,
    ids: &[Uuid],
) -> Result<Vec<FoodItemRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{ITEM_SELECT} WHERE fi.id = ANY($1) GROUP BY fi.id"
    ))
    .bind(ids)
    .fetch_all(db)
    .await
}

/// Foods whose name contains `q` or is close to it, plated dishes before raw ingredients, for the
/// "wrong detection? search" box.
pub async fn search_foods<'e>(
    db: impl PgExecutor<'e>,
    q: &str,
    limit: i64,
) -> Result<Vec<FoodItemRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{ITEM_SELECT}
         WHERE strpos(lower(fi.name), lower($1)) > 0
            OR similarity(lower(fi.name), lower($1)) >= 0.3
            OR strpos(replace(coalesce(fi.yolo_label, ''), '_', ' '), lower($1)) > 0
         GROUP BY fi.id
         ORDER BY (fi.yolo_label IS NOT NULL) DESC,
                  (lower(fi.name) ~ 'mentah|raw|segar|kering|bubuk|tepung') ASC,
                  (strpos(lower(fi.name), lower($1)) = 1) DESC,
                  similarity(lower(fi.name), lower($1)) DESC, length(fi.name), fi.name
         LIMIT $2"
    ))
    .bind(q)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Best food item for a (model-supplied) name: a table entry containing the name ("sambal" →
/// "Sambal terasi", shortest first) or else the closest by pg_trgm similarity ≥ `min_similarity`.
pub async fn find_food_by_name<'e>(
    db: impl PgExecutor<'e>,
    name: &str,
    min_similarity: f32,
) -> Result<Option<FoodItemRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{ITEM_SELECT}
         WHERE similarity(lower(fi.name), lower($1)) >= $2
            OR (length($1) >= 4 AND strpos(lower(fi.name), lower($1)) > 0)
         GROUP BY fi.id
         ORDER BY (strpos(lower(fi.name), lower($1)) > 0) DESC,
                  similarity(lower(fi.name), lower($1)) DESC, length(fi.name), fi.name
         LIMIT 1"
    ))
    .bind(name)
    .bind(min_similarity)
    .fetch_optional(db)
    .await
}
