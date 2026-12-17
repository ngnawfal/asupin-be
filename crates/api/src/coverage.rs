//! Automatic area discovery: when a user searches somewhere we have little data for, fetch eating
//! places around them on demand (via the standalone `grab.nawf.dev` API when configured,
//! with OpenStreetMap Overpass as fallback), store them as **unverified** vendors with
//! **estimated** menus, and let the normal pipeline (budget, Medical Guard, scoring) pick from them.
//!
//! Everything here is best-effort: any failure is logged and the request continues with the data
//! we already have. A cell is fetched at most once per [`FRESH_SECS`] (failures retry after
//! [`RETRY_SECS`]), at most [`MAX_SYNCS_PER_HOUR`] times per hour overall.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use db::coverage::{
    enrich_vendor_from_grab, find_matching_vendor_for_grab, names_match, upsert_grab_merchant,
    FoodIndex, GrabDishUpsert, GrabUpsertOutcome, GrabVendorUpsert,
};
use domain::coverage::{
    cell_key, classify, overpass_query, parse_overpass, valid_coordinates, Archetype, Place,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    grab::{group_thousands, GrabError, GrabMenu, GrabMerchant},
    state::AppState,
};

const FRESH_SECS: i64 = 30 * 24 * 3600;
const QUERY_FRESH_SECS: i64 = 7 * 24 * 3600;
const RETRY_SECS: i64 = 10 * 60;
const MAX_SYNCS_PER_HOUR: u32 = 60;
const FETCH_RADIUS_M: u32 = 2_500;
/// Extra GrabFood keywords pulled in the background after the two inline ones ("makanan", "nasi").
/// Measured around Tembalang: the two inline queries reach about 60 merchants, these add up to ~290.
const GRAB_EXTRA_QUERIES: &[&str] = &["ayam", "mie", "bakso", "geprek", "sate", "soto", "kopi"];
/// GrabFood answers HTTP 429 to bursts (28 quick calls tripped it), so extra queries run one at a time.
const GRAB_EXTRA_GAP: Duration = Duration::from_secs(2);
const MAX_EXTRA_SYNCS_PER_HOUR: u32 = 6;
/// Per mirror: public Overpass instances are often overloaded, so fail over quickly.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const USER_AGENT: &str = "asupin-backend/0.1 (+https://github.com/ngnawfal/asupin-be)";

/// Diverse Indonesian food queries so results include restaurants, Padang, seafood, fried rice,
/// noodles, satay, geprek, penyetan, bakso, soto, and warung — not just warteg.
const GMAPS_QUERIES: &[&str] = &[
    "rumah makan",
    "restoran",
    "warung makan",
    "nasi goreng",
    "bakso soto mie ayam",
    "ayam geprek penyetan",
];

/// Removes the cell from the in-flight set when the sync ends, however it ends.
struct InFlight<'a> {
    state: &'a AppState,
    key: String,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if let Ok(mut set) = self.state.syncing.lock() {
            set.remove(&self.key);
        }
    }
}

/// Discovers each configured point once at startup and then daily (a no-op for fresh cells), so
/// a demo area never makes its first visitor wait for the upstream sources.
pub fn spawn_prewarm(state: &AppState) {
    if !state.config.area_sync_enabled || state.config.prewarm_areas.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(24 * 3600));
        loop {
            tick.tick().await;
            for &(lat, lng) in &state.config.prewarm_areas {
                ensure_area(&state, lat, lng, state.config.nearby_default_radius_m).await;
                tracing::info!(lat, lng, "prewarm: area ready");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    });
}

