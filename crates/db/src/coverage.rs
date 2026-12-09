//! Area coverage storage: importing discovered places as unverified vendors with estimated menus,
//! and remembering which map cells were already discovered.

use std::collections::{HashMap, HashSet};

use domain::coverage::{Archetype, Place};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct FoodNutri {
    pub id: Uuid,
    pub name: String,
    pub kcal_per_100g: f32,
    pub protein_per_100g: f32,
    pub carbs_per_100g: f32,
    pub fat_per_100g: f32,
}

/// Nutrition table keyed by lowercase food name.
pub struct FoodIndex(HashMap<String, FoodNutri>);

impl FoodIndex {
    pub async fn load<'e>(db: impl PgExecutor<'e>) -> Result<Self, sqlx::Error> {
        let rows: Vec<FoodNutri> = sqlx::query_as(
            "SELECT id, name, kcal_per_100g, protein_per_100g, carbs_per_100g, fat_per_100g FROM food_items",
        )
        .fetch_all(db)
        .await?;
        Ok(Self(
            rows.into_iter()
                .map(|f| (f.name.to_lowercase(), f))
                .collect(),
        ))
    }

    pub fn get(&self, name: &str) -> Option<&FoodNutri> {
        self.0.get(&name.to_lowercase())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Imported {
    /// New vendor with this many estimated menus.
    New { menus: usize },
    /// The `(source, source_ref)` pair already exists; nothing changed.
    Exists,
}

/// Inserts one place as an **unverified** vendor with estimated menus composed from the nutrition
/// table. Idempotent per `(source, source_ref)`. Menus whose foods are missing are skipped.
pub async fn import_place(
    conn: &mut PgConnection,
    place: &Place,
    source: &str,
    foods: &FoodIndex,
) -> Result<Imported, sqlx::Error> {
    let vendor_id = crate::new_id();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO vendors (id, name, type, location, address, open_hours, verified, source, source_ref, maps_url,
                              photo_url, rating, reviews_count, price_range, category, description)
         VALUES ($1, $2, $3::vendor_type, ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography, $6, $7, false, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16)
         ON CONFLICT (source, source_ref) WHERE source_ref IS NOT NULL DO NOTHING
         RETURNING id",
    )
    .bind(vendor_id)
    .bind(&place.name)
    .bind(place.archetype.vendor_type())
    .bind(place.lat)
    .bind(place.lng)
    .bind(&place.address)
    .bind(&place.open_hours)
    .bind(source)
    .bind(&place.source_ref)
    .bind(&place.maps_url)
    .bind(&place.photo_url)
    .bind(place.rating)
    .bind(place.reviews_count)
    .bind(&place.price_range)
    .bind(&place.category)
    .bind(&place.description)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(vendor_id) = inserted else {
        return Ok(Imported::Exists);
    };

    let mut menus = 0;
    for t in place.archetype.menus() {
        let parts: Vec<(&FoodNutri, f32)> = t
            .components
            .iter()
            .filter_map(|(name, grams)| foods.get(name).map(|f| (f, *grams)))
            .collect();
        if parts.is_empty() {
            continue;
        }
        let sum =
            |f: fn(&FoodNutri) -> f32| parts.iter().map(|(n, g)| f(n) * g / 100.0).sum::<f32>();
        let menu_name = if place.archetype.uses_place_name() {
            place.name.as_str()
        } else {
            t.name
        };
        let price_idr = if place.archetype.uses_place_name() {
            place.estimated_price_idr().unwrap_or(t.price_idr)
        } else {
            t.price_idr
        };
        let menu_id = crate::new_id();
        sqlx::query(
            "INSERT INTO menus (id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g, is_estimate)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, true)",
        )
        .bind(menu_id)
        .bind(vendor_id)
        .bind(menu_name)
        .bind(price_idr)
        .bind(sum(|n| n.kcal_per_100g).round() as i32)
        .bind(sum(|n| n.protein_per_100g))
        .bind(sum(|n| n.carbs_per_100g))
        .bind(sum(|n| n.fat_per_100g))
        .execute(&mut *conn)
        .await?;
        for (food, grams) in parts {
            sqlx::query(
                "INSERT INTO menu_components (menu_id, food_item_id, grams) VALUES ($1, $2, $3)
                 ON CONFLICT DO NOTHING",
            )
            .bind(menu_id)
            .bind(food.id)
            .bind(grams)
            .execute(&mut *conn)
            .await?;
        }
        menus += 1;
    }
    Ok(Imported::New { menus })
}

