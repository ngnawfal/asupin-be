//! Vendor/menu queries (PostGIS).

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

/// A menu joined with its vendor and the distance from the search point.
#[derive(Debug, Clone, FromRow)]
pub struct MenuCandidate {
    pub menu_id: Uuid,
    pub vendor_id: Uuid,
    pub vendor_name: String,
    pub vendor_type: String,
    pub lat: f64,
    pub lng: f64,
    pub open_hours: Option<Value>,
    pub address: Option<String>,
    pub vendor_photo: Option<String>,
    pub vendor_rating: Option<f32>,
    pub vendor_reviews: Option<i32>,
    pub vendor_category: Option<String>,
    pub vendor_price_range: Option<String>,
    pub verified: bool,
    pub menu_name: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
    pub menu_photo: Option<String>,
    pub is_estimate: bool,
    pub vendor_source: String,
    pub vendor_maps_url: Option<String>,
    pub grab_merchant_id: Option<String>,
    pub distance_m: f64,
}

const CANDIDATE_SELECT: &str = "
SELECT m.id AS menu_id, m.vendor_id, v.name AS vendor_name, v.type::text AS vendor_type,
       ST_Y(v.location::geometry) AS lat, ST_X(v.location::geometry) AS lng,
       v.open_hours, v.address, v.photo_url AS vendor_photo,
       v.rating::real AS vendor_rating, v.reviews_count AS vendor_reviews,
       v.category AS vendor_category, v.price_range AS vendor_price_range, v.verified,
       m.name AS menu_name, m.price_idr, m.calories, m.protein_g, m.carbs_g, m.fat_g,
       m.photo_url AS menu_photo, m.is_estimate, v.source AS vendor_source, v.maps_url AS vendor_maps_url,
       v.grab_merchant_id,
       ST_Distance(v.location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography) AS distance_m
FROM vendors v JOIN menus m ON m.vendor_id = v.id";

/// Available menus within `radius_m` of a point, nearest vendor first. `max_price` and the
/// case-insensitive substring `q` (vendor or menu name) are optional filters.
pub async fn menu_candidates<'e>(
    db: impl PgExecutor<'e>,
    lat: f64,
    lng: f64,
    radius_m: u32,
    max_price: Option<i64>,
    q: Option<&str>,
    limit: i64,
) -> Result<Vec<MenuCandidate>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{CANDIDATE_SELECT}
         WHERE ST_DWithin(v.location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $3)
           AND m.is_available
           AND ($4::bigint IS NULL OR m.price_idr <= $4)
           AND ($5::text IS NULL OR strpos(lower(v.name), lower($5)) > 0
                                 OR strpos(lower(m.name), lower($5)) > 0)
         ORDER BY distance_m, m.price_idr, m.id
         LIMIT $6"
    ))
    .bind(lat)
    .bind(lng)
    .bind(f64::from(radius_m))
    .bind(max_price)
    .bind(q)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Medical tags per menu, inherited from `menu_components → food_item_tags`.
/// Menus without components are ABSENT from the map (unverified); menus with components but no
/// tags map to an empty set.
pub async fn menu_tags<'e>(
    db: impl PgExecutor<'e>,
    menu_ids: &[Uuid],
) -> Result<HashMap<Uuid, HashSet<String>>, sqlx::Error> {
    let rows: Vec<(Uuid, Vec<String>)> = sqlx::query_as(
        "SELECT mc.menu_id, COALESCE(array_agg(DISTINCT fit.tag_code) FILTER (WHERE fit.tag_code IS NOT NULL), '{}')
         FROM menu_components mc
         LEFT JOIN food_item_tags fit ON fit.food_item_id = mc.food_item_id
         WHERE mc.menu_id = ANY($1)
         GROUP BY mc.menu_id",
    )
    .bind(menu_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, t)| (id, t.into_iter().collect()))
        .collect())
}

/// Menu name plus the names of its components, for matching foods a user avoids.
pub async fn menu_texts<'e>(
    db: impl PgExecutor<'e>,
    menu_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, sqlx::Error> {
    let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
        "SELECT m.id, m.name, COALESCE(array_agg(fi.name) FILTER (WHERE fi.name IS NOT NULL), '{}')
         FROM menus m
         LEFT JOIN menu_components mc ON mc.menu_id = m.id
         LEFT JOIN food_items fi ON fi.id = mc.food_item_id
         WHERE m.id = ANY($1)
         GROUP BY m.id, m.name",
    )
    .bind(menu_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, mut parts)| {
            parts.insert(0, name);
            (id, parts)
        })
        .collect())
}

#[derive(Debug, Clone, FromRow)]
pub struct VendorRow {
    pub id: Uuid,
    pub name: String,
    pub vendor_type: String,
    pub lat: f64,
    pub lng: f64,
    pub address: Option<String>,
    pub open_hours: Option<Value>,
    pub photo_url: Option<String>,
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    pub category: Option<String>,
    pub price_range: Option<String>,
    pub description: Option<String>,
    pub verified: bool,
    pub source: String,
    pub maps_url: Option<String>,
    pub grab_merchant_id: Option<String>,
}

pub async fn get_vendor<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<VendorRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, type::text AS vendor_type, ST_Y(location::geometry) AS lat,
                ST_X(location::geometry) AS lng, address, open_hours, photo_url,
                rating::real AS rating, reviews_count, category, price_range, description,
                verified, source, maps_url, grab_merchant_id
         FROM vendors WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
}

#[derive(Debug, Clone, FromRow)]
pub struct MenuRow {
    pub id: Uuid,
    pub vendor_id: Uuid,
    pub name: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
    pub photo_url: Option<String>,
    pub is_available: bool,
    pub is_estimate: bool,
}

const MENU_COLS: &str =
    "id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g, photo_url, is_available, is_estimate";

pub async fn vendor_menus<'e>(
    db: impl PgExecutor<'e>,
    vendor_id: Uuid,
) -> Result<Vec<MenuRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {MENU_COLS} FROM menus WHERE vendor_id = $1 AND is_available ORDER BY price_idr, name"
    ))
    .bind(vendor_id)
    .fetch_all(db)
    .await
}

pub async fn get_menu<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<MenuRow>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {MENU_COLS} FROM menus WHERE id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

#[derive(Debug, Clone, FromRow)]
pub struct ComponentRow {
    pub name: String,
    pub grams: f32,
}

pub async fn menu_components<'e>(
    db: impl PgExecutor<'e>,
    menu_id: Uuid,
) -> Result<Vec<ComponentRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT fi.name, mc.grams FROM menu_components mc
         JOIN food_items fi ON fi.id = mc.food_item_id
         WHERE mc.menu_id = $1 ORDER BY mc.grams DESC, fi.name",
    )
    .bind(menu_id)
    .fetch_all(db)
    .await
}

/// Distance in metres between a vendor and a point.
pub async fn distance_to_vendor<'e>(
    db: impl PgExecutor<'e>,
    vendor_id: Uuid,
    lat: f64,
    lng: f64,
) -> Result<Option<f64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT ST_Distance(location, ST_SetSRID(ST_MakePoint($3, $2), 4326)::geography)
         FROM vendors WHERE id = $1",
    )
    .bind(vendor_id)
    .bind(lat)
    .bind(lng)
    .fetch_optional(db)
    .await
}
