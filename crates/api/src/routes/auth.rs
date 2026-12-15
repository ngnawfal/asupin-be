//! Register / login / Google / refresh / logout (SCR-01).

use std::collections::BTreeSet;

use axum::{extract::State, http::StatusCode};
use chrono::{Duration, NaiveDate, Utc};
use domain::{
    medical::active_rule_keys,
    nutrition::{Activity, Gender, Goal},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;
use validator::Validate;

use crate::{
    auth::{google::GoogleClaims, password, tokens},
    client_ip::ClientIp,
    ctx::{build_profile_write, DEFAULT_TZ},
    error::AppError,
    response::{created, ok, ApiResponse, ApiResult, ApiResultStatus},
    state::AppState,
    validation::ValidatedJson,
};
use db::users::{NewAccount, RegisterError};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(register))
        .routes(routes!(guest))
        .routes(routes!(login))
        .routes(routes!(google_login))
        .routes(routes!(refresh))
        .routes(routes!(logout))
}

// ---- DTOs ------------------------------------------------------------------------------------

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RegisterRequest {
    #[validate(length(min = 1, max = 100, message = "wajib diisi (maks 100 karakter)"))]
    #[schema(example = "Nawfal")]
    pub name: String,
    #[validate(email(message = "format email tidak valid"), length(max = 254))]
    #[schema(example = "nawfal@example.com")]
    pub email: String,
    #[validate(length(min = 8, max = 128, message = "minimal 8 karakter"))]
    #[schema(example = "rahasia123")]
    pub password: String,
    /// `YYYY-MM-DD`. The body fields (`birth_date`, `height_cm`, `weight_kg`, `gender`,
    /// `activity_level`) are all-or-nothing: send none of them to create the account first and
    /// fill the profile later with `/profile/nutri-setup` (`nutrition_targets` is then `null`).
    #[schema(example = "2005-03-14")]
    pub birth_date: Option<NaiveDate>,
    #[schema(example = 170)]
    pub height_cm: Option<f64>,
    #[schema(example = 65)]
    pub weight_kg: Option<f64>,
    pub gender: Option<Gender>,
    /// Code from `/meta/register-options`.
    pub activity_level: Option<Activity>,
    #[serde(default)]
    #[schema(example = json!(["gerd"]))]
    pub medical_conditions: Vec<String>,
    #[serde(default)]
    #[schema(example = json!(["peanut"]))]
    pub allergies: Vec<String>,
    /// Free text; stored only, never processed.
    #[validate(length(max = 500, message = "maks 500 karakter"))]
    #[schema(example = "sering pusing kalau telat makan")]
    pub other_conditions_note: Option<String>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct LoginRequest {
    #[validate(email(message = "format email tidak valid"))]
    pub email: String,
    #[validate(length(min = 1, message = "wajib diisi"))]
    pub password: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct GoogleLoginRequest {
    #[validate(length(min = 1, message = "wajib diisi"))]
    pub id_token: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RefreshRequest {
    #[validate(length(min = 1, message = "wajib diisi"))]
    pub refresh_token: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserDto {
    pub id: Uuid,
    pub name: Option<String>,
    pub email: String,
    /// `user` or `admin`.
    #[schema(example = "user")]
    pub role: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MacrosDto {
    pub carbs_g: i32,
    pub protein_g: i32,
    pub fat_g: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NutritionTargetsDto {
    #[schema(example = 1613)]
    pub bmr_kcal: i32,
    #[schema(example = 2217)]
    pub tdee_kcal: i32,
    #[schema(example = 2217)]
    pub target_kcal: i32,
    pub target_macros: MacrosDto,
}

impl From<&db::profile::Profile> for NutritionTargetsDto {
    fn from(p: &db::profile::Profile) -> Self {
        Self {
            bmr_kcal: p.bmr_kcal,
            tdee_kcal: p.tdee_kcal,
            target_kcal: p.target_kcal,
            target_macros: MacrosDto {
                carbs_g: p.target_carbs_g,
                protein_g: p.target_protein_g,
                fat_g: p.target_fat_g,
            },
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthData {
    pub access_token: String,
    pub refresh_token: String,
    /// Access-token lifetime in seconds.
    #[schema(example = 900)]
    pub expires_in: i64,
    pub user: UserDto,
    /// `null` when the account has no nutrition profile yet (call `/profile/nutri-setup`).
    pub nutrition_targets: Option<NutritionTargetsDto>,
    #[schema(example = json!(["avoid_spicy", "avoid_high_acid", "exclude_peanut"]))]
    pub medical_guard_rules: Vec<String>,
    /// Remark such as the under-18 cutting limit.
    pub notice: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenData {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

// ---- helpers ---------------------------------------------------------------------------------

async fn issue_tokens(state: &AppState, user_id: Uuid) -> Result<TokenData, AppError> {
    let access_token = state.jwt.issue_access(user_id)?;
    let (refresh_token, hash) = tokens::generate();
    let expires = Utc::now() + Duration::days(state.config.jwt_refresh_ttl_days);
    db::users::insert_refresh_token(&state.db, user_id, &hash, expires).await?;
    Ok(TokenData {
        access_token,
        refresh_token,
        expires_in: state.jwt.access_ttl_secs(),
    })
}

fn dedup(mut v: Vec<String>) -> Vec<String> {
    v.iter_mut().for_each(|s| *s = s.trim().to_lowercase());
    v.into_iter().collect::<BTreeSet<_>>().into_iter().collect()
}

async fn session_for(
    state: &AppState,
    user: &db::users::UserRow,
    notice: Option<String>,
) -> Result<AuthData, AppError> {
    let t = issue_tokens(state, user.id).await?;
    let profile = db::profile::get_profile(&state.db, user.id).await?;
    let medical = db::profile::get_medical(&state.db, user.id).await?;
    Ok(AuthData {
        access_token: t.access_token,
        refresh_token: t.refresh_token,
        expires_in: t.expires_in,
        user: UserDto {
            id: user.id,
            name: user.display_name.clone(),
            email: user.email.clone(),
            role: user.role.clone(),
        },
        nutrition_targets: profile.as_ref().map(NutritionTargetsDto::from),
        medical_guard_rules: active_rule_keys(&state.rules(), &medical),
        notice,
    })
}

/// `/auth/*`: 10 requests/minute/IP (plan §12).
fn limit_auth(state: &AppState, ip: &ClientIp) -> Result<(), AppError> {
    state.limiter.check(
        &format!("auth:{}", ip.0),
        state.config.auth_rate_limit_per_min,
        std::time::Duration::from_secs(60),
    )
}

// ---- handlers --------------------------------------------------------------------------------

/// Register. Either account only (name, email, password; the profile follows through
/// `/profile/nutri-setup`), or account + body profile + medical history in one transaction.
#[utoipa::path(
    post, path = "/auth/register", tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = 201, description = "Account created", body = ApiResponse<AuthData>),
        (status = 409, description = "Email already registered", body = crate::error::ErrorBody),
        (status = 422, description = "Validation error", body = crate::error::ErrorBody),
    )
)]
async fn register(
    State(state): State<AppState>,
    ip: ClientIp,
    ValidatedJson(req): ValidatedJson<RegisterRequest>,
) -> ApiResultStatus<AuthData> {
    limit_auth(&state, &ip)?;
    let conditions = dedup(req.medical_conditions.clone());
    let allergies = dedup(req.allergies.clone());

    // Account-only sign-up: the profile comes later through onboarding (`/profile/nutri-setup`).
    let body = (
        req.birth_date,
        req.height_cm,
        req.weight_kg,
        req.gender,
        req.activity_level,
    );
    let profile_part = match body {
        (None, None, None, None, None) => {
            if !conditions.is_empty() || !allergies.is_empty() {
                return Err(AppError::field(
                    "medical_conditions",
                    "isi bersama data tubuh, atau lewat /profile/nutri-setup",
                ));
            }
            None
        }
        (Some(birth), Some(height), Some(weight), Some(gender), Some(activity)) => {
            Some((birth, height, weight, gender, activity))
        }
        (birth, height, weight, gender, activity) => {
            let missing = [
                ("birth_date", birth.is_none()),
                ("height_cm", height.is_none()),
                ("weight_kg", weight.is_none()),
                ("gender", gender.is_none()),
                ("activity_level", activity.is_none()),
            ];
            return Err(AppError::fields(
                missing
                    .iter()
                    .filter(|(_, m)| *m)
                    .map(|(k, _)| (*k, "wajib diisi bersama data tubuh lainnya")),
            )
            .unwrap_or_else(|| AppError::field("birth_date", "data tubuh tidak lengkap")));
        }
    };

    let mut errs: Vec<(String, String)> = Vec::new();
    let bad_c = db::reference::unknown_conditions(&state.db, &conditions).await?;
    if !bad_c.is_empty() {
        errs.push((
            "medical_conditions".into(),
            format!("kode tidak dikenal: {}", bad_c.join(", ")),
        ));
    }
    let bad_a = db::reference::unknown_allergens(&state.db, &allergies).await?;
    if !bad_a.is_empty() {
        errs.push((
            "allergies".into(),
            format!("kode tidak dikenal: {}", bad_a.join(", ")),
        ));
    }

    let today = Utc::now().with_timezone(&DEFAULT_TZ).date_naive();
    let built = profile_part
        .map(|(birth, height, weight, gender, activity)| {
            build_profile_write(
                height,
                weight,
                birth,
                gender,
                activity,
                Goal::Maintain,
                db::DEFAULT_DAILY_BUDGET_IDR,
                req.other_conditions_note
                    .clone()
                    .filter(|n| !n.trim().is_empty()),
                today,
            )
        })
        .transpose();
    let built = match built {
        Ok(v) => v,
        Err(AppError::Validation(mut f)) => {
            f.extend(errs);
            return Err(AppError::Validation(f));
        }
        Err(e) => return Err(e),
    };
    if let Some(e) = AppError::fields(errs) {
        return Err(e);
    }

    let id = db::new_id();
    let account = NewAccount {
        id,
        email: req.email.trim().to_lowercase(),
        password_hash: Some(password::hash(req.password).await?),
        google_sub: None,
        display_name: Some(req.name.trim().to_string()),
    };
    let (result, notice) = match &built {
        Some((write, notice)) => (
            db::users::register(&state.db, &account, write, &conditions, &allergies).await,
            notice.clone(),
        ),
        None => (db::users::create_account(&state.db, &account).await, None),
    };
    match result {
        Ok(()) => {}
        Err(RegisterError::EmailTaken) => {
            return Err(AppError::Conflict("Email sudah terdaftar".into()));
        }
        Err(RegisterError::Db(e)) => return Err(e.into()),
    }
    if state.config.admin_emails.contains(&account.email) {
        db::users::promote_admins(&state.db, std::slice::from_ref(&account.email)).await?;
    }
    let user = db::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::Unauthorized)?;
    created(session_for(&state, &user, notice).await?)
}

/// Email + password login.
#[utoipa::path(
    post, path = "/auth/login", tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Logged in", body = ApiResponse<AuthData>),
        (status = 401, description = "Wrong credentials", body = crate::error::ErrorBody),
    )
)]
async fn login(
    State(state): State<AppState>,
    ip: ClientIp,
    ValidatedJson(req): ValidatedJson<LoginRequest>,
) -> ApiResult<AuthData> {
    limit_auth(&state, &ip)?;
    let user = db::users::find_by_email(&state.db, req.email.trim()).await?;
    let user = match user {
        Some(u) if u.password_hash.is_some() => {
            let hash = u.password_hash.clone().unwrap_or_default();
            if !password::verify(req.password, hash).await? {
                return Err(AppError::Unauthorized);
            }
            u
        }
        _ => {
            password::dummy_verify(req.password).await;
            return Err(AppError::Unauthorized);
        }
    };
    ok(session_for(&state, &user, None).await?)
}

/// Sign in (or up) with a Google ID token.
#[utoipa::path(
    post, path = "/auth/google", tag = "auth",
    request_body = GoogleLoginRequest,
    responses(
        (status = 200, description = "Logged in", body = ApiResponse<AuthData>),
        (status = 401, description = "Invalid Google token", body = crate::error::ErrorBody),
    )
)]
async fn google_login(
    State(state): State<AppState>,
    ip: ClientIp,
    ValidatedJson(req): ValidatedJson<GoogleLoginRequest>,
) -> ApiResult<AuthData> {
    limit_auth(&state, &ip)?;
    let GoogleClaims {
        sub, email, name, ..
    } = state.google.verify(&req.id_token).await?;
    let email = email.unwrap_or_default().to_lowercase();
    let user = if let Some(u) = db::users::find_by_google_sub(&state.db, &sub).await? {
        u
    } else if let Some(u) = db::users::find_by_email(&state.db, &email).await? {
        // Verified Google email matches an existing account: link it.
        db::users::link_google(&state.db, u.id, &sub).await?;
        u
    } else {
        let id = db::new_id();
        let email_for_admin = email.clone();
        db::users::create_account(
            &state.db,
            &NewAccount {
                id,
                email,
                password_hash: None,
                google_sub: Some(sub),
                display_name: name,
            },
        )
        .await
        .map_err(|e| match e {
            RegisterError::EmailTaken => AppError::Conflict("Email sudah terdaftar".into()),
            RegisterError::Db(e) => e.into(),
        })?;
        if state
            .config
            .admin_emails
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&email_for_admin))
        {
            let _ = db::users::promote_admins(&state.db, std::slice::from_ref(&email_for_admin)).await;
        }
        db::users::find_by_id(&state.db, id)
            .await?
            .ok_or(AppError::Unauthorized)?
    };
    ok(session_for(&state, &user, None).await?)
}