/// Vendors with at least one available menu within `radius_m` of a point.
pub async fn count_vendors_near<'e>(
    db: impl PgExecutor<'e>,
    lat: f64,
    lng: f64,
    radius_m: u32,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM vendors v
         WHERE ST_DWithin(v.location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $3)
           AND EXISTS (SELECT 1 FROM menus m WHERE m.vendor_id = v.id AND m.is_available)",
    )
    .bind(lat)
    .bind(lng)
    .bind(f64::from(radius_m))
    .fetch_one(db)
    .await
}

/// Whether the cell was synced successfully (or failed recently) and should not be retried yet.
pub async fn area_is_fresh<'e>(
    db: impl PgExecutor<'e>,
    cell_key: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM area_syncs WHERE cell_key = $1 AND fresh_until > now())",
    )
    .bind(cell_key)
    .fetch_one(db)
    .await
}

/// Outcome of one discovery attempt for a map cell.
pub struct AreaSync<'a> {
    pub cell_key: &'a str,
    pub lat: f64,
    pub lng: f64,
    pub source: &'a str,
    pub vendors_found: i32,
    pub ok: bool,
    /// How long before the cell may be discovered again.
    pub fresh_for_secs: i64,
}

pub async fn mark_area<'e>(db: impl PgExecutor<'e>, r: &AreaSync<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO area_syncs (cell_key, lat, lng, source, vendors_found, ok, synced_at, fresh_until)
         VALUES ($1, $2, $3, $4, $5, $6, now(), now() + make_interval(secs => $7))
         ON CONFLICT (cell_key) DO UPDATE SET source = EXCLUDED.source, vendors_found = EXCLUDED.vendors_found,
           ok = EXCLUDED.ok, synced_at = now(), fresh_until = EXCLUDED.fresh_until",
    )
    .bind(r.cell_key)
    .bind(r.lat)
    .bind(r.lng)
    .bind(r.source)
    .bind(r.vendors_found)
    .bind(r.ok)
    .bind(r.fresh_for_secs as f64)
    .execute(db)
    .await
    .map(|_| ())
}

// ---- GrabFood vendor deduplication & real-menu enrichment ------------------------------------

#[derive(Debug, Clone)]
pub struct GrabDishUpsert {
    pub grab_item_id: String,
    pub name: String,
    pub price_idr: i64,
    pub photo_url: Option<String>,
    pub available: bool,
}

#[derive(Debug, Clone)]
pub struct GrabVendorUpsert {
    pub grab_merchant_id: String,
    pub name: String,
    pub chain_name: String,
    pub vendor_type: String,
    pub archetype: Archetype,
    pub lat: f64,
    pub lng: f64,
    pub maps_url: Option<String>,
    pub address: Option<String>,
    pub open_hours: Option<Value>,
    pub photo_url: Option<String>,
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    pub price_range: Option<String>,
    pub category: Option<String>,
    pub dishes: Vec<GrabDishUpsert>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrabUpsertOutcome {
    /// Merged GrabFood photo, rating, id, and menus into an existing Google Maps/manual/OSM vendor.
    Merged { vendor_id: Uuid, menus: usize },
    /// Inserted a brand new GrabFood vendor row.
    Inserted { vendor_id: Uuid, menus: usize },
}

/// Normalizes a restaurant name for cross-source deduplication (Google Maps <-> GrabFood):
/// strips Grab's `" - Branch"` suffix, punctuation, and generic Indonesian eatery prefixes.
pub fn normalize_vendor_name(raw: &str) -> String {
    let base = raw.split(" - ").next().unwrap_or(raw);
    let cleaned: String = base
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut s = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    for prefix in [
        "rumah makan ",
        "warung makan ",
        "restoran ",
        "warung ",
        "kedai ",
        "resto ",
        "depot ",
        "dapur ",
        "rm ",
        "wm ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if rest.len() >= 4 {
                s = rest.to_string();
                break;
            }
        }
    }
    s
}

