//! Read/write queries for the admin panel. Every write is paired with an [`audit`] row by the API.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool};
use uuid::Uuid;

/// Guest accounts are created with this email domain (see `POST /auth/guest`).
pub const GUEST_EMAIL_SUFFIX: &str = "@guest.asupin.id";

/// "Active" = wrote a food log, mood check-in, chat message or recommendation request.
const ACTIVITY_UNION: &str = "
    SELECT user_id, created_at FROM food_logs
    UNION ALL SELECT user_id, created_at FROM mood_checkins
    UNION ALL SELECT user_id, created_at FROM ai_chat_messages WHERE role = 'user'
    UNION ALL SELECT user_id, created_at FROM recommendation_requests";

#[derive(Debug, FromRow)]
pub struct UserCounts {
    pub total: i64,
    pub registered: i64,
    pub guests: i64,
    pub admins: i64,
    pub new_7d: i64,
    pub active_7d: i64,
}

#[derive(Debug, FromRow)]
pub struct ActivityCounts {
    pub food_logs_today: i64,
    pub food_logs_7d: i64,
    pub mood_checkins_7d: i64,
    pub chat_messages_7d: i64,
    pub recommendations_7d: i64,
    pub scans_7d: i64,
    pub push_subscriptions: i64,
}

#[derive(Debug, FromRow)]
pub struct DataCounts {
    pub vendors: i64,
    pub vendors_verified: i64,
    pub menus: i64,
    pub menus_estimate: i64,
    pub tips: i64,
    pub guard_rules: i64,
    pub areas_synced: i64,
}

#[derive(Debug, FromRow)]
pub struct DailyRow {
    pub date: NaiveDate,
    pub signups: i64,
    pub active_users: i64,
    pub food_logs: i64,
}

pub async fn user_counts(db: &PgPool) -> Result<UserCounts, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT count(*) AS total,
                count(*) FILTER (WHERE email NOT LIKE '%{GUEST_EMAIL_SUFFIX}') AS registered,
                count(*) FILTER (WHERE email LIKE '%{GUEST_EMAIL_SUFFIX}') AS guests,
                count(*) FILTER (WHERE role = 'admin') AS admins,
                count(*) FILTER (WHERE created_at > now() - interval '7 days') AS new_7d,
                (SELECT count(DISTINCT user_id) FROM ({ACTIVITY_UNION}) a
                  WHERE a.created_at > now() - interval '7 days') AS active_7d
         FROM users"
    ))
    .fetch_one(db)
    .await
}

pub async fn activity_counts(db: &PgPool, tz: &str) -> Result<ActivityCounts, sqlx::Error> {
    sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM food_logs WHERE local_date = (now() AT TIME ZONE $1)::date) AS food_logs_today,
           (SELECT count(*) FROM food_logs WHERE created_at > now() - interval '7 days') AS food_logs_7d,
           (SELECT count(*) FROM mood_checkins WHERE created_at > now() - interval '7 days') AS mood_checkins_7d,
           (SELECT count(*) FROM ai_chat_messages WHERE role = 'user' AND created_at > now() - interval '7 days') AS chat_messages_7d,
           (SELECT count(*) FROM recommendation_requests WHERE created_at > now() - interval '7 days') AS recommendations_7d,
           (SELECT count(*) FROM food_scans WHERE created_at > now() - interval '7 days') AS scans_7d,
           (SELECT count(*) FROM push_subscriptions) AS push_subscriptions",
    )
    .bind(tz)
    .fetch_one(db)
    .await
}

pub async fn data_counts(db: &PgPool) -> Result<DataCounts, sqlx::Error> {
    sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM vendors) AS vendors,
           (SELECT count(*) FROM vendors WHERE verified) AS vendors_verified,
           (SELECT count(*) FROM menus) AS menus,
           (SELECT count(*) FROM menus WHERE is_estimate) AS menus_estimate,
           (SELECT count(*) FROM tips) AS tips,
           (SELECT count(*) FROM guard_rules) AS guard_rules,
           (SELECT count(*) FROM area_syncs WHERE ok) AS areas_synced",
    )
    .fetch_one(db)
    .await
}