/// Makes sure the area around `(lat, lng)` has been discovered from Google Maps (when sparse)
/// AND enriched with nearby GrabFood merchants (merged into matching Google Maps venues so there
/// are no duplicates, with real photos, menus, and prices).
pub async fn ensure_area(state: &AppState, lat: f64, lng: f64, radius_m: u32) {
    let cfg = &state.config;
    if !cfg.area_sync_enabled || !valid_coordinates(lat, lng) {
        return;
    }

    // 1. Google Maps / OSM base area discovery (gives exact GPS pins & Google Maps links).
    let needs_base = match db::coverage::count_vendors_near(&state.db, lat, lng, radius_m).await {
        Ok(n) => n < cfg.area_sync_min_vendors,
        Err(e) => {
            tracing::warn!(error = %e, "area sync: count failed");
            false
        }
    };
    if needs_base {
        let key = cell_key(lat, lng);
        let fresh = db::coverage::area_is_fresh(&state.db, &key)
            .await
            .unwrap_or(true);
        if !fresh
            && state
                .limiter
                .check("area-sync", MAX_SYNCS_PER_HOUR, Duration::from_secs(3600))
                .is_ok()
        {
            let claimed = state
                .syncing
                .lock()
                .map(|mut s| s.insert(key.clone()))
                .unwrap_or(false);
            if claimed {
                let _guard = InFlight {
                    state,
                    key: key.clone(),
                };
                let result = discover(state, lat, lng).await;
                let (source, ok, found) = match &result {
                    Ok((src, n)) => (*src, true, *n),
                    Err(e) => {
                        tracing::warn!(error = %e, cell = %key, "area sync failed");
                        ("osm", false, 0)
                    }
                };
                let ttl = if ok { FRESH_SECS } else { RETRY_SECS };
                let record = db::coverage::AreaSync {
                    cell_key: &key,
                    lat,
                    lng,
                    source,
                    vendors_found: found as i32,
                    ok,
                    fresh_for_secs: ttl,
                };
                if let Err(e) = db::coverage::mark_area(&state.db, &record).await {
                    tracing::warn!(error = %e, "area sync: could not record result");
                }
            }
        }
    }

    // 2. GrabFood enrichment for this cell (runs even where Google Maps/seed already exist,
    //    merging real photos, ratings, and live menus into matching Google Maps vendors).
    ensure_grab_area(state, lat, lng, radius_m).await;
}

/// Fetches nearby GrabFood merchants for a cell once per 7 days and merges them into matching
/// Google Maps vendors (or resolves their exact GPS coordinates via `grab.nawf.dev`).
async fn ensure_grab_area(state: &AppState, lat: f64, lng: f64, radius_m: u32) {
    let Some(grab) = state.grab.clone() else {
        return;
    };
    let key = format!("grab:{}", cell_key(lat, lng));
    match db::coverage::area_is_fresh(&state.db, &key).await {
        Ok(false) => {}
        Ok(true) => {
            // Cells synced before the extended keywords existed still get widened (own freshness key).
            spawn_grab_extended(
                state,
                lat,
                lng,
                radius_m.clamp(2_000, 5_000),
                Default::default(),
            );
            return;
        }
        Err(e) => return tracing::warn!(error = %e, "grab area sync: freshness check failed"),
    }
    if state
        .limiter
        .check("area-sync", MAX_SYNCS_PER_HOUR, Duration::from_secs(3600))
        .is_err()
    {
        return;
    }
    let claimed = state
        .syncing
        .lock()
        .map(|mut s| s.insert(key.clone()))
        .unwrap_or(false);
    if !claimed {
        return;
    }
    let _guard = InFlight {
        state,
        key: key.clone(),
    };

    let fetch_r = radius_m.clamp(2_000, 5_000);
    let mut seen_ids = std::collections::HashSet::new();
    let result = async {
        let mut all_merchants: Vec<GrabMerchant> = Vec::new();
        // Run two broad GrabFood queries in parallel for strong Indonesian eatery coverage.
        let (r1, r2) = tokio::join!(
            grab.search(lat, lng, "makanan", 0, 24),
            grab.search(lat, lng, "nasi", 0, 20),
        );
        for data in [r1, r2].into_iter().flatten() {
            for m in data.items {
                if seen_ids.insert(m.id.clone()) {
                    all_merchants.push(m);
                }
            }
        }
        let synced = ingest_grab_merchants(state, lat, lng, fetch_r, &all_merchants).await?;
        tracing::info!(
            lat,
            lng,
            grab_found = all_merchants.len(),
            synced,
            "area enriched from GrabFood"
        );
        Ok::<_, anyhow::Error>(synced)
    }
    .await;

    let (ok, found) = match &result {
        Ok(n) => (true, *n),
        Err(e) => {
            tracing::warn!(error = %e, cell = %key, "grab area sync failed");
            (false, 0)
        }
    };
    let record = db::coverage::AreaSync {
        cell_key: &key,
        lat,
        lng,
        source: "grab",
        vendors_found: found as i32,
        ok,
        fresh_for_secs: if ok { QUERY_FRESH_SECS } else { RETRY_SECS },
    };
    if let Err(e) = db::coverage::mark_area(&state.db, &record).await {
        tracing::warn!(error = %e, "grab area sync: could not record result");
    }
    if result.is_ok() {
        spawn_grab_extended(state, lat, lng, fetch_r, seen_ids);
    }
}