/// `true` when two restaurant names within `distance_m` likely refer to the exact same venue.
pub fn names_match(a_raw: &str, b_raw: &str, distance_m: f64) -> bool {
    let a = normalize_vendor_name(a_raw);
    let b = normalize_vendor_name(b_raw);
    if a.len() < 3 || b.len() < 3 {
        return false;
    }
    if a == b {
        return distance_m <= 800.0;
    }
    let min_len = a.len().min(b.len());
    if min_len >= 6 && distance_m <= 450.0 && (a.contains(&b) || b.contains(&a)) {
        return true;
    }
    if distance_m <= 400.0 {
        let ta: HashSet<&str> = a.split_whitespace().filter(|w| w.len() >= 2).collect();
        let tb: HashSet<&str> = b.split_whitespace().filter(|w| w.len() >= 2).collect();
        let inter = ta.intersection(&tb).count();
        let union = ta.union(&tb).count();
        if inter >= 2 && union > 0 && (inter as f64 / union as f64) >= 0.65 {
            return true;
        }
    }
    false
}

/// Maps a real GrabFood dish name to TKPI food components for nutrition & Medical Guard estimation.
fn infer_dish_components(name: &str, fallback: Archetype) -> Vec<(&'static str, f32)> {
    let low = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));

    // Drinks
    if has(&["es teh", "ice tea", "iced tea", "teh manis"]) {
        return vec![("Es teh manis", 250.0)];
    }
    if has(&["teh tawar", "teh hangat", "hot tea"]) {
        return vec![("Teh tawar", 250.0)];
    }
    if has(&["jeruk", "orange"]) {
        return vec![("Jeruk hangat", 250.0)];
    }
    if has(&["susu", "milk"]) && !has(&["nasi", "ayam", "mie"]) {
        return vec![("Susu UHT", 200.0)];
    }

    let mut comps: Vec<(&'static str, f32)> = Vec::new();
    let has_rice = has(&["nasi", "rice", "paket", "komplit", "hemat", "box"]);
    if has_rice {
        comps.push(("Nasi putih", 150.0));
    }

    if has(&["geprek", "smashed"]) {
        comps.push(("Ayam geprek", 120.0));
        comps.push(("Sambal bawang", 15.0));
    } else if has(&["ayam bakar", "ayam panggang", "grilled chicken"]) {
        comps.push(("Ayam bakar", 100.0));
    } else if has(&["ayam rica", "rica"]) {
        comps.push(("Ayam rica-rica", 100.0));
    } else if has(&["ayam", "chicken", "crispy", "bfc", "katsu", "fillet"]) {
        comps.push(("Ayam goreng", 90.0));
    }

    if has(&[
        "sapi", "beef", "rendang", "empal", "semur", "daging", "iga", "steak",
    ]) {
        comps.push(("Semur daging sapi", 80.0));
    }
    if has(&["lele"]) {
        comps.push(("Ikan lele goreng", 95.0));
    } else if has(&["nila", "gurame", "ikan", "fish"]) {
        comps.push(("Ikan nila goreng", 100.0));
    }
    if has(&["udang", "shrimp"]) {
        comps.push(("Udang goreng tepung", 75.0));
    }
    if has(&["cumi", "squid"]) {
        comps.push(("Cumi goreng tepung", 75.0));
    }
    if has(&["telur balado"]) {
        comps.push(("Telur balado", 65.0));
    } else if has(&["telur rebus", "boiled egg"]) {
        comps.push(("Telur rebus", 55.0));
    } else if has(&["telur dadar", "omelet", "omelette"]) {
        comps.push(("Telur dadar", 60.0));
    } else if has(&["telur", "egg", "ceplok"]) {
        comps.push(("Telur ceplok", 55.0));
    }
    if has(&["tempe"]) {
        comps.push(("Tempe goreng", 50.0));
    }
    if has(&["tahu", "tofu"]) {
        comps.push(("Tahu goreng", 55.0));
    }
    if has(&["kangkung"]) {
        comps.push(("Tumis kangkung", 80.0));
    } else if has(&["sayur", "lalap", "capcay"]) {
        comps.push(("Sayuran rebus (lalap)", 70.0));
    }
    if has(&["bakso", "meatball"]) {
        comps.push(("Bakso sapi", 110.0));
        comps.push(("Mie kuning rebus", 80.0));
    }
    if has(&["soto"]) {
        comps.push(("Kuah soto", 220.0));
        if !has_rice {
            comps.push(("Nasi putih", 130.0));
        }
    }
    if has(&["bubur", "porridge"]) {
        comps.push(("Bubur nasi", 250.0));
        comps.push(("Ayam suwir", 45.0));
    }
    if has(&["indomie", "mie", "mi ", "noodle", "ramen", "bakmi"]) {
        comps.push(("Mie instan matang", 180.0));
    }
    if has(&["bihun", "kwetiau"]) {
        comps.push(("Bihun goreng", 140.0));
    }
    if has(&["sate"]) {
        comps.push(("Ayam bakar", 90.0));
        comps.push(("Sambal pecel kacang", 30.0));
    }
    if has(&["pecel", "gado"]) {
        comps.push(("Sayuran rebus (lalap)", 90.0));
        comps.push(("Sambal pecel kacang", 30.0));
    }
    if has(&["seblak"]) {
        comps.push(("Mie kuning rebus", 100.0));
        comps.push(("Kerupuk putih", 30.0));
        comps.push(("Sambal bawang", 20.0));
    }
    if has(&["sambal", "pedas", "pedes", "level", "chili", "balado"])
        && !comps.iter().any(|(c, _)| c.starts_with("Sambal"))
    {
        comps.push(("Sambal bawang", 15.0));
    }
    if has(&["usus"]) {
        comps.push(("Usus ayam goreng", 50.0));
    }
    if has(&["ati", "hati"]) {
        comps.push(("Hati ayam bumbu", 55.0));
    }
    if has(&["perkedel"]) {
        comps.push(("Perkedel kentang", 55.0));
    }
    if has(&["bakwan", "mendoan", "gorengan"]) {
        comps.push(("Bakwan goreng", 55.0));
    }
    if has(&["pisang goreng"]) {
        comps.push(("Pisang goreng", 70.0));
    }
    if has(&["roti", "burger", "toast", "sandwich"]) {
        comps.push(("Roti tawar", 80.0));
    }

    if comps.is_empty() {
        // Fallback to first template of vendor archetype so nutrition & Medical Guard remain grounded.
        if let Some(first) = fallback.menus().first() {
            return first.components.to_vec();
        }
        return vec![("Nasi putih", 150.0), ("Ayam goreng", 80.0)];
    }
    comps
}

