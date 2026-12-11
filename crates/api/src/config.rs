//! Environment configuration (12-factor). See `.env.example`.

use std::{env, path::PathBuf, str::FromStr};

use anyhow::{bail, Context};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectorKind {
    /// Food scan disabled (endpoint answers 503).
    None,
    /// Python/Ultralytics sidecar over HTTP (plan §7.4).
    Http,
    /// In-process ONNX Runtime (requires the `onnx` feature of the `vision` crate).
    Onnx,
}

/// Wire format of the LLM API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmProvider {
    /// OpenAI-compatible `/chat/completions` (Groq, OpenAI, OpenRouter, ...).
    OpenAi,
    /// Anthropic `/v1/messages`.
    Anthropic,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub app_env: String,
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub db_max_connections: u32,
    pub jwt_secret: String,
    pub jwt_access_ttl_min: i64,
    pub jwt_refresh_ttl_days: i64,
    pub google_client_ids: Vec<String>,
    pub nearby_default_radius_m: u32,
    pub enable_docs: bool,
    pub docs_basic_user: String,
    pub docs_basic_password: String,
    pub cors_origins: Vec<String>,
    pub run_migrations: bool,
    /// Trust `X-Forwarded-For` (set only behind a proxy that overwrites it).
    pub trust_proxy: bool,
    /// `/auth/*` requests per minute per IP.
    pub auth_rate_limit_per_min: u32,
    // --- automatic area discovery (grab.nawf.dev Maps discovery + OpenStreetMap fallback)
    pub area_sync_enabled: bool,
    /// `POST /auth/guest`: one-tap demo accounts with a sample profile, deleted after 24 h.
    pub guest_enabled: bool,
    /// Accounts with these emails get the admin role (at startup and when they sign up).
    pub admin_emails: Vec<String>,
    /// Spool directory shared with the root-owned updater on the server (`requests/`, `state/`,
    /// `logs/`). Unset: the admin "Update aplikasi" page is read-only and writes answer 503.
    pub deploy_dir: Option<PathBuf>,
    /// VAPID private key (base64url, 32 bytes) for Web Push meal reminders; push is off without it.
    /// Generate once with `cargo run -p api --bin vapid_keygen` and keep it out of the repo.
    pub vapid_private_key: Option<String>,
    /// Contact URI sent with push requests (`mailto:` or `https:`).
    pub vapid_subject: String,
    /// `lat,lng` points discovered at startup and then daily, so a demo area is warm before the
    /// first visitor (`PREWARM_AREAS="-7.0526,110.4354;-6.9825,110.4093"`).
    pub prewarm_areas: Vec<(f64, f64)>,
    pub overpass_url: String,
    /// Discover an area only when fewer vendors than this are within the search radius.
    pub area_sync_min_vendors: i64,
    // --- food scan (plan §7)
    pub detector: DetectorKind,
    pub detector_url: Option<String>,
    pub model_path: Option<PathBuf>,
    pub model_labels: Option<PathBuf>,
    pub scan_conf_threshold: f32,
    /// Local directory used when no S3 endpoint is configured.
    pub scan_upload_dir: PathBuf,
    pub s3_endpoint: Option<String>,
    pub s3_bucket: Option<String>,
    pub s3_access_key: Option<String>,
    pub s3_secret_key: Option<String>,
    pub s3_region: String,
    // --- external GrabFood + Google Maps catalogue API (grab.nawf.dev)
    /// Base URL of the standalone `grab-api` service, e.g. `https://grab.nawf.dev`. Empty = disabled.
    pub grab_api_url: Option<String>,
    /// Optional Bearer token (`GRAB_API_TOKEN`) sent to `grab.nawf.dev`.
    pub grab_api_token: Option<String>,
    // --- optional LLM reason writer (plan §8.2)
    pub llm_enabled: bool,
    pub llm_provider: LlmProvider,
    pub llm_api_key: Option<String>,
    pub llm_model: String,
    pub llm_base_url: String,
}