pub async fn vendor_sources(db: &PgPool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT COALESCE(source, 'lainnya'), count(*) FROM vendors GROUP BY 1 ORDER BY 2 DESC, 1",
    )
    .fetch_all(db)
    .await
}

/// The last 14 local days (oldest first), always 14 rows.
pub async fn daily(db: &PgPool, tz: &str) -> Result<Vec<DailyRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "WITH days AS (
           SELECT generate_series((now() AT TIME ZONE $1)::date - 13, (now() AT TIME ZONE $1)::date, '1 day')::date AS date
         ), act AS (
           SELECT (created_at AT TIME ZONE $1)::date AS date, user_id FROM ({ACTIVITY_UNION}) a
           WHERE created_at > now() - interval '15 days'
         )
         SELECT d.date,
                (SELECT count(*) FROM users u WHERE (u.created_at AT TIME ZONE $1)::date = d.date) AS signups,
                (SELECT count(DISTINCT user_id) FROM act WHERE act.date = d.date) AS active_users,
                (SELECT count(*) FROM food_logs f WHERE f.local_date = d.date) AS food_logs
         FROM days d ORDER BY d.date"
    ))
    .bind(tz)
    .fetch_all(db)
    .await
}

// ---- users -----------------------------------------------------------------------------------

#[derive(Debug, FromRow)]
pub struct AdminUserRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: Option<String>,
    pub role: String,
    pub created_at: DateTime<Utc>,
    pub last_active_at: Option<DateTime<Utc>>,
    pub food_logs: i64,
    pub has_profile: bool,
    pub conditions: Vec<String>,
    pub allergies: Vec<String>,
}

/// `kind`: `all` | `registered` | `guest` | `admin`.
pub async fn list_users(
    db: &PgPool,
    q: Option<&str>,
    kind: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<AdminUserRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT u.id, u.email, u.display_name, u.role, u.created_at,
                (SELECT max(created_at) FROM ({ACTIVITY_UNION}) a WHERE a.user_id = u.id) AS last_active_at,
                (SELECT count(*) FROM food_logs f WHERE f.user_id = u.id) AS food_logs,
                EXISTS (SELECT 1 FROM nutri_profiles p WHERE p.user_id = u.id) AS has_profile,
                COALESCE((SELECT array_agg(condition_code ORDER BY condition_code) FROM user_conditions c WHERE c.user_id = u.id), '{{}}') AS conditions,
                COALESCE((SELECT array_agg(allergen_code ORDER BY allergen_code) FROM user_allergies a WHERE a.user_id = u.id), '{{}}') AS allergies
         FROM users u
         WHERE ($1::text IS NULL OR u.email ILIKE '%' || $1 || '%' OR u.display_name ILIKE '%' || $1 || '%')
           AND CASE $2
                 WHEN 'registered' THEN u.email NOT LIKE '%{GUEST_EMAIL_SUFFIX}'
                 WHEN 'guest' THEN u.email LIKE '%{GUEST_EMAIL_SUFFIX}'
                 WHEN 'admin' THEN u.role = 'admin'
                 ELSE true
               END
         ORDER BY u.created_at DESC, u.id
         LIMIT $3 OFFSET $4"
    ))
    .bind(q)
    .bind(kind)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
}

pub async fn count_users(db: &PgPool, q: Option<&str>, kind: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT count(*) FROM users u
         WHERE ($1::text IS NULL OR u.email ILIKE '%' || $1 || '%' OR u.display_name ILIKE '%' || $1 || '%')
           AND CASE $2
                 WHEN 'registered' THEN u.email NOT LIKE '%{GUEST_EMAIL_SUFFIX}'
                 WHEN 'guest' THEN u.email LIKE '%{GUEST_EMAIL_SUFFIX}'
                 WHEN 'admin' THEN u.role = 'admin'
                 ELSE true
               END"
    ))
    .bind(q)
    .bind(kind)
    .fetch_one(db)
    .await
}