/// Widens a cell's GrabFood coverage with more keywords, off the request path. One keyword at a time with a
/// pause between them (GrabFood rate-limits bursts); each batch is stored as soon as it arrives so a stop
/// halfway still keeps what was fetched. Only one extended sync runs at a time, at most
/// `MAX_EXTRA_SYNCS_PER_HOUR` per hour, and a cell is refreshed at most once per week.
fn spawn_grab_extended(
    state: &AppState,
    lat: f64,
    lng: f64,
    fetch_r: u32,
    mut seen_ids: std::collections::HashSet<String>,
) {
    if state.grab.is_none() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let Some(grab) = state.grab.clone() else {
            return;
        };
        let key = format!("grabx:{}", cell_key(lat, lng));
        match db::coverage::area_is_fresh(&state.db, &key).await {
            Ok(false) => {}
            Ok(true) => return,
            Err(e) => {
                return tracing::warn!(error = %e, "grab extended sync: freshness check failed")
            }
        }
        if state
            .limiter
            .check(
                "grab-extra",
                MAX_EXTRA_SYNCS_PER_HOUR,
                Duration::from_secs(3600),
            )
            .is_err()
        {
            return;
        }
        let claimed = state
            .syncing
            .lock()
            .map(|mut s| {
                if s.iter().any(|k| k.starts_with("grabx:")) {
                    false
                } else {
                    s.insert(key.clone())
                }
            })
            .unwrap_or(false);
        if !claimed {
            return;
        }
        let _guard = InFlight {
            state: &state,
            key: key.clone(),
        };

        let mut stored = 0usize;
        let mut completed = true;
        for (n, keyword) in GRAB_EXTRA_QUERIES.iter().enumerate() {
            if n > 0 {
                tokio::time::sleep(GRAB_EXTRA_GAP).await;
            }
            match grab.search(lat, lng, keyword, 0, 24).await {
                Ok(data) => {
                    let fresh: Vec<GrabMerchant> = data
                        .items
                        .into_iter()
                        .filter(|m| seen_ids.insert(m.id.clone()))
                        .collect();
                    match ingest_grab_merchants(&state, lat, lng, fetch_r, &fresh).await {
                        Ok(n) => stored += n,
                        Err(e) => {
                            tracing::warn!(error = %e, keyword, "grab extended sync: ingest failed")
                        }
                    }
                }
                Err(GrabError::Upstream { status, message }) => {
                    tracing::warn!(status, %message, keyword, "grab extended sync stopped by upstream");
                    completed = false;
                    break;
                }
                Err(e) => {
                    tracing::warn!(error = %e, keyword, "grab extended sync: search failed");
                    completed = false;
                    break;
                }
            }
        }
        tracing::info!(lat, lng, stored, completed, "area widened from GrabFood");
        let record = db::coverage::AreaSync {
            cell_key: &key,
            lat,
            lng,
            source: "grab",
            vendors_found: i32::try_from(stored).unwrap_or(i32::MAX),
            ok: completed,
            fresh_for_secs: if completed {
                QUERY_FRESH_SECS
            } else {
                RETRY_SECS
            },
        };
        if let Err(e) = db::coverage::mark_area(&state.db, &record).await {
            tracing::warn!(error = %e, "grab extended sync: could not record result");
        }
    });
}

