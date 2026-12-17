//! Idempotent demo-data seeder: runs migrations, upserts the CSVs in `seed/`, and creates a demo user.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, Context, Result};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Asia::Jakarta;
use clap::Parser;
use domain::nutrition::{age_on, compute_targets, Activity, BodyInput, Gender, Goal};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool, Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

/// Fixed namespace for deterministic (UUID v5) ids.
const NAMESPACE: Uuid = Uuid::from_u128(0x6173_7570_696e_5365_6564_4461_7461_0001);

const DEMO_EMAIL: &str = "demo@asupin.id";
const DEMO_PASSWORD: &str = "demo12345";

const VENDOR_TYPES: [&str; 5] = ["warteg", "penyetan", "warung_makan", "katering", "lainnya"];
const SLOTS: [&str; 3] = ["Pagi", "Siang", "Malam"];
const GOALS: [&str; 3] = ["cutting", "maintain", "bulking"];
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

#[derive(Parser)]
#[command(about = "Seed Asupin demo data (idempotent)")]
struct Args {
    /// Directory containing the seed CSV files.
    #[arg(long, default_value = "seed")]
    dir: PathBuf,
    /// Postgres URL; falls back to $DATABASE_URL (also read from .env).
    #[arg(long, env = "DATABASE_URL")]
    database_url: String,
    /// Only (re)seed the food table: `food_items.csv`, `scan_dishes.csv` and the scan labels of
    /// `tkpi_dish_labels.csv`. Leaves vendors, menus, tips and the demo account alone; use this
    /// on a live database.
    #[arg(long)]
    only_foods: bool,
    /// Only (re)seed `recipes.csv` (upsert by title). Leaves everything else alone; use this on a
    /// live database.
    #[arg(long, conflicts_with = "only_foods")]
    only_recipes: bool,
}

#[derive(Deserialize)]
struct DishLabelRow {
    name: String,
    yolo_label: String,
}

#[derive(Deserialize)]
struct FoodRow {
    name: String,
    tkpi_code: Option<String>,
    yolo_label: Option<String>,
    default_portion_g: f64,
    kcal_per_100g: f64,
    protein_per_100g: f64,
    carbs_per_100g: f64,
    fat_per_100g: f64,
    tags: Option<String>,
}

#[derive(Deserialize)]
struct VendorRow {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    lat: f64,
    lng: f64,
    address: Option<String>,
    open_from: String,
    open_to: String,
    verified: bool,
}

#[derive(Deserialize)]
struct MenuRow {
    vendor_name: String,
    name: String,
    price_idr: i64,
    available: bool,
}

#[derive(Deserialize)]
struct ComponentRow {
    vendor_name: String,
    menu_name: String,
    food_item_name: String,
    grams: f64,
}

#[derive(Deserialize)]
struct ManualMenuRow {
    vendor_name: String,
    name: String,
    price_idr: i64,
    calories: i32,
    protein_g: f64,
    carbs_g: f64,
    fat_g: f64,
}

#[derive(Deserialize)]
struct RecipeRow {
    title: String,
    cost_idr: i64,
    calories: i32,
    protein_g: f64,
    carbs_g: f64,
    fat_g: f64,
    needs_rice_cooker: bool,
    suitable_slots: String,
    tags: Option<String>,
    steps: String,
}