pub async fn set_role<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    role: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("UPDATE users SET role = $2 WHERE id = $1")
        .bind(id)
        .bind(role)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

// ---- vendors & menus -------------------------------------------------------------------------

#[derive(Debug, FromRow)]
pub struct AdminVendorRow {
    pub id: Uuid,
    pub name: String,
    pub category: Option<String>,
    pub vendor_type: String,
    pub source: Option<String>,
    pub verified: bool,
    pub address: Option<String>,
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    pub price_range: Option<String>,
    pub lat: f64,
    pub lng: f64,
    pub menus: i64,
    pub created_at: DateTime<Utc>,
    pub description: Option<String>,
    pub maps_url: Option<String>,
    pub open_hours: Option<Value>,
}

const VENDOR_COLS: &str =
    "v.id, v.name, v.category, v.type::text AS vendor_type, v.source, v.verified,
    v.address, v.rating::real AS rating, v.reviews_count, v.price_range,
    ST_Y(v.location::geometry) AS lat, ST_X(v.location::geometry) AS lng,
    (SELECT count(*) FROM menus m WHERE m.vendor_id = v.id) AS menus, v.created_at,
    v.description, v.maps_url, v.open_hours";

const VENDOR_FILTER: &str =
    "($1::text IS NULL OR v.name ILIKE '%' || $1 || '%' OR v.category ILIKE '%' || $1 || '%'
       OR v.address ILIKE '%' || $1 || '%')
   AND ($2::text IS NULL OR v.source = $2)
   AND ($3::bool IS NULL OR v.verified = $3)";

pub async fn list_vendors(
    db: &PgPool,
    q: Option<&str>,
    source: Option<&str>,
    verified: Option<bool>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<AdminVendorRow>, i64), sqlx::Error> {
    let rows = sqlx::query_as(&format!(
        "SELECT {VENDOR_COLS} FROM vendors v WHERE {VENDOR_FILTER}
         ORDER BY v.created_at DESC, v.id LIMIT $4 OFFSET $5"
    ))
    .bind(q)
    .bind(source)
    .bind(verified)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let total = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM vendors v WHERE {VENDOR_FILTER}"
    ))
    .bind(q)
    .bind(source)
    .bind(verified)
    .fetch_one(db)
    .await?;
    Ok((rows, total))
}

pub async fn get_vendor<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<AdminVendorRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {VENDOR_COLS} FROM vendors v WHERE v.id = $1"
    ))
    .bind(id)
    .fetch_optional(db)
    .await
}

/// Optional fields: `None` = keep; `Some(None)` = clear (only for nullable columns).
pub struct VendorPatch {
    pub name: Option<String>,
    pub category: Option<Option<String>>,
    pub address: Option<Option<String>>,
    pub price_range: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub verified: Option<bool>,
}

pub async fn update_vendor<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    p: &VendorPatch,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "UPDATE vendors SET
           name = COALESCE($2, name),
           category = CASE WHEN $3 THEN $4 ELSE category END,
           address = CASE WHEN $5 THEN $6 ELSE address END,
           price_range = CASE WHEN $7 THEN $8 ELSE price_range END,
           description = CASE WHEN $9 THEN $10 ELSE description END,
           verified = COALESCE($11, verified)
         WHERE id = $1",
    )
    .bind(id)
    .bind(&p.name)
    .bind(p.category.is_some())
    .bind(p.category.clone().flatten())
    .bind(p.address.is_some())
    .bind(p.address.clone().flatten())
    .bind(p.price_range.is_some())
    .bind(p.price_range.clone().flatten())
    .bind(p.description.is_some())
    .bind(p.description.clone().flatten())
    .bind(p.verified)
    .execute(db)
    .await
    .map(|r| r.rows_affected() > 0)
}

