//! Admin panel (`/admin/*`). Every route requires an account with the `admin` role
//! ([`AdminUser`]); every write is recorded in `admin_audit` in the same transaction.

use std::{sync::Arc, time::Duration};

use axum::extract::{Path, Query, State};
use chrono::{DateTime, NaiveDate, Utc};
use domain::medical::GuardAction;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use crate::{
    auth::AdminUser,
    error::AppError,
    push,
    response::{created, ok, ApiResponse, ApiResult, ApiResultStatus},
    state::AppState,
    validation::ValidatedJson,
};

const TZ: &str = "Asia/Jakarta";
const MAX_PER_PAGE: i64 = 100;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(overview))
        .routes(routes!(list_users))
        .routes(routes!(patch_user, delete_user))
        .routes(routes!(list_vendors))
        .routes(routes!(get_vendor, patch_vendor, delete_vendor))
        .routes(routes!(bulk_delete_vendors))
        .routes(routes!(patch_menu, delete_menu))
        .routes(routes!(list_tips, create_tip))
        .routes(routes!(patch_tip, delete_tip))
        .routes(routes!(list_rules))
        .routes(routes!(patch_rule))
        .routes(routes!(broadcast))
        .routes(routes!(list_audit))
        .merge(super::admin_deploy::router())
}

// ---- shared ----------------------------------------------------------------------------------

#[derive(Debug, Serialize, ToSchema)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Deleted {
    pub deleted: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeletedCount {
    pub deleted: u64,
}

/// `(limit, offset, page, per_page)` from 1-based `page` and `per_page` (default 20, max 100).
fn paging(page: Option<i64>, per_page: Option<i64>) -> (i64, i64, i64, i64) {
    let per_page = per_page.unwrap_or(20).clamp(1, MAX_PER_PAGE);
    let page = page.unwrap_or(1).max(1);
    (per_page, (page - 1) * per_page, page, per_page)
}

