use std::time::Duration;

use api::{app::build_app, config::Config, state::AppState};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let json = std::env::var("LOG_FORMAT").is_ok_and(|v| v == "json");
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    if json {
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer().json())
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt::layer())
            .init();
    }

    let config = Config::from_env()?;
    let pool = db::pool::connect(&config.database_url, config.db_max_connections).await?;
    if config.run_migrations {
        db::pool::migrate(&pool).await?;
    }
    let promoted = db::users::promote_admins(&pool, &config.admin_emails).await?;
    if promoted > 0 {
        tracing::info!(promoted, "ADMIN_EMAILS: admin role granted");
    }
    let addr = format!("{}:{}", config.host, config.port);
    let state = AppState::new(config, pool).await?;
    state.spawn_rule_refresh(Duration::from_secs(600));
    api::scan::spawn_retention(&state, 90);
    api::routes::auth::spawn_guest_cleanup(&state);
    api::coverage::spawn_prewarm(&state);
    api::push::spawn_reminders(&state);

    let app = build_app(state);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "asupin api listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}