#[derive(FromRow)]
struct NearbyMatchRow {
    id: Uuid,
    name: String,
    distance_m: f64,
}

/// Finds an existing DB vendor near `(user_lat, user_lng)` that represents the same restaurant as
/// a GrabFood merchant (even when Grab did not return `latlng`), verifying both normalized name
/// match AND proximity consistency with Grab's reported `expected_dist_m`.
#[allow(clippy::too_many_arguments)]
pub async fn find_matching_vendor_for_grab(
    conn: &mut PgConnection,
    grab_merchant_id: &str,
    name: &str,
    chain_name: &str,
    user_lat: f64,
    user_lng: f64,
    search_radius_m: f64,
    expected_dist_m: Option<f64>,
) -> Result<Option<Uuid>, sqlx::Error> {
    if let Some(id) =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM vendors WHERE grab_merchant_id = $1 LIMIT 1")
            .bind(grab_merchant_id)
            .fetch_optional(&mut *conn)
            .await?
    {
        return Ok(Some(id));
    }

    let nearby: Vec<NearbyMatchRow> = sqlx::query_as(
        "SELECT id, name,
                ST_Distance(location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography) AS distance_m
         FROM vendors
         WHERE grab_merchant_id IS NULL
           AND ST_DWithin(location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $3)
         ORDER BY distance_m
         LIMIT 200",
    )
    .bind(user_lat)
    .bind(user_lng)
    .bind(search_radius_m)
    .fetch_all(&mut *conn)
    .await?;

    for row in nearby {
        if let Some(exp_m) = expected_dist_m {
            // Grab's `distanceInKm` is road/routing distance (usually ~1.1-1.5x straight-line);
            // reject obvious wrong-branch matches far outside the plausible band.
            if (row.distance_m - exp_m).abs() > (exp_m * 0.65).max(1500.0) {
                continue;
            }
        }
        if names_match(name, &row.name, 0.0)
            || (!chain_name.is_empty() && names_match(chain_name, &row.name, 0.0))
        {
            return Ok(Some(row.id));
        }
    }
    Ok(None)
}