/// Trimmed search text; empty means no filter.
fn search(q: &Option<String>) -> Option<&str> {
    q.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Writes the audit row inside the caller's transaction.
async fn audit(
    tx: &mut sqlx::PgConnection,
    admin: &AdminUser,
    action: &str,
    target: Option<String>,
    detail: Value,
) -> Result<(), AppError> {
    db::admin::audit(
        &mut *tx,
        admin.id,
        &admin.email,
        action,
        target.as_deref(),
        detail,
    )
    .await?;
    Ok(())
}

/// Records an action that has no database write of its own (push broadcast, deploy requests).
pub(super) async fn audit_now(
    state: &AppState,
    admin: &AdminUser,
    action: &str,
    target: Option<String>,
    detail: Value,
) -> Result<(), AppError> {
    db::admin::audit(
        &state.db,
        admin.id,
        &admin.email,
        action,
        target.as_deref(),
        detail,
    )
    .await?;
    Ok(())
}

// ---- overview --------------------------------------------------------------------------------

#[derive(Debug, Serialize, ToSchema)]
pub struct UsersStats {
    pub total: i64,
    pub registered: i64,
    pub guests: i64,
    pub admins: i64,
    pub new_7d: i64,
    pub active_7d: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityStats {
    pub food_logs_today: i64,
    pub food_logs_7d: i64,
    pub mood_checkins_7d: i64,
    pub chat_messages_7d: i64,
    pub recommendations_7d: i64,
    pub scans_7d: i64,
    pub push_subscriptions: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DataStats {
    pub vendors: i64,
    pub vendors_verified: i64,
    pub menus: i64,
    pub menus_estimate: i64,
    pub tips: i64,
    pub guard_rules: i64,
    pub areas_synced: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VendorSource {
    pub source: String,
    pub vendors: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DailyStat {
    pub date: NaiveDate,
    pub signups: i64,
    pub active_users: i64,
    pub food_logs: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OverviewData {
    pub users: UsersStats,
    pub activity: ActivityStats,
    pub data: DataStats,
    pub vendor_sources: Vec<VendorSource>,
    pub daily: Vec<DailyStat>,
}

/// Counts for the admin dashboard.
#[utoipa::path(
    get, path = "/admin/overview", tag = "admin", security(("bearer" = [])),
    responses(
        (status = 200, description = "Overview", body = ApiResponse<OverviewData>),
        (status = 403, description = "Not an admin", body = crate::error::ErrorBody),
    )
)]
async fn overview(State(state): State<AppState>, _admin: AdminUser) -> ApiResult<OverviewData> {
    let db = &state.db;
    let (u, a, d, sources, daily) = tokio::try_join!(
        db::admin::user_counts(db),
        db::admin::activity_counts(db, TZ),
        db::admin::data_counts(db),
        db::admin::vendor_sources(db),
        db::admin::daily(db, TZ),
    )?;
    ok(OverviewData {
        users: UsersStats {
            total: u.total,
            registered: u.registered,
            guests: u.guests,
            admins: u.admins,
            new_7d: u.new_7d,
            active_7d: u.active_7d,
        },
        activity: ActivityStats {
            food_logs_today: a.food_logs_today,
            food_logs_7d: a.food_logs_7d,
            mood_checkins_7d: a.mood_checkins_7d,
            chat_messages_7d: a.chat_messages_7d,
            recommendations_7d: a.recommendations_7d,
            scans_7d: a.scans_7d,
            push_subscriptions: a.push_subscriptions,
        },
        data: DataStats {
            vendors: d.vendors,
            vendors_verified: d.vendors_verified,
            menus: d.menus,
            menus_estimate: d.menus_estimate,
            tips: d.tips,
            guard_rules: d.guard_rules,
            areas_synced: d.areas_synced,
        },
        vendor_sources: sources
            .into_iter()
            .map(|(source, vendors)| VendorSource { source, vendors })
            .collect(),
        daily: daily
            .into_iter()
            .map(|r| DailyStat {
                date: r.date,
                signups: r.signups,
                active_users: r.active_users,
                food_logs: r.food_logs,
            })
            .collect(),
    })
}

// ---- users -----------------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
pub struct UsersQuery {
    pub q: Option<String>,
    /// `all` | `registered` | `guest` | `admin`
    pub kind: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminUserDto {
    pub id: Uuid,
    pub email: String,
    pub name: Option<String>,
    pub role: String,
    pub is_guest: bool,
    pub created_at: DateTime<Utc>,
    pub last_active_at: Option<DateTime<Utc>>,
    pub food_logs: i64,
    pub has_profile: bool,
    pub conditions: Vec<String>,
    pub allergies: Vec<String>,
}

impl From<db::admin::AdminUserRow> for AdminUserDto {
    fn from(r: db::admin::AdminUserRow) -> Self {
        Self {
            is_guest: r.email.ends_with(db::admin::GUEST_EMAIL_SUFFIX),
            id: r.id,
            email: r.email,
            name: r.display_name,
            role: r.role,
            created_at: r.created_at,
            last_active_at: r.last_active_at,
            food_logs: r.food_logs,
            has_profile: r.has_profile,
            conditions: r.conditions,
            allergies: r.allergies,
        }
    }
}

/// Accounts, newest first.
#[utoipa::path(
    get, path = "/admin/users", tag = "admin", security(("bearer" = [])),
    params(UsersQuery),
    responses((status = 200, description = "Users", body = ApiResponse<Page<AdminUserDto>>))
)]
async fn list_users(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<UsersQuery>,
) -> ApiResult<Page<AdminUserDto>> {
    let kind = match q.kind.as_deref().unwrap_or("all") {
        k @ ("all" | "registered" | "guest" | "admin") => k,
        _ => return Err(AppError::field("kind", "harus all|registered|guest|admin")),
    };
    let (limit, offset, page, per_page) = paging(q.page, q.per_page);
    let text = search(&q.q);
    let (rows, total) = tokio::try_join!(
        db::admin::list_users(&state.db, text, kind, limit, offset),
        db::admin::count_users(&state.db, text, kind),
    )?;
    ok(Page {
        items: rows.into_iter().map(AdminUserDto::from).collect(),
        total,
        page,
        per_page,
    })
}

async fn user_dto(state: &AppState, id: Uuid) -> Result<AdminUserDto, AppError> {
    let user = db::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Pengguna"))?;
    // Reuse the list query (one row) so the shape is identical.
    db::admin::list_users(&state.db, Some(&user.email), "all", MAX_PER_PAGE, 0)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .map(AdminUserDto::from)
        .ok_or(AppError::NotFound("Pengguna"))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PatchUserRequest {
    /// `user` | `admin`
    pub role: String,
}

/// Grant or revoke the admin role.
#[utoipa::path(
    patch, path = "/admin/users/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    request_body = PatchUserRequest,
    responses(
        (status = 200, description = "Updated", body = ApiResponse<AdminUserDto>),
        (status = 409, description = "Demoting yourself", body = crate::error::ErrorBody),
    )
)]
async fn patch_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
    axum::Json(req): axum::Json<PatchUserRequest>,
) -> ApiResult<AdminUserDto> {
    if req.role != "user" && req.role != "admin" {
        return Err(AppError::field("role", "harus user atau admin"));
    }
    if id == admin.id && req.role != "admin" {
        return Err(AppError::Conflict(
            "Kamu tidak bisa mencabut peran admin milikmu sendiri.".into(),
        ));
    }
    let target = db::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Pengguna"))?;
    if req.role == "admin" && target.email.ends_with(db::admin::GUEST_EMAIL_SUFFIX) {
        return Err(AppError::field(
            "role",
            "akun tamu tidak bisa dijadikan admin",
        ));
    }
    let mut tx = state.db.begin().await?;
    db::admin::set_role(&mut *tx, id, &req.role).await?;
    audit(
        &mut tx,
        &admin,
        "user.role",
        Some(format!("user:{id}")),
        json!({ "email": target.email, "from": target.role, "to": req.role }),
    )
    .await?;
    tx.commit().await?;
    ok(user_dto(&state, id).await?)
}

/// Delete an account and all its data.
#[utoipa::path(
    delete, path = "/admin/users/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "User id")),
    responses(
        (status = 200, description = "Deleted", body = ApiResponse<Deleted>),
        (status = 409, description = "Deleting yourself", body = crate::error::ErrorBody),
    )
)]
async fn delete_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Deleted> {
    if id == admin.id {
        return Err(AppError::Conflict(
            "Hapus akunmu sendiri dari halaman profil, bukan dari panel admin.".into(),
        ));
    }
    let target = db::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Pengguna"))?;
    let keys = db::users::delete_account(&state.db, id).await?;
    if let Some(scanner) = &state.scanner {
        scanner.delete_images(&keys).await;
    }
    audit_now(
        &state,
        &admin,
        "user.delete",
        Some(format!("user:{id}")),
        json!({ "email": target.email }),
    )
    .await?;
    ok(Deleted { deleted: true })
}