pub async fn delete_vendors<'e>(db: impl PgExecutor<'e>, ids: &[Uuid]) -> Result<u64, sqlx::Error> {
    sqlx::query("DELETE FROM vendors WHERE id = ANY($1)")
        .bind(ids)
        .execute(db)
        .await
        .map(|r| r.rows_affected())
}

#[derive(Debug, FromRow)]
pub struct AdminMenuRow {
    pub id: Uuid,
    pub vendor_id: Uuid,
    pub name: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub carbs_g: f32,
    pub fat_g: f32,
    pub is_available: bool,
    pub is_estimate: bool,
    pub updated_at: DateTime<Utc>,
}

const MENU_COLS: &str =
    "id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g, is_available, is_estimate, updated_at";

pub async fn vendor_menus<'e>(
    db: impl PgExecutor<'e>,
    vendor_id: Uuid,
) -> Result<Vec<AdminMenuRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {MENU_COLS} FROM menus WHERE vendor_id = $1 ORDER BY name, id"
    ))
    .bind(vendor_id)
    .fetch_all(db)
    .await
}

pub async fn update_menu<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    name: Option<&str>,
    price_idr: Option<i64>,
    is_available: Option<bool>,
) -> Result<Option<AdminMenuRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE menus SET name = COALESCE($2, name), price_idr = COALESCE($3, price_idr),
                is_available = COALESCE($4, is_available), updated_at = now()
         WHERE id = $1 RETURNING {MENU_COLS}"
    ))
    .bind(id)
    .bind(name)
    .bind(price_idr)
    .bind(is_available)
    .fetch_optional(db)
    .await
}

pub async fn delete_menu<'e>(db: impl PgExecutor<'e>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM menus WHERE id = $1")
        .bind(id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

// ---- tips ------------------------------------------------------------------------------------

#[derive(Debug, FromRow)]
pub struct AdminTipRow {
    pub id: Uuid,
    pub category: String,
    pub title: String,
    pub body_md: String,
    pub read_seconds: i32,
    pub relevant_conditions: Vec<String>,
    pub relevant_goals: Vec<String>,
    pub published_at: DateTime<Utc>,
    pub bookmarks: i64,
}

const TIP_COLS: &str = "t.id, t.category, t.title, t.body_md, t.read_seconds,
    COALESCE(t.relevant_conditions, '{}') AS relevant_conditions,
    COALESCE(t.relevant_goals, '{}') AS relevant_goals, t.published_at,
    (SELECT count(*) FROM tip_bookmarks b WHERE b.tip_id = t.id) AS bookmarks";

pub async fn list_tips(
    db: &PgPool,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<AdminTipRow>, i64), sqlx::Error> {
    let filter =
        "($1::text IS NULL OR t.title ILIKE '%' || $1 || '%' OR t.category ILIKE '%' || $1 || '%')";
    let rows = sqlx::query_as(&format!(
        "SELECT {TIP_COLS} FROM tips t WHERE {filter} ORDER BY t.published_at DESC, t.id LIMIT $2 OFFSET $3"
    ))
    .bind(q)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let total = sqlx::query_scalar(&format!("SELECT count(*) FROM tips t WHERE {filter}"))
        .bind(q)
        .fetch_one(db)
        .await?;
    Ok((rows, total))
}

pub async fn get_tip<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<AdminTipRow>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {TIP_COLS} FROM tips t WHERE t.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub struct TipWrite {
    pub category: String,
    pub title: String,
    pub body_md: String,
    pub read_seconds: i32,
    pub relevant_conditions: Vec<String>,
    pub relevant_goals: Vec<String>,
}

pub async fn upsert_tip<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    t: &TipWrite,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO tips (id, category, title, body_md, read_seconds, relevant_conditions, relevant_goals)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (id) DO UPDATE SET category = $2, title = $3, body_md = $4, read_seconds = $5,
           relevant_conditions = $6, relevant_goals = $7",
    )
    .bind(id)
    .bind(&t.category)
    .bind(&t.title)
    .bind(&t.body_md)
    .bind(t.read_seconds)
    .bind(&t.relevant_conditions)
    .bind(&t.relevant_goals)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn delete_tip<'e>(db: impl PgExecutor<'e>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM tips WHERE id = $1")
        .bind(id)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

