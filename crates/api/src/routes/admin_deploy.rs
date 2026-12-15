//! "Update aplikasi" in the admin panel. The API never runs deploy commands itself: it queues a
//! request file in `DEPLOY_DIR` for the root-owned updater on the server and reads back the state
//! files the updater writes. Layout (all JSON is written atomically by its owner):
//!
//! - `requests/<id>`: trigger file (the updater's systemd path unit watches this directory)
//! - `jobs/<id>.json`: the job; created `queued` by the API, then updated by the updater
//! - `logs/<id>.log`: updater output for that job
//! - `state/current.json`, `state/branches.json`, `state/services.json`: written by the updater

use std::{
    io::Write,
    path::{Path as FsPath, PathBuf},
    sync::OnceLock,
};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rand::Rng;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::admin::audit_now;
use crate::{
    auth::AdminUser,
    error::AppError,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

/// Jobs older than this that never finished are treated as abandoned (updater crashed).
const STALE_AFTER_MIN: i64 = 60;
const HISTORY: usize = 10;
const LOG_LINES: usize = 400;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(system))
        .routes(routes!(request_deploy))
        .routes(routes!(request_rollback))
        .routes(routes!(refresh_branches))
        .routes(routes!(job_log))
}

// ---- DTOs ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DeployedVersion {
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub deployed_at: Option<DateTime<Utc>>,
    pub previous_commit: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct CurrentVersions {
    pub fe: Option<DeployedVersion>,
    pub be: Option<DeployedVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BranchDto {
    pub name: String,
    pub commit: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct Repos {
    pub fe: Option<String>,
    pub be: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct Branches {
    #[serde(default)]
    pub fe: Vec<BranchDto>,
    #[serde(default)]
    pub be: Vec<BranchDto>,
    pub fe_error: Option<String>,
    pub be_error: Option<String>,
    pub refreshed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    #[schema(ignore)]
    pub repos: Repos,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServiceState {
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobStep {
    pub name: String,
    /// `pending` | `running` | `done` | `failed` | `skipped`
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeployJob {
    pub id: String,
    /// `deploy` | `rollback` | `branches`
    pub action: String,
    /// `fe` | `be` | `both` (`both` also for `branches`)
    pub target: String,
    pub fe_branch: Option<String>,
    pub be_branch: Option<String>,
    pub requested_by: String,
    pub requested_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    /// `queued` | `running` | `success` | `failed`
    pub state: String,
    #[serde(default)]
    pub steps: Vec<JobStep>,
    pub message: Option<String>,
}

impl DeployJob {
    fn is_open(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running")
            && Utc::now() - self.requested_at < ChronoDuration::minutes(STALE_AFTER_MIN)
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeployInfo {
    pub enabled: bool,
    pub repos: Repos,
    pub current: CurrentVersions,
    pub branches: Branches,
    pub services: Vec<ServiceState>,
    pub job: Option<DeployJob>,
    pub history: Vec<DeployJob>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApiInfo {
    pub version: &'static str,
    /// Git commit the binary was built from (`ASUPIN_GIT_SHA` at build time).
    pub commit: Option<&'static str>,
    pub started_at: DateTime<Utc>,
    pub uptime_s: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Features {
    pub guest: bool,
    pub push: bool,
    pub assistant: bool,
    pub scanner: bool,
    pub grab: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SystemData {
    pub api: ApiInfo,
    pub features: Features,
    pub deploy: DeployInfo,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeployRequest {
    /// `fe` | `be` | `both`
    pub target: String,
    pub fe_branch: Option<String>,
    pub be_branch: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RollbackRequest {
    /// `fe` | `be`
    pub target: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct JobLog {
    pub id: String,
    pub state: String,
    pub lines: Vec<String>,
}

// ---- spool helpers ---------------------------------------------------------------------------

fn deploy_dir(state: &AppState) -> Option<&FsPath> {
    state.config.deploy_dir.as_deref()
}

fn require_dir(state: &AppState) -> Result<&FsPath, AppError> {
    deploy_dir(state)
        .ok_or_else(|| AppError::Unavailable("updater belum dipasang di server".into()))
}

async fn read_json<T: DeserializeOwned>(path: PathBuf) -> Option<T> {
    let bytes = tokio::fs::read(&path).await.ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "deploy state unreadable");
            None
        }
    }
}

/// Newest jobs first (ids start with a UTC timestamp, so names sort chronologically).
async fn recent_jobs(dir: &FsPath, n: usize) -> Vec<DeployJob> {
    let mut names = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(dir.join("jobs")).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            if let Some(name) = e.file_name().to_str().and_then(|n| n.strip_suffix(".json")) {
                names.push(name.to_string());
            }
        }
    }
    names.sort_unstable_by(|a, b| b.cmp(a));
    let mut jobs = Vec::new();
    for name in names.into_iter().take(n) {
        if let Some(job) =
            read_json::<DeployJob>(dir.join("jobs").join(format!("{name}.json"))).await
        {
            jobs.push(job);
        }
    }
    jobs
}

/// Writes `path` atomically using a staging dir outside `requests/` so the systemd-triggered
/// updater never deletes an in-flight `.tmp` file as a stray entry.
fn write_atomic(staging_dir: &FsPath, path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(staging_dir)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp = staging_dir.join(format!("{name}.tmp"));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(tmp, path)
}

fn enqueue_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn valid_job_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn steps(action: &str, target: &str) -> Vec<JobStep> {
    let names: Vec<&str> = match (action, target) {
        ("branches", _) => vec!["Muat daftar branch", "Cek layanan"],
        ("rollback", "fe") => vec!["Kembalikan build FE", "Mulai ulang FE", "Cek kesehatan FE"],
        ("rollback", _) => vec!["Kembalikan binary BE", "Mulai ulang BE", "Cek kesehatan BE"],
        (_, t) => {
            let mut v = Vec::new();
            if t == "fe" || t == "both" {
                v.extend([
                    "Ambil kode FE",
                    "Build FE",
                    "Pasang versi FE",
                    "Cek kesehatan FE",
                ]);
            }
            if t == "be" || t == "both" {
                v.extend([
                    "Ambil kode BE",
                    "Build BE",
                    "Pasang versi BE",
                    "Cek kesehatan BE",
                ]);
            }
            v
        }
    };
    names
        .into_iter()
        .map(|name| JobStep {
            name: name.into(),
            state: "pending".into(),
        })
        .collect()
}

/// Creates the job file, then the trigger file (in that order, so the updater always finds the
/// job it is woken for). Fails with 409 while another job is queued or running.
async fn enqueue(
    state: &AppState,
    admin: &AdminUser,
    action: &str,
    target: &str,
    fe_branch: Option<String>,
    be_branch: Option<String>,
) -> Result<DeployJob, AppError> {
    let dir = require_dir(state)?;
    let _guard = enqueue_lock().lock().await;
    if recent_jobs(dir, 3).await.iter().any(DeployJob::is_open) {
        return Err(AppError::Conflict(
            "Masih ada update yang berjalan. Tunggu sampai selesai.".into(),
        ));
    }
    let now = Utc::now();
    let id = format!(
        "{}-{:04x}",
        now.format("%Y%m%dT%H%M%SZ"),
        rand::thread_rng().gen::<u16>()
    );
    let job = DeployJob {
        id: id.clone(),
        action: action.into(),
        target: target.into(),
        fe_branch,
        be_branch,
        requested_by: admin.email.clone(),
        requested_at: now,
        started_at: None,
        finished_at: None,
        state: "queued".into(),
        steps: steps(action, target),
        message: None,
    };
    let bytes = serde_json::to_vec_pretty(&job).map_err(anyhow::Error::from)?;
    let (jobs, requests, staging) = (dir.join("jobs"), dir.join("requests"), dir.join(".tmp"));
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        std::fs::create_dir_all(&jobs)?;
        std::fs::create_dir_all(&requests)?;
        write_atomic(&staging, &jobs.join(format!("{id}.json")), &bytes)?;
        write_atomic(&staging, &requests.join(&id), id.as_bytes())
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(|e| AppError::Unavailable(format!("gagal menulis permintaan update: {e}")))?;
    Ok(job)
}

// ---- handlers --------------------------------------------------------------------------------

/// API version, feature flags, and the deploy state (current versions, branches, jobs).
#[utoipa::path(
    get, path = "/admin/system", tag = "admin", security(("bearer" = [])),
    responses((status = 200, description = "System", body = ApiResponse<SystemData>))
)]
async fn system(State(state): State<AppState>, _admin: AdminUser) -> ApiResult<SystemData> {
    let deploy = match deploy_dir(&state) {
        Some(dir) => {
            let branches: Branches = read_json(dir.join("state/branches.json"))
                .await
                .unwrap_or_default();
            let history = recent_jobs(dir, HISTORY).await;
            DeployInfo {
                enabled: true,
                repos: branches.repos.clone(),
                current: read_json(dir.join("state/current.json"))
                    .await
                    .unwrap_or_default(),
                services: read_json(dir.join("state/services.json"))
                    .await
                    .unwrap_or_default(),
                branches,
                job: history.first().cloned(),
                history,
            }
        }
        None => DeployInfo {
            enabled: false,
            repos: Repos::default(),
            current: CurrentVersions::default(),
            branches: Branches::default(),
            services: Vec::new(),
            job: None,
            history: Vec::new(),
        },
    };
    let cfg = &state.config;
    ok(SystemData {
        api: ApiInfo {
            version: env!("CARGO_PKG_VERSION"),
            commit: option_env!("ASUPIN_GIT_SHA"),
            started_at: state.started_at,
            uptime_s: (Utc::now() - state.started_at).num_seconds(),
        },
        features: Features {
            guest: cfg.guest_enabled,
            push: crate::push::public_key(&state).is_some(),
            assistant: state.llm.is_some(),
            scanner: state.scanner.is_some(),
            grab: state.grab.is_some(),
        },
        deploy,
    })
}

/// Queue an update of the front end, back end or both from the chosen branches.
#[utoipa::path(
    post, path = "/admin/deploy", tag = "admin", security(("bearer" = [])),
    request_body = DeployRequest,
    responses(
        (status = 202, description = "Queued", body = ApiResponse<DeployJob>),
        (status = 409, description = "Another job is running", body = crate::error::ErrorBody),
        (status = 503, description = "Updater not installed", body = crate::error::ErrorBody),
    )
)]
async fn request_deploy(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(req): Json<DeployRequest>,
) -> Result<(StatusCode, Json<ApiResponse<DeployJob>>), AppError> {
    let dir = require_dir(&state)?;
    let (fe, be) = match req.target.as_str() {
        "fe" => (true, false),
        "be" => (false, true),
        "both" => (true, true),
        _ => return Err(AppError::field("target", "harus fe, be, atau both")),
    };
    let branches: Branches = read_json(dir.join("state/branches.json"))
        .await
        .unwrap_or_default();
    let pick = |want: bool,
                name: &Option<String>,
                list: &[BranchDto],
                field: &str|
     -> Result<Option<String>, AppError> {
        if !want {
            return Ok(None);
        }
        let name = name.as_deref().map(str::trim).unwrap_or_default();
        if name.is_empty() {
            return Err(AppError::field(field, "pilih branch"));
        }
        if !list.iter().any(|b| b.name == name) {
            return Err(AppError::field(
                field,
                "branch tidak ada di daftar; muat ulang daftar branch",
            ));
        }
        Ok(Some(name.to_string()))
    };
    let fe_branch = pick(fe, &req.fe_branch, &branches.fe, "fe_branch")?;
    let be_branch = pick(be, &req.be_branch, &branches.be, "be_branch")?;
    let job = enqueue(&state, &admin, "deploy", &req.target, fe_branch, be_branch).await?;
    audit_now(
        &state,
        &admin,
        "deploy.request",
        Some(format!("job:{}", job.id)),
        json!({ "target": job.target, "fe_branch": job.fe_branch, "be_branch": job.be_branch }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(ApiResponse::new(job))))
}

/// Restore the previous front-end build or back-end binary.
#[utoipa::path(
    post, path = "/admin/deploy/rollback", tag = "admin", security(("bearer" = [])),
    request_body = RollbackRequest,
    responses(
        (status = 202, description = "Queued", body = ApiResponse<DeployJob>),
        (status = 409, description = "Another job is running", body = crate::error::ErrorBody),
    )
)]
async fn request_rollback(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(req): Json<RollbackRequest>,
) -> Result<(StatusCode, Json<ApiResponse<DeployJob>>), AppError> {
    if req.target != "fe" && req.target != "be" {
        return Err(AppError::field("target", "harus fe atau be"));
    }
    let job = enqueue(&state, &admin, "rollback", &req.target, None, None).await?;
    audit_now(
        &state,
        &admin,
        "deploy.rollback",
        Some(format!("job:{}", job.id)),
        json!({ "target": job.target }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(ApiResponse::new(job))))
}

/// Refresh the branch lists of both repositories and the service states.
#[utoipa::path(
    post, path = "/admin/deploy/branches", tag = "admin", security(("bearer" = [])),
    responses(
        (status = 202, description = "Queued", body = ApiResponse<DeployJob>),
        (status = 409, description = "Another job is running", body = crate::error::ErrorBody),
    )
)]
async fn refresh_branches(
    State(state): State<AppState>,
    admin: AdminUser,
) -> Result<(StatusCode, Json<ApiResponse<DeployJob>>), AppError> {
    let job = enqueue(&state, &admin, "branches", "both", None, None).await?;
    audit_now(
        &state,
        &admin,
        "deploy.refresh_branches",
        Some(format!("job:{}", job.id)),
        json!({}),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(ApiResponse::new(job))))
}