// ---- vendors & menus -------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
pub struct VendorsQuery {
    pub q: Option<String>,
    pub source: Option<String>,
    pub verified: Option<bool>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminVendorDto {
    pub id: Uuid,
    pub name: String,
    pub category: Option<String>,
    #[serde(rename = "type")]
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
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminMenuDto {
    pub id: Uuid,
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

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminVendorDetail {
    #[serde(flatten)]
    pub vendor: AdminVendorDto,
    pub description: Option<String>,
    pub maps_url: Option<String>,
    #[schema(value_type = Option<Object>)]
    pub open_hours: Option<Value>,
    pub menu_items: Vec<AdminMenuDto>,
}

fn vendor_dto(
    r: db::admin::AdminVendorRow,
) -> (
    AdminVendorDto,
    Option<String>,
    Option<String>,
    Option<Value>,
) {
    (
        AdminVendorDto {
            id: r.id,
            name: r.name,
            category: r.category,
            vendor_type: r.vendor_type,
            source: r.source,
            verified: r.verified,
            address: r.address,
            rating: r.rating,
            reviews_count: r.reviews_count,
            price_range: r.price_range,
            lat: r.lat,
            lng: r.lng,
            menus: r.menus,
            created_at: r.created_at,
        },
        r.description,
        r.maps_url,
        r.open_hours,
    )
}

impl From<db::admin::AdminMenuRow> for AdminMenuDto {
    fn from(m: db::admin::AdminMenuRow) -> Self {
        Self {
            id: m.id,
            name: m.name,
            price_idr: m.price_idr,
            calories: m.calories,
            protein_g: m.protein_g,
            carbs_g: m.carbs_g,
            fat_g: m.fat_g,
            is_available: m.is_available,
            is_estimate: m.is_estimate,
            updated_at: m.updated_at,
        }
    }
}

/// Vendors, newest first.
#[utoipa::path(
    get, path = "/admin/vendors", tag = "admin", security(("bearer" = [])),
    params(VendorsQuery),
    responses((status = 200, description = "Vendors", body = ApiResponse<Page<AdminVendorDto>>))
)]
async fn list_vendors(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<VendorsQuery>,
) -> ApiResult<Page<AdminVendorDto>> {
    let (limit, offset, page, per_page) = paging(q.page, q.per_page);
    let source = q.source.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let (rows, total) =
        db::admin::list_vendors(&state.db, search(&q.q), source, q.verified, limit, offset).await?;
    ok(Page {
        items: rows.into_iter().map(|r| vendor_dto(r).0).collect(),
        total,
        page,
        per_page,
    })
}

async fn vendor_detail(state: &AppState, id: Uuid) -> Result<AdminVendorDetail, AppError> {
    let row = db::admin::get_vendor(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Warung"))?;
    let menus = db::admin::vendor_menus(&state.db, id).await?;
    let (vendor, description, maps_url, open_hours) = vendor_dto(row);
    Ok(AdminVendorDetail {
        vendor,
        description,
        maps_url,
        open_hours,
        menu_items: menus.into_iter().map(AdminMenuDto::from).collect(),
    })
}

/// One vendor with its menus.
#[utoipa::path(
    get, path = "/admin/vendors/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Vendor id")),
    responses((status = 200, description = "Vendor", body = ApiResponse<AdminVendorDetail>))
)]
async fn get_vendor(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<AdminVendorDetail> {
    ok(vendor_detail(&state, id).await?)
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct PatchVendorRequest {
    #[validate(length(min = 1, max = 120, message = "1–120 karakter"))]
    pub name: Option<String>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub category: Option<String>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub address: Option<String>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub price_range: Option<String>,
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    pub description: Option<String>,
    pub verified: Option<bool>,
}

/// Empty string clears an optional field.
fn clearable(v: &Option<String>) -> Option<Option<String>> {
    v.as_ref()
        .map(|s| Some(s.trim().to_string()).filter(|s| !s.is_empty()))
}

/// Edit vendor details or mark it verified.
#[utoipa::path(
    patch, path = "/admin/vendors/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Vendor id")),
    request_body = PatchVendorRequest,
    responses((status = 200, description = "Updated", body = ApiResponse<AdminVendorDto>))
)]
async fn patch_vendor(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
    ValidatedJson(req): ValidatedJson<PatchVendorRequest>,
) -> ApiResult<AdminVendorDto> {
    let name = req.name.as_ref().map(|n| n.trim().to_string());
    if name.as_deref() == Some("") {
        return Err(AppError::field("name", "wajib diisi"));
    }
    let patch = db::admin::VendorPatch {
        name,
        category: clearable(&req.category),
        address: clearable(&req.address),
        price_range: clearable(&req.price_range),
        description: clearable(&req.description),
        verified: req.verified,
    };
    let mut tx = state.db.begin().await?;
    if !db::admin::update_vendor(&mut *tx, id, &patch).await? {
        return Err(AppError::NotFound("Warung"));
    }
    audit(
        &mut tx,
        &admin,
        "vendor.update",
        Some(format!("vendor:{id}")),
        json!({
            "name": req.name, "category": req.category, "address": req.address,
            "price_range": req.price_range, "description": req.description, "verified": req.verified,
        }),
    )
    .await?;
    tx.commit().await?;
    ok(vendor_detail(&state, id).await?.vendor)
}