/// Dynamically fetches places matching a specific user search query (e.g. `"ayam geprek"`,
/// `"bubur ayam"`, `"bebek goreng"`) from `grab.nawf.dev` (Maps + GrabFood) in parallel,
/// merging GrabFood photos & real menu prices into matching Google Maps venues.
pub async fn ensure_query(state: &AppState, lat: f64, lng: f64, radius_m: u32, raw_query: &str) {
    let cfg = &state.config;
    let Some(grab) = state.grab.clone() else {
        return;
    };
    if !cfg.area_sync_enabled || !valid_coordinates(lat, lng) {
        return;
    }
    let q = raw_query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if q.len() < 3 || q.len() > 60 {
        return;
    }
    let key = format!("q:{}:{}", cell_key(lat, lng), q);
    match db::coverage::area_is_fresh(&state.db, &key).await {
        Ok(false) => {}
        Ok(true) => return,
        Err(e) => return tracing::warn!(error = %e, "query sync: freshness check failed"),
    }
    if state
        .limiter
        .check("area-sync", MAX_SYNCS_PER_HOUR, Duration::from_secs(3600))
        .is_err()
    {
        return tracing::warn!("query sync: hourly limit reached, skipping {key}");
    }
    let claimed = state
        .syncing
        .lock()
        .map(|mut s| s.insert(key.clone()))
        .unwrap_or(false);
    if !claimed {
        return;
    }
    let _guard = InFlight {
        state,
        key: key.clone(),
    };

    let fetch_r = radius_m.clamp(1_500, 5_000);
    let result = async {
        let queries = [q.as_str()];
        let (gmaps_res, grab_res) =
            tokio::join!(grab.maps_discover(lat, lng, fetch_r, &queries), async {
                grab.search(lat, lng, &q, 0, 20).await.map(|d| d.items)
            },);
        let places = gmaps_res.unwrap_or_default();
        let added_maps = store_places(state, &places, "google").await?;
        let grab_items = grab_res.unwrap_or_default();
        let added_grab = ingest_grab_merchants(state, lat, lng, fetch_r, &grab_items)
            .await
            .unwrap_or(0);
        tracing::info!(
            lat,
            lng,
            query = %q,
            maps_found = places.len(),
            added_maps,
            grab_found = grab_items.len(),
            added_grab,
            "query discovered dynamically from Google Maps + GrabFood"
        );
        Ok::<_, anyhow::Error>(added_maps + added_grab)
    }
    .await;

    let (ok, found) = match &result {
        Ok(n) => (true, *n),
        Err(e) => {
            tracing::warn!(error = %e, cell = %key, "query sync failed");
            (false, 0)
        }
    };
    let record = db::coverage::AreaSync {
        cell_key: &key,
        lat,
        lng,
        source: "google",
        vendors_found: found as i32,
        ok,
        fresh_for_secs: if ok { QUERY_FRESH_SECS } else { RETRY_SECS },
    };
    if let Err(e) = db::coverage::mark_area(&state.db, &record).await {
        tracing::warn!(error = %e, "query sync: could not record result");
    }
}