/// Enriches a specific existing vendor row with GrabFood's id, real photo, rating, price range,
/// and real dishes (preserving the existing vendor's exact Google Maps GPS coordinates).
pub async fn enrich_vendor_from_grab(
    conn: &mut PgConnection,
    vendor_id: Uuid,
    g: &GrabVendorUpsert,
    foods: &FoodIndex,
) -> Result<usize, sqlx::Error> {
    sqlx::query(
        "UPDATE vendors SET
            grab_merchant_id = COALESCE(grab_merchant_id, $2),
            photo_url        = COALESCE($3, photo_url),
            rating           = COALESCE($4, rating),
            reviews_count    = COALESCE($5, reviews_count),
            price_range      = COALESCE($6, price_range),
            category         = COALESCE(category, $7),
            address          = COALESCE(address, $8),
            open_hours       = COALESCE($9, open_hours),
            maps_url         = COALESCE(maps_url, $10)
         WHERE id = $1",
    )
    .bind(vendor_id)
    .bind(&g.grab_merchant_id)
    .bind(&g.photo_url)
    .bind(g.rating)
    .bind(g.reviews_count)
    .bind(&g.price_range)
    .bind(&g.category)
    .bind(&g.address)
    .bind(&g.open_hours)
    .bind(&g.maps_url)
    .execute(&mut *conn)
    .await?;

    upsert_grab_dishes(conn, vendor_id, g, foods, true).await
}