/// The last 400 lines of a job's log.
#[utoipa::path(
    get, path = "/admin/deploy/jobs/{id}/log", tag = "admin", security(("bearer" = [])),
    params(("id" = String, Path, description = "Job id")),
    responses((status = 200, description = "Log", body = ApiResponse<JobLog>))
)]
async fn job_log(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> ApiResult<JobLog> {
    let dir = require_dir(&state)?;
    if !valid_job_id(&id) {
        return Err(AppError::NotFound("Job"));
    }
    let job: DeployJob = read_json(dir.join("jobs").join(format!("{id}.json")))
        .await
        .ok_or(AppError::NotFound("Job"))?;
    let text = tokio::fs::read_to_string(dir.join("logs").join(format!("{id}.log")))
        .await
        .unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let lines = all[all.len().saturating_sub(LOG_LINES)..]
        .iter()
        .map(|l| l.to_string())
        .collect();
    ok(JobLog {
        id,
        state: job.state,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_ids_cannot_escape_the_spool_directory() {
        assert!(valid_job_id("20261211T091500Z-ab12"));
        assert!(!valid_job_id("../../etc/passwd"));
        assert!(!valid_job_id("a/b"));
        assert!(!valid_job_id(""));
    }

    #[test]
    fn deploy_steps_follow_the_target() {
        assert_eq!(steps("deploy", "fe").len(), 4);
        assert_eq!(steps("deploy", "both").len(), 8);
        assert_eq!(steps("rollback", "be")[0].name, "Kembalikan binary BE");
    }
}
