use std::{sync::Arc, time::Duration};

use arc_swap::ArcSwap;
use domain::medical::RuleSet;
use sqlx::PgPool;

use crate::{
    auth::{google::GoogleVerifier, jwt::JwtKeys},
    config::Config,
    llm::Llm,
    ratelimit::RateLimiter,
    scan::Scanner,
};

/// Shared, cheaply clonable application state.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    /// Medical Guard rules, hot-swapped by [`AppState::spawn_rule_refresh`].
    pub rules: Arc<ArcSwap<RuleSet>>,
    pub jwt: Arc<JwtKeys>,
    pub google: Arc<GoogleVerifier>,
    pub http: reqwest::Client,
    /// `None` when food scan is disabled/unconfigured (`DETECTOR=none`).
    pub scanner: Option<Arc<Scanner>>,
    /// `None` unless `LLM_ENABLED=true` with an API key.
    pub llm: Option<Arc<Llm>>,
    pub limiter: Arc<RateLimiter>,
}

impl AppState {
    pub async fn new(config: Config, db: PgPool) -> anyhow::Result<Self> {
        let rules = db::reference::load_rules(&db).await?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        let scanner = Scanner::from_config(&config).await?.map(Arc::new);
        let llm = Llm::from_config(&config, http.clone()).map(Arc::new);
        Ok(Self {
            jwt: Arc::new(JwtKeys::new(&config.jwt_secret, config.jwt_access_ttl_min)),
            google: Arc::new(GoogleVerifier::new(
                http.clone(),
                config.google_client_ids.clone(),
            )),
            db,
            rules: Arc::new(ArcSwap::from_pointee(rules)),
            config: Arc::new(config),
            http,
            scanner,
            llm,
            limiter: Arc::new(RateLimiter::default()),
        })
    }

    /// Current Medical Guard rule set (cheap snapshot).
    pub fn rules(&self) -> Arc<RuleSet> {
        self.rules.load_full()
    }

    /// Reloads rules from the database every `every` (plan §6: every 10 minutes).
    pub fn spawn_rule_refresh(&self, every: Duration) {
        let (db, rules) = (self.db.clone(), self.rules.clone());
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            tick.tick().await;
            loop {
                tick.tick().await;
                match db::reference::load_rules(&db).await {
                    Ok(r) => rules.store(Arc::new(r)),
                    Err(e) => tracing::warn!(error = %e, "gagal memuat ulang guard_rules"),
                }
            }
        });
    }
}