/// Merges a GrabFood merchant (with verified GPS coordinates) into an existing nearby vendor or
/// inserts a unified `source = 'grab'` row, then upserts its real GrabFood dishes.
pub async fn upsert_grab_merchant(
    conn: &mut PgConnection,
    g: &GrabVendorUpsert,
    foods: &FoodIndex,
) -> Result<GrabUpsertOutcome, sqlx::Error> {
    let mut existing_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM vendors WHERE grab_merchant_id = $1 LIMIT 1")
            .bind(&g.grab_merchant_id)
            .fetch_optional(&mut *conn)
            .await?;

    if existing_id.is_none() {
        let nearby: Vec<NearbyMatchRow> = sqlx::query_as(
            "SELECT id, name,
                    ST_Distance(location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography) AS distance_m
             FROM vendors
             WHERE grab_merchant_id IS NULL
               AND ST_DWithin(location, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, 800)
             ORDER BY distance_m
             LIMIT 40",
        )
        .bind(g.lat)
        .bind(g.lng)
        .fetch_all(&mut *conn)
        .await?;

        for row in nearby {
            if names_match(&g.name, &row.name, row.distance_m)
                || (!g.chain_name.is_empty()
                    && names_match(&g.chain_name, &row.name, row.distance_m))
            {
                existing_id = Some(row.id);
                break;
            }
        }
    }

    if let Some(vid) = existing_id {
        let menus = enrich_vendor_from_grab(conn, vid, g, foods).await?;
        return Ok(GrabUpsertOutcome::Merged {
            vendor_id: vid,
            menus,
        });
    }

    let vid = crate::new_id();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO vendors (
            id, name, type, location, address, open_hours, verified, source, source_ref,
            maps_url, grab_merchant_id, photo_url, rating, reviews_count, price_range, category
         )
         VALUES (
            $1, $2, $3::vendor_type, ST_SetSRID(ST_MakePoint($5, $4), 4326)::geography,
            $6, $7, false, 'grab', $8, $9, $8, $10, $11, $12, $13, $14
         )
         ON CONFLICT (grab_merchant_id) WHERE grab_merchant_id IS NOT NULL DO NOTHING
         RETURNING id",
    )
    .bind(vid)
    .bind(&g.name)
    .bind(&g.vendor_type)
    .bind(g.lat)
    .bind(g.lng)
    .bind(&g.address)
    .bind(&g.open_hours)
    .bind(&g.grab_merchant_id)
    .bind(&g.maps_url)
    .bind(&g.photo_url)
    .bind(g.rating)
    .bind(g.reviews_count)
    .bind(&g.price_range)
    .bind(&g.category)
    .fetch_optional(&mut *conn)
    .await?;

    let Some(vid) = inserted else {
        if let Some(race_id) = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM vendors WHERE grab_merchant_id = $1 LIMIT 1",
        )
        .bind(&g.grab_merchant_id)
        .fetch_optional(&mut *conn)
        .await?
        {
            let menus = enrich_vendor_from_grab(conn, race_id, g, foods).await?;
            return Ok(GrabUpsertOutcome::Merged {
                vendor_id: race_id,
                menus,
            });
        }
        return Ok(GrabUpsertOutcome::Inserted {
            vendor_id: vid,
            menus: 0,
        });
    };

    let menus = upsert_grab_dishes(conn, vid, g, foods, false).await?;
    Ok(GrabUpsertOutcome::Inserted {
        vendor_id: vid,
        menus,
    })
}