fn var(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn parse<T: FromStr>(key: &str, default: T) -> anyhow::Result<T>
where
    T::Err: std::fmt::Display,
{
    match var(key) {
        None => Ok(default),
        Some(v) => v
            .trim()
            .parse()
            .map_err(|e| anyhow::anyhow!("{key}: nilai tidak valid ({e})")),
    }
}

fn list(key: &str) -> Vec<String> {
    var(key)
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Parses `"lat,lng;lat,lng"`; malformed entries are skipped.
pub fn parse_points(raw: &str) -> Vec<(f64, f64)> {
    raw.split(';')
        .filter_map(|p| {
            let (a, b) = p.split_once(',')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
        .collect()
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let app_env = var("APP_ENV").unwrap_or_else(|| "local".into());
        let detector = match var("DETECTOR").as_deref().unwrap_or("none") {
            "none" => DetectorKind::None,
            "http" => DetectorKind::Http,
            "onnx" => DetectorKind::Onnx,
            other => bail!("DETECTOR harus none|http|onnx, bukan {other}"),
        };
        let cfg = Config {
            enable_docs: parse("ENABLE_DOCS", app_env == "local")?,
            app_env,
            host: var("APP_HOST").unwrap_or_else(|| "0.0.0.0".into()),
            port: parse("APP_PORT", 8080)?,
            database_url: var("DATABASE_URL").context("DATABASE_URL wajib diisi")?,
            db_max_connections: parse("DB_MAX_CONNECTIONS", 10)?,
            jwt_secret: var("JWT_SECRET").context("JWT_SECRET wajib diisi")?,
            jwt_access_ttl_min: parse("JWT_ACCESS_TTL_MIN", 15)?,
            jwt_refresh_ttl_days: parse("JWT_REFRESH_TTL_DAYS", 30)?,
            google_client_ids: list("GOOGLE_CLIENT_IDS"),
            nearby_default_radius_m: parse("NEARBY_DEFAULT_RADIUS_M", 1500)?,
            docs_basic_user: var("DOCS_BASIC_USER").unwrap_or_default(),
            docs_basic_password: var("DOCS_BASIC_PASSWORD").unwrap_or_default(),
            cors_origins: list("CORS_ORIGINS"),
            run_migrations: parse("RUN_MIGRATIONS", true)?,
            trust_proxy: parse("TRUST_PROXY", false)?,
            auth_rate_limit_per_min: parse("AUTH_RATE_LIMIT_PER_MIN", 10)?,
            area_sync_enabled: parse("AREA_SYNC_ENABLED", false)?,
            guest_enabled: parse("GUEST_ENABLED", false)?,
            admin_emails: list("ADMIN_EMAILS")
                .into_iter()
                .map(|e| e.to_lowercase())
                .collect(),
            deploy_dir: var("DEPLOY_DIR").map(PathBuf::from),
            vapid_private_key: var("VAPID_PRIVATE_KEY"),
            vapid_subject: var("VAPID_SUBJECT").unwrap_or_else(|| "mailto:admin@asupin.id".into()),
            prewarm_areas: parse_points(var("PREWARM_AREAS").as_deref().unwrap_or("")),
            overpass_url: var("OVERPASS_URL")
                .unwrap_or_else(|| "https://overpass-api.de/api/interpreter,https://overpass.openstreetmap.fr/api/interpreter".into()),
            area_sync_min_vendors: parse("AREA_SYNC_MIN_VENDORS", 8)?,
            detector,
            detector_url: var("DETECTOR_URL"),
            model_path: var("MODEL_PATH").map(PathBuf::from),
            model_labels: var("MODEL_LABELS").map(PathBuf::from),
            scan_conf_threshold: parse("SCAN_CONF_THRESHOLD", 0.35)?,
            scan_upload_dir: var("SCAN_UPLOAD_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("./data/scans")),
            s3_endpoint: var("S3_ENDPOINT"),
            s3_bucket: var("S3_BUCKET"),
            s3_access_key: var("S3_ACCESS_KEY"),
            s3_secret_key: var("S3_SECRET_KEY"),
            s3_region: var("S3_REGION").unwrap_or_else(|| "auto".into()),
            grab_api_url: var("GRAB_API_URL"),
            grab_api_token: var("GRAB_API_TOKEN"),
            llm_enabled: parse("LLM_ENABLED", false)?,
            llm_provider: match var("LLM_PROVIDER").as_deref().unwrap_or("openai") {
                "openai" => LlmProvider::OpenAi,
                "anthropic" => LlmProvider::Anthropic,
                other => bail!("LLM_PROVIDER harus openai|anthropic, bukan {other}"),
            },
            llm_api_key: var("LLM_API_KEY"),
            llm_model: var("LLM_MODEL").unwrap_or_else(|| "llama-3.3-70b-versatile".into()),
            llm_base_url: var("LLM_BASE_URL")
                .unwrap_or_else(|| "https://api.groq.com/openai/v1".into()),
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn is_production(&self) -> bool {
        self.app_env == "production"
    }

    /// Startup guards: weak secrets and publicly exposed docs must not boot (plan §20.1b).
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.jwt_secret.len() < 32 {
            bail!("JWT_SECRET minimal 32 karakter");
        }
        if self.is_production() && self.enable_docs {
            bail!("ENABLE_DOCS=true ditolak saat APP_ENV=production");
        }
        if self.enable_docs
            && !self.app_env.eq("local")
            && (self.docs_basic_user.is_empty() || self.docs_basic_password.is_empty())
        {
            bail!("ENABLE_DOCS di luar lokal wajib DOCS_BASIC_USER dan DOCS_BASIC_PASSWORD");
        }
        Ok(())
    }

    /// Minimal config for tests (no env access).
    pub fn for_tests() -> Self {
        Config {
            app_env: "test".into(),
            host: "127.0.0.1".into(),
            port: 0,
            database_url: String::new(),
            db_max_connections: 5,
            jwt_secret: "test-secret-test-secret-test-secret-0123".into(),
            jwt_access_ttl_min: 15,
            jwt_refresh_ttl_days: 30,
            google_client_ids: vec![],
            nearby_default_radius_m: 1500,
            enable_docs: false,
            docs_basic_user: String::new(),
            docs_basic_password: String::new(),
            cors_origins: vec![],
            run_migrations: false,
            trust_proxy: false,
            auth_rate_limit_per_min: 10_000,
            area_sync_enabled: false,
            guest_enabled: false,
            admin_emails: vec![],
            deploy_dir: None,
            vapid_private_key: None,
            vapid_subject: "mailto:admin@asupin.id".into(),
            prewarm_areas: Vec::new(),
            overpass_url: "https://overpass-api.de/api/interpreter,https://overpass.openstreetmap.fr/api/interpreter".into(),
            area_sync_min_vendors: 8,
            detector: DetectorKind::None,
            detector_url: None,
            model_path: None,
            model_labels: None,
            scan_conf_threshold: 0.35,
            scan_upload_dir: PathBuf::from("./data/test-scans"),
            s3_endpoint: None,
            s3_bucket: None,
            s3_access_key: None,
            s3_secret_key: None,
            s3_region: "auto".into(),
            grab_api_url: None,
            grab_api_token: None,
            llm_enabled: false,
            llm_provider: LlmProvider::OpenAi,
            llm_api_key: None,
            llm_model: "llama-3.3-70b-versatile".into(),
            llm_base_url: "https://api.groq.com/openai/v1".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_refuses_public_docs() {
        let mut c = Config::for_tests();
        c.app_env = "production".into();
        c.enable_docs = true;
        assert!(c.validate().is_err());
        c.enable_docs = false;
        assert!(c.validate().is_ok());
    }

    #[test]
    fn parses_points_and_skips_garbage() {
        assert_eq!(
            parse_points("-7.05,110.43; -6.98 ,110.40;oops;1,"),
            vec![(-7.05, 110.43), (-6.98, 110.40)]
        );
        assert!(parse_points("").is_empty());
    }

    #[test]
    fn dev_docs_need_credentials_and_weak_secrets_are_rejected() {
        let mut c = Config::for_tests();
        c.app_env = "dev".into();
        c.enable_docs = true;
        assert!(c.validate().is_err());
        c.docs_basic_user = "u".into();
        c.docs_basic_password = "p".into();
        assert!(c.validate().is_ok());
        c.jwt_secret = "short".into();
        assert!(c.validate().is_err());
    }
}