/// Delete a vendor and its menus (food logs keep their own copy).
#[utoipa::path(
    delete, path = "/admin/vendors/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Vendor id")),
    responses((status = 200, description = "Deleted", body = ApiResponse<Deleted>))
)]
async fn delete_vendor(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Deleted> {
    let vendor = db::admin::get_vendor(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Warung"))?;
    let mut tx = state.db.begin().await?;
    db::admin::delete_vendors(&mut *tx, &[id]).await?;
    audit(
        &mut tx,
        &admin,
        "vendor.delete",
        Some(format!("vendor:{id}")),
        json!({ "name": vendor.name, "source": vendor.source, "menus": vendor.menus }),
    )
    .await?;
    tx.commit().await?;
    ok(Deleted { deleted: true })
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkDeleteRequest {
    pub ids: Vec<Uuid>,
}

/// Delete up to 200 vendors at once.
#[utoipa::path(
    post, path = "/admin/vendors/bulk-delete", tag = "admin", security(("bearer" = [])),
    request_body = BulkDeleteRequest,
    responses((status = 200, description = "Deleted", body = ApiResponse<DeletedCount>))
)]
async fn bulk_delete_vendors(
    State(state): State<AppState>,
    admin: AdminUser,
    axum::Json(req): axum::Json<BulkDeleteRequest>,
) -> ApiResult<DeletedCount> {
    if req.ids.is_empty() || req.ids.len() > 200 {
        return Err(AppError::field("ids", "pilih 1–200 warung"));
    }
    let mut tx = state.db.begin().await?;
    let deleted = db::admin::delete_vendors(&mut *tx, &req.ids).await?;
    audit(
        &mut tx,
        &admin,
        "vendor.bulk_delete",
        None,
        json!({ "requested": req.ids.len(), "deleted": deleted, "ids": req.ids }),
    )
    .await?;
    tx.commit().await?;
    ok(DeletedCount { deleted })
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct PatchMenuRequest {
    #[validate(length(min = 1, max = 120, message = "1–120 karakter"))]
    pub name: Option<String>,
    #[validate(range(min = 0, max = 10_000_000, message = "harus 0–10.000.000"))]
    pub price_idr: Option<i64>,
    pub is_available: Option<bool>,
}

/// Edit a menu's name, price or availability.
#[utoipa::path(
    patch, path = "/admin/menus/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Menu id")),
    request_body = PatchMenuRequest,
    responses((status = 200, description = "Updated", body = ApiResponse<AdminMenuDto>))
)]
async fn patch_menu(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
    ValidatedJson(req): ValidatedJson<PatchMenuRequest>,
) -> ApiResult<AdminMenuDto> {
    let name = req.name.as_deref().map(str::trim);
    if name == Some("") {
        return Err(AppError::field("name", "wajib diisi"));
    }
    let mut tx = state.db.begin().await?;
    let menu = db::admin::update_menu(&mut *tx, id, name, req.price_idr, req.is_available)
        .await?
        .ok_or(AppError::NotFound("Menu"))?;
    audit(
        &mut tx,
        &admin,
        "menu.update",
        Some(format!("menu:{id}")),
        json!({ "vendor_id": menu.vendor_id, "name": req.name, "price_idr": req.price_idr, "is_available": req.is_available }),
    )
    .await?;
    tx.commit().await?;
    ok(AdminMenuDto::from(menu))
}