fn haversine_m(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let r = 6_371_000.0_f64;
    let dlat = (lat2 - lat1).to_radians();
    let dlng = (lng2 - lng1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlng / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().atan2((1.0 - a).sqrt())
}

fn grab_price_range(dishes: &[GrabDishUpsert]) -> Option<String> {
    let prices: Vec<i64> = dishes
        .iter()
        .filter(|d| d.available && d.price_idr > 0)
        .map(|d| d.price_idr)
        .collect();
    let (&min, &max) = (prices.iter().min()?, prices.iter().max()?);
    if min == max {
        Some(format!("Rp{}", group_thousands(min)))
    } else {
        Some(format!(
            "Rp{}–Rp{}",
            group_thousands(min),
            group_thousands(max)
        ))
    }
}

fn parse_grab_open_hours(hours: Option<&str>) -> Option<Value> {
    let raw = hours?.trim();
    let (open, close) = raw.split_once('-')?;
    let o = open.trim();
    let c = close.trim();
    if o.len() != 5 || c.len() != 5 || !o.contains(':') || !c.contains(':') {
        return None;
    }
    let slot = json!([[o, c]]);
    Some(json!({
        "mon": slot, "tue": slot, "wed": slot, "thu": slot,
        "fri": slot, "sat": slot, "sun": slot
    }))
}

fn build_grab_upsert(
    m: &GrabMerchant,
    lat: f64,
    lng: f64,
    maps_url: Option<String>,
    address_override: Option<String>,
) -> GrabVendorUpsert {
    let cuisine_str = m.cuisine.join(", ");
    let archetype = classify(&m.name, &cuisine_str).unwrap_or(Archetype::Restoran);
    let dishes: Vec<GrabDishUpsert> = m
        .dishes
        .iter()
        .filter(|d| !d.name.trim().is_empty() && d.price_idr > 0)
        .take(8)
        .map(|d| GrabDishUpsert {
            grab_item_id: d.id.clone(),
            name: d.name.clone(),
            price_idr: d.discounted_price_idr.unwrap_or(d.price_idr),
            photo_url: d.photo_url.clone(),
            available: d.available,
        })
        .collect();
    let price_range = grab_price_range(&dishes);
    let category = m.cuisine.first().cloned().filter(|s| !s.is_empty());
    let address = address_override.or_else(|| {
        m.address
            .clone()
            .filter(|a| !a.eq_ignore_ascii_case(&m.name))
    });
    GrabVendorUpsert {
        grab_merchant_id: m.id.clone(),
        name: m.name.clone(),
        chain_name: m.chain_name.clone(),
        vendor_type: archetype.vendor_type().to_string(),
        archetype,
        lat,
        lng,
        maps_url,
        address,
        open_hours: parse_grab_open_hours(m.open_hours.as_deref()),
        photo_url: m.photo_url.clone(),
        rating: m.rating.map(|r| r as f32),
        reviews_count: m.reviews_count.and_then(|c| i32::try_from(c).ok()),
        price_range,
        category,
        dishes,
    }
}

/// Merges GrabFood merchants into existing DB vendors (preserving exact Google Maps pins), and
/// resolves exact GPS coordinates via one batched `grab.nawf.dev` lookup for any
/// unmatched nearby Grab merchants so every stored vendor has an accurate real location.
async fn ingest_grab_merchants(
    state: &AppState,
    user_lat: f64,
    user_lng: f64,
    radius_m: u32,
    merchants: &[GrabMerchant],
) -> anyhow::Result<usize> {
    if merchants.is_empty() {
        return Ok(0);
    }
    let max_km = (f64::from(radius_m) / 1000.0 + 1.5).clamp(2.5, 6.5);
    let nearby_grab: Vec<&GrabMerchant> = merchants
        .iter()
        .filter(|m| !m.id.is_empty() && m.distance_km.is_none_or(|d| d <= max_km))
        .collect();
    if nearby_grab.is_empty() {
        return Ok(0);
    }

    let foods = FoodIndex::load(&state.db).await?;
    let mut synced = 0usize;
    let mut unmatched: Vec<&GrabMerchant> = Vec::new();

    // Pass 1: match against existing Google Maps / manual / OSM vendors in DB (instant, 100% exact GPS!).
    {
        let mut tx = state.db.begin().await?;
        for m in &nearby_grab {
            let expected_m = m.distance_km.map(|km| km * 1000.0);
            let search_r =
                expected_m.map_or(f64::from(radius_m) + 1500.0, |d| (d + 2000.0).min(8000.0));
            if let Some(vid) = find_matching_vendor_for_grab(
                &mut tx,
                &m.id,
                &m.name,
                &m.chain_name,
                user_lat,
                user_lng,
                search_r,
                expected_m,
            )
            .await?
            {
                let up = build_grab_upsert(m, user_lat, user_lng, None, None);
                enrich_vendor_from_grab(&mut tx, vid, &up, &foods).await?;
                synced += 1;
            } else if let (Some(lat), Some(lng)) = (m.lat, m.lng) {
                if valid_coordinates(lat, lng) {
                    let up = build_grab_upsert(m, lat, lng, None, None);
                    upsert_grab_merchant(&mut tx, &up, &foods).await?;
                    synced += 1;
                }
            } else {
                unmatched.push(*m);
            }
        }
        tx.commit().await?;
    }

    // Pass 2: resolve exact Google Maps GPS pins via one batched `grab.nawf.dev /v1/maps/discover`
    // call for the closest unmatched GrabFood merchants (never fabricates fake coordinates!).
    if let Some(grab) = &state.grab {
        unmatched.sort_by(|a, b| {
            a.distance_km
                .unwrap_or(99.0)
                .total_cmp(&b.distance_km.unwrap_or(99.0))
        });
        let to_resolve: Vec<&GrabMerchant> = unmatched.into_iter().take(14).collect();
        if !to_resolve.is_empty() {
            let queries: Vec<String> = to_resolve
                .iter()
                .map(|m| {
                    let base = if !m.chain_name.trim().is_empty() {
                        m.chain_name.trim()
                    } else {
                        m.name.split(" - ").next().unwrap_or(&m.name).trim()
                    };
                    base.to_string()
                })
                .filter(|q| q.len() >= 3)
                .collect();
            let q_refs: Vec<&str> = queries.iter().map(String::as_str).collect();
            if !q_refs.is_empty() {
                if let Ok(resolved_places) = grab
                    .maps_discover(user_lat, user_lng, radius_m.clamp(2_500, 5_000), &q_refs)
                    .await
                {
                    let mut tx = state.db.begin().await?;
                    for m in &to_resolve {
                        let expected_m = m.distance_km.map(|km| km * 1000.0);
                        let matched_place = resolved_places.iter().find(|p| {
                            let d_user = haversine_m(user_lat, user_lng, p.lat, p.lng);
                            let dist_ok = expected_m
                                .is_none_or(|exp| (d_user - exp).abs() <= (exp * 0.65).max(1800.0));
                            dist_ok
                                && (names_match(&m.name, &p.name, 0.0)
                                    || (!m.chain_name.is_empty()
                                        && names_match(&m.chain_name, &p.name, 0.0)))
                        });
                        if let Some(p) = matched_place {
                            let up = build_grab_upsert(
                                m,
                                p.lat,
                                p.lng,
                                p.maps_url.clone(),
                                p.address.clone(),
                            );
                            match upsert_grab_merchant(&mut tx, &up, &foods).await? {
                                GrabUpsertOutcome::Merged { .. }
                                | GrabUpsertOutcome::Inserted { .. } => synced += 1,
                            }
                        }
                    }
                    tx.commit().await?;
                }
            }
        }
    }

    Ok(synced)
}

const GRAB_MENU_CACHE_TTL: Duration = Duration::from_secs(6 * 3600);
const GRAB_MENU_CACHE_MAX: usize = 300;

fn grab_menu_cache() -> &'static Mutex<HashMap<String, (Instant, GrabMenu)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, GrabMenu)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Fetches the full live GrabFood menu for a linked vendor, caches its real dishes & full street
/// address into the database so AI chat & LokaMakan benefit immediately, and returns the menu.
/// Cached in memory per merchant for 6 hours to avoid hammering `grab.nawf.dev` on every click.
pub async fn sync_grab_menu(
    state: &AppState,
    vendor_id: Uuid,
    grab_merchant_id: &str,
    lat: f64,
    lng: f64,
) -> Option<GrabMenu> {
    if let Ok(cache) = grab_menu_cache().lock() {
        if let Some((fetched_at, menu)) = cache.get(grab_merchant_id) {
            if fetched_at.elapsed() < GRAB_MENU_CACHE_TTL {
                return Some(menu.clone());
            }
        }
    }

    let grab = state.grab.as_ref()?;
    let menu = grab
        .menu(grab_merchant_id, lat, lng)
        .await
        .map_err(|e| tracing::warn!(error = %e, grab_merchant_id, "gagal mengambil menu GrabFood"))
        .ok()?;

    // Best-effort sync of full Grab menu dishes + full address into PostgreSQL cache.
    let dishes: Vec<GrabDishUpsert> = menu
        .categories
        .iter()
        .flat_map(|c| c.items.iter())
        .filter(|d| !d.name.trim().is_empty() && d.price_idr > 0)
        .take(24)
        .map(|d| GrabDishUpsert {
            grab_item_id: d.id.clone(),
            name: d.name.clone(),
            price_idr: d.discounted_price_idr.unwrap_or(d.price_idr),
            photo_url: d.photo_url.clone(),
            available: d.available,
        })
        .collect();
    if !dishes.is_empty() {
        let cuisine_str = menu.cuisine.join(", ");
        let archetype = classify(&menu.name, &cuisine_str).unwrap_or(Archetype::Restoran);
        let up = GrabVendorUpsert {
            grab_merchant_id: menu.merchant_id.clone(),
            name: menu.name.clone(),
            chain_name: menu.name.clone(),
            vendor_type: archetype.vendor_type().to_string(),
            archetype,
            lat,
            lng,
            maps_url: None,
            address: menu.address.clone(),
            open_hours: None,
            photo_url: menu.photo_url.clone(),
            rating: menu.rating.map(|r| r as f32),
            reviews_count: menu.reviews_count.and_then(|c| i32::try_from(c).ok()),
            price_range: grab_price_range(&dishes),
            category: menu.cuisine.first().cloned(),
            dishes,
        };
        if let Ok(foods) = FoodIndex::load(&state.db).await {
            if let Ok(mut tx) = state.db.begin().await {
                if enrich_vendor_from_grab(&mut tx, vendor_id, &up, &foods)
                    .await
                    .is_ok()
                {
                    let _ = tx.commit().await;
                }
            }
        }
    }

    if let Ok(mut cache) = grab_menu_cache().lock() {
        if cache.len() >= GRAB_MENU_CACHE_MAX {
            cache.retain(|_, (ts, _)| ts.elapsed() < GRAB_MENU_CACHE_TTL);
            if cache.len() >= GRAB_MENU_CACHE_MAX {
                cache.clear();
            }
        }
        cache.insert(grab_merchant_id.to_owned(), (Instant::now(), menu.clone()));
    }

    Some(menu)
}

async fn store_places(state: &AppState, places: &[Place], source: &str) -> anyhow::Result<usize> {
    if places.is_empty() {
        return Ok(0);
    }
    let mut tx = state.db.begin().await?;
    let foods = db::coverage::FoodIndex::load(&mut *tx).await?;
    let mut added = 0;
    for p in places {
        if let db::coverage::Imported::New { menus } =
            db::coverage::import_place(&mut tx, p, source, &foods).await?
        {
            if menus > 0 {
                added += 1;
            }
        }
    }
    tx.commit().await?;
    Ok(added)
}

/// Fetches, filters and stores places; returns `(source, new_vendors_added)`.
async fn discover(state: &AppState, lat: f64, lng: f64) -> anyhow::Result<(&'static str, usize)> {
    let (source, places) = if let Some(grab) = &state.grab {
        match grab
            .maps_discover(lat, lng, FETCH_RADIUS_M, GMAPS_QUERIES)
            .await
        {
            Ok(p) if !p.is_empty() => ("google", p),
            Ok(_) => {
                tracing::info!(
                    lat,
                    lng,
                    "grab.nawf.dev maps discovery returned 0 places, falling back to OSM"
                );
                ("osm", fetch_osm(state, lat, lng).await?)
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    lat,
                    lng,
                    "grab.nawf.dev maps discovery failed, falling back to OSM"
                );
                ("osm", fetch_osm(state, lat, lng).await?)
            }
        }
    } else {
        ("osm", fetch_osm(state, lat, lng).await?)
    };

    let added = store_places(state, &places, source).await?;
    tracing::info!(
        lat,
        lng,
        source,
        found = places.len(),
        added,
        "area discovered on demand"
    );
    Ok((source, added))
}

/// Tries each configured Overpass mirror in order; a mirror that errors or answers with something
/// other than the expected JSON (public instances return HTML when overloaded) is skipped.
async fn fetch_osm(state: &AppState, lat: f64, lng: f64) -> anyhow::Result<Vec<Place>> {
    let query = overpass_query(lat, lng, FETCH_RADIUS_M);
    let mut last_err = anyhow::anyhow!("no Overpass URL configured");
    for url in state
        .config
        .overpass_url
        .split(',')
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        let attempt = async {
            let resp = state
                .http
                .post(url)
                .header(reqwest::header::USER_AGENT, USER_AGENT)
                .timeout(FETCH_TIMEOUT)
                .form(&[("data", query.as_str())])
                .send()
                .await?
                .error_for_status()?;
            let json: Value = resp.json().await?;
            anyhow::ensure!(
                json.get("elements").is_some(),
                "unexpected Overpass response"
            );
            Ok::<_, anyhow::Error>(parse_overpass(&json))
        };
        match attempt.await {
            Ok(places) => return Ok(places),
            Err(e) => {
                tracing::warn!(%url, error = %e, "overpass mirror failed");
                last_err = e;
            }
        }
    }
    Err(last_err)
}