#[derive(Deserialize)]
struct TipRow {
    category: String,
    title: String,
    body_md: String,
    read_seconds: i32,
    relevant_conditions: Option<String>,
    relevant_goals: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct Nutrition {
    kcal: f64,
    protein: f64,
    carbs: f64,
    fat: f64,
}

struct SeededMenu {
    id: Uuid,
    vendor: String,
    name: String,
    price: i64,
    calories: i32,
    protein: f64,
    carbs: f64,
    fat: f64,
}

fn det_id(kind: &str, key: &str) -> Uuid {
    Uuid::new_v5(
        &NAMESPACE,
        format!("{kind}:{}", key.to_lowercase()).as_bytes(),
    )
}

fn read_csv<T: DeserializeOwned>(dir: &Path, file: &str) -> Result<Vec<T>> {
    let path = dir.join(file);
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(&path)
        .with_context(|| format!("membuka {}", path.display()))?;
    rdr.deserialize()
        .enumerate()
        .map(|(i, r)| r.with_context(|| format!("{file}: baris data {}", i + 1)))
        .collect()
}

fn split_list(s: &Option<String>) -> Vec<String> {
    s.as_deref()
        .unwrap_or("")
        .split(';')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

fn check_all(what: &str, owner: &str, values: &[String], allowed: &HashSet<String>) -> Result<()> {
    for v in values {
        if !allowed.contains(v) {
            bail!("{what} '{v}' tidak dikenal (di '{owner}')");
        }
    }
    Ok(())
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

async fn codes(pool: &PgPool, table: &str) -> Result<HashSet<String>> {
    let rows: Vec<String> = sqlx::query_scalar(&format!("SELECT code FROM {table}"))
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();

    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&args.database_url)
        .await
        .context("koneksi database")?;
    sqlx::migrate!("../../migrations")
        .run(&pool)
        .await
        .context("menjalankan migrasi")?;

    let tag_codes = codes(&pool, "food_tags").await?;
    let condition_codes = codes(&pool, "medical_conditions").await?;
    let goal_codes: HashSet<String> = GOALS.iter().map(|s| s.to_string()).collect();

    let mut foods: Vec<FoodRow> = read_csv(&args.dir, "food_items.csv")?;
    // Scan vocabulary: TKPI plated dishes get a label, curated dishes are extra rows.
    if args.dir.join("tkpi_dish_labels.csv").exists() {
        let labels: HashMap<String, String> =
            read_csv::<DishLabelRow>(&args.dir, "tkpi_dish_labels.csv")?
                .into_iter()
                .map(|r| (r.name.to_lowercase(), r.yolo_label))
                .collect();
        for f in foods
            .iter_mut()
            .filter(|f| f.yolo_label.as_deref().is_none_or(str::is_empty))
        {
            if let Some(l) = labels.get(&f.name.to_lowercase()) {
                f.yolo_label = Some(l.clone());
            }
        }
    }
    if args.dir.join("scan_dishes.csv").exists() {
        foods.extend(read_csv::<FoodRow>(&args.dir, "scan_dishes.csv")?);
    }
    let labels: Vec<&str> = foods
        .iter()
        .filter_map(|f| f.yolo_label.as_deref())
        .filter(|l| !l.is_empty())
        .collect();
    let distinct: HashSet<&str> = labels.iter().copied().collect();
    if distinct.len() != labels.len() {
        bail!("yolo_label ganda di food_items.csv / scan_dishes.csv");
    }
    let vendors: Vec<VendorRow> = read_csv(&args.dir, "vendors.csv")?;
    let menus: Vec<MenuRow> = read_csv(&args.dir, "menus.csv")?;
    let components: Vec<ComponentRow> = read_csv(&args.dir, "menu_components.csv")?;
    let manual: Vec<ManualMenuRow> = if args.dir.join("menus_manual.csv").exists() {
        read_csv(&args.dir, "menus_manual.csv")?
    } else {
        Vec::new()
    };
    let recipes: Vec<RecipeRow> = read_csv(&args.dir, "recipes.csv")?;
    let tips: Vec<TipRow> = read_csv(&args.dir, "tips.csv")?;

    if args.only_recipes {
        let mut tx = pool.begin().await?;
        seed_recipes(&mut tx, &recipes, &tag_codes).await?;
        tx.commit().await?;
        println!("Seeder (--only-recipes): {} resep", recipes.len());
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    let food_map = seed_food_items(&mut tx, &foods, &tag_codes).await?;
    if args.only_foods {
        tx.commit().await?;
        println!(
            "Seeder (--only-foods): {} makanan, {} berlabel scan",
            foods.len(),
            labels.len()
        );
        return Ok(());
    }
    let vendor_map = seed_vendors(&mut tx, &vendors).await?;
    let seeded = seed_menus(
        &mut tx,
        &menus,
        &components,
        &manual,
        &food_map,
        &vendor_map,
    )
    .await?;
    seed_recipes(&mut tx, &recipes, &tag_codes).await?;
    seed_tips(&mut tx, &tips, &condition_codes, &goal_codes).await?;
    let demo_logs = seed_demo_user(&mut tx, &seeded).await?;
    tx.commit().await?;

    println!("Seeder selesai (idempoten). Baris di CSV: food_items={}, vendors={}, menus={} (+{} manual), komponen={}, recipes={}, tips={}, demo food_logs={}",
        foods.len(), vendors.len(), menus.len(), manual.len(), components.len(), recipes.len(), tips.len(), demo_logs);
    for table in [
        "food_items",
        "food_item_tags",
        "vendors",
        "menus",
        "menu_components",
        "recipes",
        "recipe_tags",
        "tips",
        "users",
        "food_logs",
    ] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&pool)
            .await?;
        println!("  {table:<16} {n}");
    }
    println!("Akun demo: {DEMO_EMAIL} / {DEMO_PASSWORD}");
    Ok(())
}

async fn seed_food_items(
    tx: &mut Tx<'_>,
    rows: &[FoodRow],
    tag_codes: &HashSet<String>,
) -> Result<HashMap<String, (Uuid, Nutrition)>> {
    let mut map = HashMap::new();
    for r in rows {
        let tags = split_list(&r.tags);
        check_all("tag", &r.name, &tags, tag_codes)?;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO food_items (id, name, tkpi_code, yolo_label, default_portion_g, kcal_per_100g, protein_per_100g, carbs_per_100g, fat_per_100g)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
             ON CONFLICT (lower(name)) DO UPDATE SET
               name = EXCLUDED.name, tkpi_code = EXCLUDED.tkpi_code, yolo_label = EXCLUDED.yolo_label,
               default_portion_g = EXCLUDED.default_portion_g, kcal_per_100g = EXCLUDED.kcal_per_100g,
               protein_per_100g = EXCLUDED.protein_per_100g, carbs_per_100g = EXCLUDED.carbs_per_100g,
               fat_per_100g = EXCLUDED.fat_per_100g
             RETURNING id",
        )
        .bind(det_id("food", &r.name))
        .bind(&r.name)
        .bind(&r.tkpi_code)
        .bind(&r.yolo_label)
        .bind(r.default_portion_g as f32)
        .bind(r.kcal_per_100g as f32)
        .bind(r.protein_per_100g as f32)
        .bind(r.carbs_per_100g as f32)
        .bind(r.fat_per_100g as f32)
        .fetch_one(&mut **tx)
        .await
        .with_context(|| format!("food_items: {}", r.name))?;
        sqlx::query("DELETE FROM food_item_tags WHERE food_item_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "INSERT INTO food_item_tags (food_item_id, tag_code) SELECT $1, unnest($2::text[])",
        )
        .bind(id)
        .bind(&tags)
        .execute(&mut **tx)
        .await?;
        let n = Nutrition {
            kcal: r.kcal_per_100g,
            protein: r.protein_per_100g,
            carbs: r.carbs_per_100g,
            fat: r.fat_per_100g,
        };
        if map.insert(r.name.to_lowercase(), (id, n)).is_some() {
            bail!("food_items.csv: nama ganda '{}'", r.name);
        }
    }
    Ok(map)
}