/// Delete a menu.
#[utoipa::path(
    delete, path = "/admin/menus/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Menu id")),
    responses((status = 200, description = "Deleted", body = ApiResponse<Deleted>))
)]
async fn delete_menu(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Deleted> {
    let mut tx = state.db.begin().await?;
    if !db::admin::delete_menu(&mut *tx, id).await? {
        return Err(AppError::NotFound("Menu"));
    }
    audit(
        &mut tx,
        &admin,
        "menu.delete",
        Some(format!("menu:{id}")),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    ok(Deleted { deleted: true })
}

// ---- tips ------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
pub struct TipsAdminQuery {
    pub q: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminTipDto {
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

impl From<db::admin::AdminTipRow> for AdminTipDto {
    fn from(t: db::admin::AdminTipRow) -> Self {
        Self {
            id: t.id,
            category: t.category,
            title: t.title,
            body_md: t.body_md,
            read_seconds: t.read_seconds,
            relevant_conditions: t.relevant_conditions,
            relevant_goals: t.relevant_goals,
            published_at: t.published_at,
            bookmarks: t.bookmarks,
        }
    }
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct TipRequest {
    #[validate(length(min = 1, max = 60, message = "1–60 karakter"))]
    pub category: Option<String>,
    #[validate(length(min = 1, max = 160, message = "1–160 karakter"))]
    pub title: Option<String>,
    #[validate(length(min = 1, max = 5000, message = "1–5000 karakter"))]
    pub body_md: Option<String>,
    #[validate(range(min = 5, max = 600, message = "harus 5–600 detik"))]
    pub read_seconds: Option<i32>,
    pub relevant_conditions: Option<Vec<String>>,
    pub relevant_goals: Option<Vec<String>>,
}

/// Merges a request into the current tip (or an empty one) and validates codes.
async fn tip_write(
    state: &AppState,
    req: TipRequest,
    current: Option<db::admin::AdminTipRow>,
) -> Result<db::admin::TipWrite, AppError> {
    let mut errs = Vec::new();
    let pick = |field: &'static str,
                v: Option<String>,
                cur: Option<String>,
                errs: &mut Vec<(String, String)>| {
        match v.map(|s| s.trim().to_string()).or(cur) {
            Some(s) if !s.is_empty() => s,
            _ => {
                errs.push((field.to_string(), "wajib diisi".to_string()));
                String::new()
            }
        }
    };
    let category = pick(
        "category",
        req.category,
        current.as_ref().map(|t| t.category.clone()),
        &mut errs,
    );
    let title = pick(
        "title",
        req.title,
        current.as_ref().map(|t| t.title.clone()),
        &mut errs,
    );
    let body_md = pick(
        "body_md",
        req.body_md,
        current.as_ref().map(|t| t.body_md.clone()),
        &mut errs,
    );
    let conditions = req
        .relevant_conditions
        .or(current.as_ref().map(|t| t.relevant_conditions.clone()))
        .unwrap_or_default();
    let goals = req
        .relevant_goals
        .or(current.as_ref().map(|t| t.relevant_goals.clone()))
        .unwrap_or_default();
    let bad = db::reference::unknown_conditions(&state.db, &conditions).await?;
    if !bad.is_empty() {
        errs.push((
            "relevant_conditions".into(),
            format!("kode tidak dikenal: {}", bad.join(", ")),
        ));
    }
    if goals
        .iter()
        .any(|g| !matches!(g.as_str(), "cutting" | "maintain" | "bulking"))
    {
        errs.push((
            "relevant_goals".into(),
            "harus cutting|maintain|bulking".into(),
        ));
    }
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }
    Ok(db::admin::TipWrite {
        category,
        title,
        body_md,
        read_seconds: req
            .read_seconds
            .or(current.as_ref().map(|t| t.read_seconds))
            .unwrap_or(30),
        relevant_conditions: conditions,
        relevant_goals: goals,
    })
}

/// Education tips, newest first.
#[utoipa::path(
    get, path = "/admin/tips", tag = "admin", security(("bearer" = [])),
    params(TipsAdminQuery),
    responses((status = 200, description = "Tips", body = ApiResponse<Page<AdminTipDto>>))
)]
async fn list_tips(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<TipsAdminQuery>,
) -> ApiResult<Page<AdminTipDto>> {
    let (limit, offset, page, per_page) = paging(q.page, q.per_page);
    let (rows, total) = db::admin::list_tips(&state.db, search(&q.q), limit, offset).await?;
    ok(Page {
        items: rows.into_iter().map(AdminTipDto::from).collect(),
        total,
        page,
        per_page,
    })
}

fn map_tip_db_err(e: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(ref db_err) = e {
        if db_err.code().as_deref() == Some("23505") {
            return AppError::Conflict("Judul tips sudah dipakai".into());
        }
    }
    e.into()
}

/// Publish a new tip.
#[utoipa::path(
    post, path = "/admin/tips", tag = "admin", security(("bearer" = [])),
    request_body = TipRequest,
    responses((status = 201, description = "Created", body = ApiResponse<AdminTipDto>))
)]
async fn create_tip(
    State(state): State<AppState>,
    admin: AdminUser,
    ValidatedJson(req): ValidatedJson<TipRequest>,
) -> ApiResultStatus<AdminTipDto> {
    let write = tip_write(&state, req, None).await?;
    let id = db::new_id();
    let mut tx = state.db.begin().await?;
    db::admin::upsert_tip(&mut *tx, id, &write)
        .await
        .map_err(map_tip_db_err)?;
    audit(
        &mut tx,
        &admin,
        "tip.create",
        Some(format!("tip:{id}")),
        json!({ "title": write.title }),
    )
    .await?;
    tx.commit().await?;
    let tip = db::admin::get_tip(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Tips"))?;
    created(AdminTipDto::from(tip))
}

/// Edit a tip.
#[utoipa::path(
    patch, path = "/admin/tips/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Tip id")),
    request_body = TipRequest,
    responses((status = 200, description = "Updated", body = ApiResponse<AdminTipDto>))
)]
async fn patch_tip(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
    ValidatedJson(req): ValidatedJson<TipRequest>,
) -> ApiResult<AdminTipDto> {
    let current = db::admin::get_tip(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Tips"))?;
    let write = tip_write(&state, req, Some(current)).await?;
    let mut tx = state.db.begin().await?;
    db::admin::upsert_tip(&mut *tx, id, &write)
        .await
        .map_err(map_tip_db_err)?;
    audit(
        &mut tx,
        &admin,
        "tip.update",
        Some(format!("tip:{id}")),
        json!({ "title": write.title }),
    )
    .await?;
    tx.commit().await?;
    let tip = db::admin::get_tip(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Tips"))?;
    ok(AdminTipDto::from(tip))
}

/// Delete a tip (its bookmarks go with it).
#[utoipa::path(
    delete, path = "/admin/tips/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Tip id")),
    responses((status = 200, description = "Deleted", body = ApiResponse<Deleted>))
)]
async fn delete_tip(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Deleted> {
    let tip = db::admin::get_tip(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Tips"))?;
    let mut tx = state.db.begin().await?;
    db::admin::delete_tip(&mut *tx, id).await?;
    audit(
        &mut tx,
        &admin,
        "tip.delete",
        Some(format!("tip:{id}")),
        json!({ "title": tip.title }),
    )
    .await?;
    tx.commit().await?;
    ok(Deleted { deleted: true })
}

// ---- Medical Guard rules ---------------------------------------------------------------------

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminRuleDto {
    pub id: i32,
    pub condition_code: Option<String>,
    pub condition_label: Option<String>,
    pub allergen_code: Option<String>,
    pub allergen_label: Option<String>,
    pub tag_code: String,
    /// `exclude` | `penalize` | `warn`
    pub action: String,
    pub penalty: f32,
    pub rule_key: String,
    pub message: String,
}

impl From<db::admin::AdminRuleRow> for AdminRuleDto {
    fn from(r: db::admin::AdminRuleRow) -> Self {
        Self {
            id: r.id,
            condition_code: r.condition_code,
            condition_label: r.condition_label,
            allergen_code: r.allergen_code,
            allergen_label: r.allergen_label,
            tag_code: r.tag_code,
            action: r.action,
            penalty: r.penalty,
            rule_key: r.rule_key,
            message: r.message,
        }
    }
}

/// All Medical Guard rules.
#[utoipa::path(
    get, path = "/admin/guard-rules", tag = "admin", security(("bearer" = [])),
    responses((status = 200, description = "Rules", body = ApiResponse<Vec<AdminRuleDto>>))
)]
async fn list_rules(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> ApiResult<Vec<AdminRuleDto>> {
    ok(db::admin::list_rules(&state.db)
        .await?
        .into_iter()
        .map(AdminRuleDto::from)
        .collect())
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct PatchRuleRequest {
    /// `exclude` | `penalize` | `warn` (allergen rules are always `exclude`).
    pub action: Option<String>,
    #[validate(range(min = 0.0, max = 1.0, message = "harus 0–1"))]
    pub penalty: Option<f32>,
    #[validate(length(min = 5, max = 300, message = "5–300 karakter"))]
    pub message: Option<String>,
}

/// Edit a rule; the running rule set is reloaded immediately.
#[utoipa::path(
    patch, path = "/admin/guard-rules/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = i32, Path, description = "Rule id")),
    request_body = PatchRuleRequest,
    responses((status = 200, description = "Updated", body = ApiResponse<AdminRuleDto>))
)]
async fn patch_rule(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i32>,
    ValidatedJson(req): ValidatedJson<PatchRuleRequest>,
) -> ApiResult<AdminRuleDto> {
    let current = db::admin::get_rule(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Aturan"))?;
    let action = req.action.clone().unwrap_or_else(|| current.action.clone());
    action
        .parse::<GuardAction>()
        .map_err(|_| AppError::field("action", "harus exclude|penalize|warn"))?;
    if current.allergen_code.is_some() && action != "exclude" {
        return Err(AppError::field(
            "action",
            "aturan alergi selalu disembunyikan (exclude)",
        ));
    }
    let penalty = req.penalty.unwrap_or(current.penalty);
    let message = req
        .message
        .as_deref()
        .map(str::trim)
        .unwrap_or(&current.message)
        .to_string();
    let mut tx = state.db.begin().await?;
    db::admin::update_rule(&mut *tx, id, &action, penalty, &message).await?;
    audit(
        &mut tx,
        &admin,
        "guard_rule.update",
        Some(format!("rule:{}", current.rule_key)),
        json!({
            "from": { "action": current.action, "penalty": current.penalty, "message": current.message },
            "to": { "action": action, "penalty": penalty, "message": message },
        }),
    )
    .await?;
    tx.commit().await?;
    let rules = db::reference::load_rules(&state.db).await?;
    state.rules.store(Arc::new(rules));
    let row = db::admin::get_rule(&state.db, id)
        .await?
        .ok_or(AppError::NotFound("Aturan"))?;
    ok(AdminRuleDto::from(row))
}

// ---- push broadcast --------------------------------------------------------------------------

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct BroadcastRequest {
    #[validate(length(min = 1, max = 60, message = "1–60 karakter"))]
    pub title: String,
    #[validate(length(min = 1, max = 180, message = "1–180 karakter"))]
    pub body: String,
    /// In-app path, default `/beranda`.
    pub url: Option<String>,
    /// `all` | `registered`
    pub audience: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastData {
    pub subscribers: usize,
    pub sent: usize,
}

/// Send a notification to every subscribed device (or registered accounts only).
#[utoipa::path(
    post, path = "/admin/push/broadcast", tag = "admin", security(("bearer" = [])),
    request_body = BroadcastRequest,
    responses(
        (status = 200, description = "Result", body = ApiResponse<BroadcastData>),
        (status = 429, description = "Too many broadcasts", body = crate::error::ErrorBody),
        (status = 503, description = "Push is not configured", body = crate::error::ErrorBody),
    )
)]
async fn broadcast(
    State(state): State<AppState>,
    admin: AdminUser,
    ValidatedJson(req): ValidatedJson<BroadcastRequest>,
) -> ApiResult<BroadcastData> {
    if push::public_key(&state).is_none() {
        return Err(AppError::Unavailable(
            "notifikasi belum dikonfigurasi".into(),
        ));
    }
    let registered_only = match req.audience.as_str() {
        "all" => false,
        "registered" => true,
        _ => return Err(AppError::field("audience", "harus all atau registered")),
    };
    let url = req
        .url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or("/beranda");
    if !url.starts_with('/') || url.starts_with("//") {
        return Err(AppError::field(
            "url",
            "harus tautan di dalam aplikasi, diawali /",
        ));
    }
    state.limiter.check(
        &format!("admin-broadcast:{}", admin.id),
        5,
        Duration::from_secs(3600),
    )?;
    let subs = db::admin::push_audience(&state.db, registered_only).await?;
    let subscribers = subs.len();
    let title_str = req.title.trim().to_string();
    let body_str = req.body.trim().to_string();
    let url_str = url.to_string();
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(12));
    let mut set = tokio::task::JoinSet::new();
    for sub in subs {
        let st = state.clone();
        let sem = sem.clone();
        let title_c = title_str.clone();
        let body_c = body_str.clone();
        let url_c = url_str.clone();
        set.spawn(async move {
            let _permit = sem.acquire().await.ok()?;
            match push::send(&st, &sub, &title_c, &body_c, &url_c).await {
                Ok(()) => Some(true),
                Err(push::PushError::Gone) => {
                    let _ = db::push::remove_endpoint(&st.db, &sub.endpoint).await;
                    Some(false)
                }
                Err(e) => {
                    tracing::warn!(error = %e, "broadcast push failed");
                    Some(false)
                }
            }
        });
    }
    let mut sent = 0;
    while let Some(res) = set.join_next().await {
        if matches!(res, Ok(Some(true))) {
            sent += 1;
        }
    }
    audit_now(
        &state,
        &admin,
        "push.broadcast",
        None,
        json!({ "title": req.title, "body": req.body, "url": url, "audience": req.audience, "subscribers": subscribers, "sent": sent }),
    )
    .await?;
    ok(BroadcastData { subscribers, sent })
}

// ---- audit log -------------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
pub struct AuditQuery {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuditDto {
    pub id: i64,
    pub admin_email: Option<String>,
    pub action: String,
    pub target: Option<String>,
    #[schema(value_type = Object)]
    pub detail: Value,
    pub created_at: DateTime<Utc>,
}

/// Admin actions, newest first.
#[utoipa::path(
    get, path = "/admin/audit", tag = "admin", security(("bearer" = [])),
    params(AuditQuery),
    responses((status = 200, description = "Audit log", body = ApiResponse<Page<AuditDto>>))
)]
async fn list_audit(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Page<AuditDto>> {
    let (limit, offset, page, per_page) = paging(q.page, q.per_page);
    let (rows, total) = db::admin::list_audit(&state.db, limit, offset).await?;
    ok(Page {
        items: rows
            .into_iter()
            .map(|r| AuditDto {
                id: r.id,
                admin_email: r.admin_email,
                action: r.action,
                target: r.target,
                detail: r.detail,
                created_at: r.created_at,
            })
            .collect(),
        total,
        page,
        per_page,
    })
}