async fn upsert_grab_dishes(
    conn: &mut PgConnection,
    vendor_id: Uuid,
    g: &GrabVendorUpsert,
    foods: &FoodIndex,
    merged: bool,
) -> Result<usize, sqlx::Error> {
    // Upsert real GrabFood dishes (with real names, exact prices, and dish photos).
    let mut upserted_menus = 0usize;
    for dish in &g.dishes {
        if dish.name.trim().is_empty() || dish.price_idr <= 0 || dish.grab_item_id.is_empty() {
            continue;
        }
        let comp_specs = infer_dish_components(&dish.name, g.archetype);
        let parts: Vec<(&FoodNutri, f32)> = comp_specs
            .iter()
            .filter_map(|(name, grams)| foods.get(name).map(|f| (f, *grams)))
            .collect();
        if parts.is_empty() {
            continue;
        }
        let sum =
            |f: fn(&FoodNutri) -> f32| parts.iter().map(|(n, g)| f(n) * g / 100.0).sum::<f32>();
        let menu_id = crate::new_id();
        let actual_id: Uuid = sqlx::query_scalar(
            "INSERT INTO menus (
                id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g,
                photo_url, is_available, is_estimate, grab_item_id
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, true, $11)
             ON CONFLICT (vendor_id, grab_item_id) WHERE grab_item_id IS NOT NULL DO UPDATE SET
                name         = EXCLUDED.name,
                price_idr    = EXCLUDED.price_idr,
                photo_url    = COALESCE(EXCLUDED.photo_url, menus.photo_url),
                is_available = EXCLUDED.is_available
             RETURNING id",
        )
        .bind(menu_id)
        .bind(vendor_id)
        .bind(dish.name.trim())
        .bind(dish.price_idr)
        .bind(sum(|n| n.kcal_per_100g).round() as i32)
        .bind(sum(|n| n.protein_per_100g))
        .bind(sum(|n| n.carbs_per_100g))
        .bind(sum(|n| n.fat_per_100g))
        .bind(&dish.photo_url)
        .bind(dish.available)
        .bind(&dish.grab_item_id)
        .fetch_one(&mut *conn)
        .await?;

        for (food, grams) in parts {
            sqlx::query(
                "INSERT INTO menu_components (menu_id, food_item_id, grams) VALUES ($1, $2, $3)
                 ON CONFLICT DO NOTHING",
            )
            .bind(actual_id)
            .bind(food.id)
            .bind(grams)
            .execute(&mut *conn)
            .await?;
        }
        if dish.available {
            upserted_menus += 1;
        }
    }

    // If this vendor got real GrabFood dishes, hide generic placeholder estimate menus so the user
    // sees real GrabFood menu names, photos, and prices instead of generic templates.
    if upserted_menus > 0 {
        sqlx::query(
            "UPDATE menus SET is_available = false
             WHERE vendor_id = $1 AND is_estimate = true AND grab_item_id IS NULL",
        )
        .bind(vendor_id)
        .execute(&mut *conn)
        .await?;
    } else if !merged {
        // Brand-new GrabFood merchant whose inline search listing returned 0 dishes: seed its
        // archetype placeholder so it still appears in LokaMakan until full menu is opened.
        for t in g.archetype.menus().iter().take(2) {
            let parts: Vec<(&FoodNutri, f32)> = t
                .components
                .iter()
                .filter_map(|(name, grams)| foods.get(name).map(|f| (f, *grams)))
                .collect();
            if parts.is_empty() {
                continue;
            }
            let sum =
                |f: fn(&FoodNutri) -> f32| parts.iter().map(|(n, g)| f(n) * g / 100.0).sum::<f32>();
            let mid = crate::new_id();
            sqlx::query(
                "INSERT INTO menus (id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g, is_estimate)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, true)",
            )
            .bind(mid)
            .bind(vendor_id)
            .bind(if g.archetype.uses_place_name() { g.name.as_str() } else { t.name })
            .bind(t.price_idr)
            .bind(sum(|n| n.kcal_per_100g).round() as i32)
            .bind(sum(|n| n.protein_per_100g))
            .bind(sum(|n| n.carbs_per_100g))
            .bind(sum(|n| n.fat_per_100g))
            .execute(&mut *conn)
            .await?;
            for (food, grams) in parts {
                sqlx::query(
                    "INSERT INTO menu_components (menu_id, food_item_id, grams) VALUES ($1, $2, $3)
                     ON CONFLICT DO NOTHING",
                )
                .bind(mid)
                .bind(food.id)
                .bind(grams)
                .execute(&mut *conn)
                .await?;
            }
            upserted_menus += 1;
        }
    }

    Ok(upserted_menus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_matches_google_and_grab_names() {
        assert_eq!(
            normalize_vendor_name("Ayam Geprek Ploso - Dersalam"),
            "ayam geprek ploso"
        );
        assert_eq!(normalize_vendor_name("Warung Makan Bu Mul"), "bu mul");
        assert!(names_match(
            "Ayam Geprek Ploso - Dersalam",
            "Ayam Geprek Ploso",
            120.0
        ));
        assert!(names_match(
            "Nasi Goreng Brebes 02 - Sekayu",
            "Warung Nasi Goreng Brebes 02",
            200.0
        ));
        assert!(!names_match("Ayam Geprek Ploso", "Bakso Pak Hardi", 80.0));
        assert!(!names_match(
            "Ayam Geprek Ploso",
            "Ayam Geprek Ploso",
            2500.0
        ));
    }
}