fn parse_hhmm(s: &str, vendor: &str) -> Result<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M")
        .with_context(|| format!("jam '{s}' tidak valid (vendor '{vendor}')"))
}

async fn seed_vendors(tx: &mut Tx<'_>, rows: &[VendorRow]) -> Result<HashMap<String, Uuid>> {
    let mut map = HashMap::new();
    for r in rows {
        if !VENDOR_TYPES.contains(&r.kind.as_str()) {
            bail!("vendor '{}': type '{}' tidak dikenal", r.name, r.kind);
        }
        if !(-90.0..=90.0).contains(&r.lat) || !(-180.0..=180.0).contains(&r.lng) {
            bail!("vendor '{}': koordinat di luar rentang", r.name);
        }
        parse_hhmm(&r.open_from, &r.name)?;
        parse_hhmm(&r.open_to, &r.name)?;
        let slot = json!([[r.open_from, r.open_to]]);
        let hours: serde_json::Map<String, serde_json::Value> =
            DAYS.iter().map(|d| (d.to_string(), slot.clone())).collect();
        let id = det_id("vendor", &r.name);
        sqlx::query(
            "INSERT INTO vendors (id, name, type, location, address, open_hours, verified)
             VALUES ($1, $2, $3::text::vendor_type, ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography, $6, $7, $8)
             ON CONFLICT (id) DO UPDATE SET
               name = EXCLUDED.name, type = EXCLUDED.type, location = EXCLUDED.location,
               address = EXCLUDED.address, open_hours = EXCLUDED.open_hours, verified = EXCLUDED.verified",
        )
        .bind(id)
        .bind(&r.name)
        .bind(&r.kind)
        .bind(r.lng)
        .bind(r.lat)
        .bind(&r.address)
        .bind(serde_json::Value::Object(hours))
        .bind(r.verified)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("vendors: {}", r.name))?;
        if map.insert(r.name.to_lowercase(), id).is_some() {
            bail!("vendors.csv: nama ganda '{}'", r.name);
        }
    }
    Ok(map)
}