/// Rotates a refresh token (single use) and returns a new token pair.
#[utoipa::path(
    post, path = "/auth/refresh", tag = "auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "New tokens", body = ApiResponse<TokenData>),
        (status = 401, description = "Unknown, used or expired refresh token", body = crate::error::ErrorBody),
    )
)]
async fn refresh(
    State(state): State<AppState>,
    ip: ClientIp,
    ValidatedJson(req): ValidatedJson<RefreshRequest>,
) -> ApiResult<TokenData> {
    limit_auth(&state, &ip)?;
    let hash = tokens::hash(&req.refresh_token);
    let user_id = db::users::consume_refresh_token(&state.db, &hash)
        .await?
        .ok_or(AppError::Unauthorized)?;
    ok(issue_tokens(&state, user_id).await?)
}

/// Revokes a refresh token. Idempotent.
#[utoipa::path(
    post, path = "/auth/logout", tag = "auth",
    request_body = RefreshRequest,
    responses((status = 204, description = "Logged out"))
)]
async fn logout(
    State(state): State<AppState>,
    ip: ClientIp,
    ValidatedJson(req): ValidatedJson<RefreshRequest>,
) -> Result<StatusCode, AppError> {
    limit_auth(&state, &ip)?;
    db::users::revoke_refresh_token(&state.db, &tokens::hash(&req.refresh_token)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sample profile for guests: a student with GERD and a peanut allergy, so every Medical Guard
/// behaviour is visible without filling in a form.
const GUEST_CONDITIONS: [&str; 1] = ["gerd"];
const GUEST_ALLERGIES: [&str; 1] = ["peanut"];
/// How long a guest account lives before the cleanup job deletes it.
pub const GUEST_TTL_HOURS: i64 = 24;

/// One-tap guest session: a fresh account with a sample profile (GERD + peanut allergy), no email
/// or password. Deleted automatically after 24 hours. Disabled unless `GUEST_ENABLED=true`.
#[utoipa::path(
    post, path = "/auth/guest", tag = "auth",
    responses(
        (status = 201, description = "Guest account created", body = ApiResponse<AuthData>),
        (status = 404, description = "Guest access is disabled", body = crate::error::ErrorBody),
        (status = 429, description = "Too many requests", body = crate::error::ErrorBody),
    )
)]
async fn guest(State(state): State<AppState>, ip: ClientIp) -> ApiResultStatus<AuthData> {
    if !state.config.guest_enabled {
        return Err(AppError::NotFound("Akses tamu"));
    }
    limit_auth(&state, &ip)?;
    let today = Utc::now().with_timezone(&DEFAULT_TZ).date_naive();
    let (write, _) = build_profile_write(
        170.0,
        60.0,
        NaiveDate::from_ymd_opt(2004, 6, 15).unwrap_or(today),
        Gender::Male,
        Activity::Moderate,
        Goal::Maintain,
        db::DEFAULT_DAILY_BUDGET_IDR,
        None,
        today,
    )?;
    let id = db::new_id();
    let account = NewAccount {
        id,
        email: format!("guest-{}@{}", id.simple(), db::users::GUEST_EMAIL_DOMAIN),
        password_hash: None,
        google_sub: None,
        display_name: Some("Tamu Asupin".to_string()),
    };
    let conditions: Vec<String> = GUEST_CONDITIONS.iter().map(|s| (*s).to_string()).collect();
    let allergies: Vec<String> = GUEST_ALLERGIES.iter().map(|s| (*s).to_string()).collect();
    match db::users::register(&state.db, &account, &write, &conditions, &allergies).await {
        Ok(()) => {}
        Err(RegisterError::EmailTaken) => {
            return Err(AppError::Conflict("Coba lagi".into()));
        }
        Err(RegisterError::Db(e)) => return Err(e.into()),
    }
    let user = db::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::Unauthorized)?;
    created(
        session_for(
            &state,
            &user,
            Some("Akun tamu: data dihapus otomatis dalam 24 jam.".into()),
        )
        .await?,
    )
}

/// Deletes expired guest accounts (and their scan images) once an hour.
pub fn spawn_guest_cleanup(state: &AppState) {
    if !state.config.guest_enabled {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            tick.tick().await;
            let ids = match db::users::expired_guest_ids(&state.db, GUEST_TTL_HOURS).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!(error = %e, "guest cleanup: lookup failed");
                    continue;
                }
            };
            for id in ids {
                match db::users::delete_account(&state.db, id).await {
                    Ok(keys) => {
                        if let Some(scanner) = state.scanner.as_ref() {
                            scanner.delete_images(&keys).await;
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, %id, "guest cleanup: delete failed"),
                }
            }
        }
    });
}
