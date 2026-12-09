mod balancer;
mod config;
mod db;
mod models;
mod pod_manager;
mod port_hooks;
mod routes;
mod samples;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tracing::info;

use crate::balancer::{LoadBalancerRegistry, RateLimiterRegistry};
use crate::config::Config;
use crate::db::init_database;
use crate::pod_manager::PodManager;
use crate::port_hooks::ensure_hooks_ready;
use crate::routes::{build_api_router, AppState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "polyserve_backend2=info,tower_http=warn".into()),
        )
        .init();

    let cfg = Config::from_env();
    ensure_hooks_ready(&cfg.hooks_dir);

    let db_handle = Arc::new(init_database(&cfg).await?);
    let lb = Arc::new(LoadBalancerRegistry::new());
    let rl = Arc::new(RateLimiterRegistry::new());
    let pm = Arc::new(PodManager::new(cfg.clone(), db_handle.pool.clone(), lb, rl));

    pm.sync_on_startup().await?;

    // Background health-check & pod metrics loop
    let pm_hc = pm.clone();
    let interval_sec = cfg.health_check_interval_sec;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_sec));
        loop {
            ticker.tick().await;
            pm_hc.run_health_check_cycle().await;
        }
    });

    let state = Arc::new(AppState {
        pm: pm.clone(),
        db_mode: db_handle.mode.clone(),
        db_uri_masked: db_handle.uri_masked.clone(),
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let mut app = build_api_router(state).layer(cors);
    if cfg.frontend_dist.exists() {
        info!("Serving React dashboard from {:?}", cfg.frontend_dist);
        app = app.fallback_service(ServeDir::new(&cfg.frontend_dist));
    }

    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port).parse()?;
    info!(
        "PolyServe Rust Backend2 listening on http://{} (Swagger UI: http://localhost:{}/docs)",
        addr, cfg.port
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal(pm.clone(), db_handle.clone()))
    .await?;

    Ok(())
}

async fn shutdown_signal(pm: Arc<PodManager>, db: Arc<db::DatabaseHandle>) {
    let _ = tokio::signal::ctrl_c().await;
    info!("Shutdown signal received. Stopping managed Pods and PostgreSQL...");
    pm.shutdown_all_pods().await;
    db.shutdown_embedded();
}