#[allow(clippy::too_many_arguments)]
async fn upsert_menu(
    tx: &mut Tx<'_>,
    id: Uuid,
    vendor_id: Uuid,
    name: &str,
    price: i64,
    available: bool,
    n: (i32, f64, f64, f64),
) -> Result<()> {
    sqlx::query(
        "INSERT INTO menus (id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g, is_available)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT (id) DO UPDATE SET
           vendor_id = EXCLUDED.vendor_id, name = EXCLUDED.name, price_idr = EXCLUDED.price_idr,
           calories = EXCLUDED.calories, protein_g = EXCLUDED.protein_g, carbs_g = EXCLUDED.carbs_g,
           fat_g = EXCLUDED.fat_g, is_available = EXCLUDED.is_available, updated_at = now()",
    )
    .bind(id)
    .bind(vendor_id)
    .bind(name)
    .bind(price)
    .bind(n.0)
    .bind(n.1 as f32)
    .bind(n.2 as f32)
    .bind(n.3 as f32)
    .bind(available)
    .execute(&mut **tx)
    .await
    .with_context(|| format!("menus: {name}"))?;
    Ok(())
}

async fn seed_menus(
    tx: &mut Tx<'_>,
    menus: &[MenuRow],
    components: &[ComponentRow],
    manual: &[ManualMenuRow],
    foods: &HashMap<String, (Uuid, Nutrition)>,
    vendors: &HashMap<String, Uuid>,
) -> Result<Vec<SeededMenu>> {
    let menu_key = |v: &str, m: &str| format!("{}|{}", v.to_lowercase(), m.to_lowercase());
    let vendor_id = |v: &str| {
        vendors
            .get(&v.to_lowercase())
            .copied()
            .ok_or_else(|| anyhow!("vendor '{v}' tidak ada di vendors.csv"))
    };

    let mut by_menu: HashMap<String, Vec<&ComponentRow>> = HashMap::new();
    for c in components {
        by_menu
            .entry(menu_key(&c.vendor_name, &c.menu_name))
            .or_default()
            .push(c);
    }
    let known: HashSet<String> = menus
        .iter()
        .map(|m| menu_key(&m.vendor_name, &m.name))
        .collect();
    if let Some(k) = by_menu.keys().find(|k| !known.contains(*k)) {
        bail!("menu_components.csv: menu '{k}' tidak ada di menus.csv");
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for m in menus {
        let key = menu_key(&m.vendor_name, &m.name);
        if !seen.insert(key.clone()) {
            bail!("menus.csv: menu ganda '{key}'");
        }
        let vid = vendor_id(&m.vendor_name)?;
        let comps = by_menu.get(&key).filter(|c| !c.is_empty()).ok_or_else(|| {
            anyhow!("menu '{key}' tidak punya komponen (pindahkan ke menus_manual.csv)")
        })?;
        let id = det_id("menu", &key);
        let mut total = Nutrition::default();
        let mut used = HashSet::new();
        let mut rows = Vec::new();
        for c in comps {
            let (fid, f) = foods.get(&c.food_item_name.to_lowercase()).ok_or_else(|| {
                anyhow!(
                    "menu '{key}': food_item '{}' tidak dikenal",
                    c.food_item_name
                )
            })?;
            if !used.insert(*fid) {
                bail!("menu '{key}': komponen '{}' duplikat", c.food_item_name);
            }
            let k = c.grams / 100.0;
            total.kcal += f.kcal * k;
            total.protein += f.protein * k;
            total.carbs += f.carbs * k;
            total.fat += f.fat * k;
            rows.push((*fid, c.grams));
        }
        let calories = total.kcal.round() as i32;
        let (p, cb, ft) = (
            round1(total.protein),
            round1(total.carbs),
            round1(total.fat),
        );
        upsert_menu(
            tx,
            id,
            vid,
            &m.name,
            m.price_idr,
            m.available,
            (calories, p, cb, ft),
        )
        .await?;
        sqlx::query("DELETE FROM menu_components WHERE menu_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        for (fid, grams) in rows {
            sqlx::query(
                "INSERT INTO menu_components (menu_id, food_item_id, grams) VALUES ($1,$2,$3)",
            )
            .bind(id)
            .bind(fid)
            .bind(grams as f32)
            .execute(&mut **tx)
            .await?;
        }
        out.push(SeededMenu {
            id,
            vendor: m.vendor_name.clone(),
            name: m.name.clone(),
            price: m.price_idr,
            calories,
            protein: p,
            carbs: cb,
            fat: ft,
        });
    }

    for m in manual {
        let key = menu_key(&m.vendor_name, &m.name);
        if !seen.insert(key.clone()) {
            bail!("menus_manual.csv: menu '{key}' sudah ada di menus.csv");
        }
        let id = det_id("menu", &key);
        upsert_menu(
            tx,
            id,
            vendor_id(&m.vendor_name)?,
            &m.name,
            m.price_idr,
            true,
            (m.calories, m.protein_g, m.carbs_g, m.fat_g),
        )
        .await?;
        // Manual menus are "unverified": no components.
        sqlx::query("DELETE FROM menu_components WHERE menu_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(out)
}

async fn seed_recipes(
    tx: &mut Tx<'_>,
    rows: &[RecipeRow],
    tag_codes: &HashSet<String>,
) -> Result<()> {
    let slot_codes: HashSet<String> = SLOTS.iter().map(|s| s.to_string()).collect();
    for r in rows {
        let tags = split_list(&r.tags);
        check_all("tag", &r.title, &tags, tag_codes)?;
        let slots = split_list(&Some(r.suitable_slots.clone()));
        if slots.is_empty() {
            bail!("recipe '{}': suitable_slots kosong", r.title);
        }
        check_all("slot", &r.title, &slots, &slot_codes)?;
        let steps: Vec<&str> = r
            .steps
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let id = det_id("recipe", &r.title);
        sqlx::query(
            "INSERT INTO recipes (id, title, cost_idr, calories, protein_g, carbs_g, fat_g, needs_rice_cooker, suitable_slots, steps)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
             ON CONFLICT (id) DO UPDATE SET
               title = EXCLUDED.title, cost_idr = EXCLUDED.cost_idr, calories = EXCLUDED.calories,
               protein_g = EXCLUDED.protein_g, carbs_g = EXCLUDED.carbs_g, fat_g = EXCLUDED.fat_g,
               needs_rice_cooker = EXCLUDED.needs_rice_cooker, suitable_slots = EXCLUDED.suitable_slots,
               steps = EXCLUDED.steps",
        )
        .bind(id)
        .bind(&r.title)
        .bind(r.cost_idr)
        .bind(r.calories)
        .bind(r.protein_g as f32)
        .bind(r.carbs_g as f32)
        .bind(r.fat_g as f32)
        .bind(r.needs_rice_cooker)
        .bind(&slots)
        .bind(json!(steps))
        .execute(&mut **tx)
        .await
        .with_context(|| format!("recipes: {}", r.title))?;
        sqlx::query("DELETE FROM recipe_tags WHERE recipe_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("INSERT INTO recipe_tags (recipe_id, tag_code) SELECT $1, unnest($2::text[])")
            .bind(id)
            .bind(&tags)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn seed_tips(
    tx: &mut Tx<'_>,
    rows: &[TipRow],
    conditions: &HashSet<String>,
    goals: &HashSet<String>,
) -> Result<()> {
    for r in rows {
        let rc = split_list(&r.relevant_conditions);
        let rg = split_list(&r.relevant_goals);
        check_all("condition", &r.title, &rc, conditions)?;
        check_all("goal", &r.title, &rg, goals)?;
        sqlx::query(
            "INSERT INTO tips (id, category, title, body_md, read_seconds, relevant_conditions, relevant_goals)
             VALUES ($1,$2,$3,$4,$5,$6,$7)
             ON CONFLICT (title) DO UPDATE SET
               category = EXCLUDED.category, body_md = EXCLUDED.body_md, read_seconds = EXCLUDED.read_seconds,
               relevant_conditions = EXCLUDED.relevant_conditions, relevant_goals = EXCLUDED.relevant_goals",
        )
        .bind(det_id("tip", &r.title))
        .bind(&r.category)
        .bind(&r.title)
        .bind(&r.body_md)
        .bind(r.read_seconds)
        .bind(&rc)
        .bind(&rg)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("tips: {}", r.title))?;
    }
    Ok(())
}

struct DemoLog<'a> {
    time: &'a str,
    source: &'a str,
    menu: Option<(&'a str, &'a str)>,
    manual: (&'a str, i64, i32, f64, f64, f64),
}

async fn seed_demo_user(tx: &mut Tx<'_>, menus: &[SeededMenu]) -> Result<usize> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1)")
            .bind(DEMO_EMAIL)
            .fetch_optional(&mut **tx)
            .await?;
    let uid = existing.unwrap_or_else(|| det_id("user", DEMO_EMAIL));

    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(DEMO_PASSWORD.as_bytes(), &salt)
        .map_err(|e| anyhow!("argon2: {e}"))?
        .to_string();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash, display_name) VALUES ($1,$2,$3,'Akun Demo')
         ON CONFLICT (id) DO UPDATE SET display_name = EXCLUDED.display_name,
           password_hash = COALESCE(users.password_hash, EXCLUDED.password_hash)",
    )
    .bind(uid)
    .bind(DEMO_EMAIL)
    .bind(&hash)
    .execute(&mut **tx)
    .await
    .context("users")?;

    let today = Utc::now().with_timezone(&Jakarta).date_naive();
    let birth = NaiveDate::from_ymd_opt(2004, 5, 10).expect("valid date");
    let age = age_on(birth, today);
    let (height, weight, budget) = (170.0_f64, 65.0_f64, 30_000_i64);
    let (gender, activity, goal) = (Gender::Male, Activity::Light, Goal::Maintain);
    let t = compute_targets(&BodyInput {
        height_cm: height,
        weight_kg: weight,
        age,
        gender,
        activity,
        goal,
    });
    sqlx::query(
        "INSERT INTO nutri_profiles (user_id, height_cm, weight_kg, birth_date, gender, activity_level, goal, daily_budget_idr,
           computed_age, bmr_kcal, tdee_kcal, target_kcal, target_carbs_g, target_protein_g, target_fat_g)
         VALUES ($1,$2,$3,$4,$5::text::gender,$6::text::activity_level,$7::text::goal,$8,$9,$10,$11,$12,$13,$14,$15)
         ON CONFLICT (user_id) DO UPDATE SET
           height_cm = EXCLUDED.height_cm, weight_kg = EXCLUDED.weight_kg, birth_date = EXCLUDED.birth_date,
           gender = EXCLUDED.gender, activity_level = EXCLUDED.activity_level, goal = EXCLUDED.goal,
           daily_budget_idr = EXCLUDED.daily_budget_idr, computed_age = EXCLUDED.computed_age,
           bmr_kcal = EXCLUDED.bmr_kcal, tdee_kcal = EXCLUDED.tdee_kcal, target_kcal = EXCLUDED.target_kcal,
           target_carbs_g = EXCLUDED.target_carbs_g, target_protein_g = EXCLUDED.target_protein_g,
           target_fat_g = EXCLUDED.target_fat_g, updated_at = now()",
    )
    .bind(uid)
    .bind(height as f32)
    .bind(weight as f32)
    .bind(birth)
    .bind(gender.as_str())
    .bind(activity.as_str())
    .bind(goal.as_str())
    .bind(budget)
    .bind(i16::from(age))
    .bind(t.bmr.round() as i32)
    .bind(t.tdee.round() as i32)
    .bind(t.target_kcal.round() as i32)
    .bind(t.carbs_g.round() as i32)
    .bind(t.protein_g.round() as i32)
    .bind(t.fat_g.round() as i32)
    .execute(&mut **tx)
    .await
    .context("nutri_profiles")?;

    sqlx::query("DELETE FROM user_conditions WHERE user_id = $1")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO user_conditions (user_id, condition_code) VALUES ($1, 'gerd')")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM user_allergies WHERE user_id = $1")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO user_allergies (user_id, allergen_code) VALUES ($1, 'peanut')")
        .bind(uid)
        .execute(&mut **tx)
        .await?;

    let logs = [
        DemoLog {
            time: "07:30",
            source: "manual",
            menu: None,
            manual: (
                "Pisang + Telur Rebus + Teh Tawar",
                5000,
                350,
                15.0,
                53.0,
                11.0,
            ),
        },
        DemoLog {
            time: "10:00",
            source: "manual",
            menu: None,
            manual: ("Pisang", 2000, 99, 1.2, 25.8, 0.2),
        },
        DemoLog {
            time: "12:30",
            source: "menu",
            menu: Some(("Warteg Bahari Mas", "Nasi Ayam Goreng + Sayur")),
            manual: ("", 0, 0, 0.0, 0.0, 0.0),
        },
        DemoLog {
            time: "15:30",
            source: "manual",
            menu: None,
            manual: ("Gorengan 2 pcs", 3000, 260, 4.0, 28.0, 15.0),
        },
        DemoLog {
            time: "19:00",
            source: "menu",
            menu: Some(("Katering Dapur Ibu Rini", "Paket Katering Ayam Bakar")),
            manual: ("", 0, 0, 0.0, 0.0, 0.0),
        },
    ];
    for (i, l) in logs.iter().enumerate() {
        let (menu_id, title, price, cal, p, c, f) = match l.menu {
            Some((v, n)) => {
                let m = menus
                    .iter()
                    .find(|m| m.vendor.eq_ignore_ascii_case(v) && m.name.eq_ignore_ascii_case(n))
                    .ok_or_else(|| anyhow!("demo log: menu '{v} / {n}' tidak ada"))?;
                (
                    Some(m.id),
                    m.name.clone(),
                    m.price,
                    m.calories,
                    m.protein,
                    m.carbs,
                    m.fat,
                )
            }
            None => {
                let (t, pr, cal, p, c, f) = l.manual;
                (None, t.to_string(), pr, cal, p, c, f)
            }
        };
        let at = NaiveTime::parse_from_str(l.time, "%H:%M")?;
        let eaten_at: DateTime<Utc> = Jakarta
            .from_local_datetime(&today.and_time(at))
            .single()
            .ok_or_else(|| anyhow!("waktu ambigu"))?
            .with_timezone(&Utc);
        sqlx::query(
            "INSERT INTO food_logs (id, user_id, eaten_at, local_date, source, menu_id, title, price_idr, calories, protein_g, carbs_g, fat_g)
             VALUES ($1,$2,$3,$4,$5::text::log_source,$6,$7,$8,$9,$10,$11,$12)
             ON CONFLICT (id) DO UPDATE SET
               eaten_at = EXCLUDED.eaten_at, source = EXCLUDED.source, menu_id = EXCLUDED.menu_id, title = EXCLUDED.title,
               price_idr = EXCLUDED.price_idr, calories = EXCLUDED.calories, protein_g = EXCLUDED.protein_g,
               carbs_g = EXCLUDED.carbs_g, fat_g = EXCLUDED.fat_g",
        )
        .bind(det_id("log", &format!("{uid}|{today}|{i}")))
        .bind(uid)
        .bind(eaten_at)
        .bind(today)
        .bind(l.source)
        .bind(menu_id)
        .bind(title)
        .bind(price)
        .bind(cal)
        .bind(p as f32)
        .bind(c as f32)
        .bind(f as f32)
        .execute(&mut **tx)
        .await
        .context("food_logs")?;
    }
    Ok(logs.len())
}