// ---- guard rules -----------------------------------------------------------------------------

#[derive(Debug, FromRow)]
pub struct AdminRuleRow {
    pub id: i32,
    pub condition_code: Option<String>,
    pub condition_label: Option<String>,
    pub allergen_code: Option<String>,
    pub allergen_label: Option<String>,
    pub tag_code: String,
    pub action: String,
    pub penalty: f32,
    pub rule_key: String,
    pub message: String,
}

const RULE_SELECT: &str = "SELECT r.id, r.condition_code, c.label AS condition_label, r.allergen_code,
    a.label AS allergen_label, r.tag_code, r.action::text AS action, r.penalty, r.rule_key, r.message_id AS message
  FROM guard_rules r
  LEFT JOIN medical_conditions c ON c.code = r.condition_code
  LEFT JOIN allergens a ON a.code = r.allergen_code";

pub async fn list_rules(db: &PgPool) -> Result<Vec<AdminRuleRow>, sqlx::Error> {
    sqlx::query_as(&format!("{RULE_SELECT} ORDER BY r.id"))
        .fetch_all(db)
        .await
}

pub async fn get_rule<'e>(
    db: impl PgExecutor<'e>,
    id: i32,
) -> Result<Option<AdminRuleRow>, sqlx::Error> {
    sqlx::query_as(&format!("{RULE_SELECT} WHERE r.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn update_rule<'e>(
    db: impl PgExecutor<'e>,
    id: i32,
    action: &str,
    penalty: f32,
    message: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("UPDATE guard_rules SET action = $2::guard_action, penalty = $3, message_id = $4 WHERE id = $1")
        .bind(id)
        .bind(action)
        .bind(penalty)
        .bind(message)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
}

// ---- push & audit ----------------------------------------------------------------------------

/// All browser subscriptions, optionally only those of registered (non-guest) accounts.
pub async fn push_audience(
    db: &PgPool,
    registered_only: bool,
) -> Result<Vec<crate::push::Subscription>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT s.id, s.user_id, s.endpoint, s.p256dh, s.auth FROM push_subscriptions s
         JOIN users u ON u.id = s.user_id
         WHERE NOT $1 OR u.email NOT LIKE '%{GUEST_EMAIL_SUFFIX}'"
    ))
    .bind(registered_only)
    .fetch_all(db)
    .await
}

pub async fn audit<'e>(
    db: impl PgExecutor<'e>,
    admin_id: Uuid,
    admin_email: &str,
    action: &str,
    target: Option<&str>,
    detail: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO admin_audit (admin_id, admin_email, action, target, detail) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(admin_id)
    .bind(admin_email)
    .bind(action)
    .bind(target)
    .bind(detail)
    .execute(db)
    .await
    .map(|_| ())
}

#[derive(Debug, FromRow)]
pub struct AuditRow {
    pub id: i64,
    pub admin_email: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub detail: Value,
    pub created_at: DateTime<Utc>,
}

pub async fn list_audit(
    db: &PgPool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<AuditRow>, i64), sqlx::Error> {
    let rows = sqlx::query_as(
        "SELECT id, admin_email, action, target, detail, created_at FROM admin_audit
         ORDER BY created_at DESC, id DESC LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;
    let total = sqlx::query_scalar("SELECT count(*) FROM admin_audit")
        .fetch_one(db)
        .await?;
    Ok((rows, total))
}
