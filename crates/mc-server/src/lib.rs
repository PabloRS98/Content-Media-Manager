pub mod assets;
pub mod middleware;
pub mod routes;
pub mod scheduler;
pub mod templates;

use axum::{middleware as axum_mw, routing::get, Router};
use mc_core::auth::{session_secret, RateLimiter};
use mc_core::config::{AppSettings, BootstrapConfig};
use mc_core::db::Database;
use mc_core::Result;
use minijinja::Environment;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::net::TcpListener;
use tower_http::limit::RequestBodyLimitLayer;
use tracing::info;

use crate::scheduler::JobStatusRegistry;

#[derive(Debug, Clone, Default)]
pub struct CoverJobState {
    pub running: bool,
    pub total: usize,
    pub processed: usize,
    pub found_urls: usize,
    pub cached_webp: usize,
    pub finished: bool,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub settings: Arc<RwLock<AppSettings>>,
    pub bootstrap: Arc<RwLock<BootstrapConfig>>,
    pub session_secret: String,
    pub schema_version: String,
    pub rate_limiter: Arc<RateLimiter>,
    pub login_limiter: Arc<RateLimiter>,
    pub jinja: Arc<Environment<'static>>,
    pub jobs: JobStatusRegistry,
    pub cover_job: Arc<RwLock<CoverJobState>>,
}

impl AppState {
    pub fn settings_snapshot(&self) -> AppSettings {
        self.settings.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn update_settings(&self, new_settings: AppSettings) {
        if let Ok(mut g) = self.settings.write() {
            *g = new_settings;
        }
    }

    pub fn bootstrap_snapshot(&self) -> BootstrapConfig {
        self.bootstrap.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn update_bootstrap(&self, new_bs: BootstrapConfig) {
        if let Ok(mut g) = self.bootstrap.write() {
            *g = new_bs;
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.settings_snapshot().data_dir
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.settings_snapshot().backups_dir
    }

    pub fn render(&self, template: &str, ctx: serde_json::Value) -> axum::response::Response {
        templates::render_template(&self.jinja, template, ctx)
    }
}

pub fn build_state(mut config: AppSettings, bootstrap: BootstrapConfig) -> Result<AppState> {
    let backups_dir = config.backups_dir.clone();
    let db = Database::open(&config.db_path, Some(&backups_dir))?;
    db.with_conn(|c| config.apply_kv_overrides(c))?;
    let secret = db.with_conn(|c| session_secret(c, &config.secret_key))?;
    let jinja = Arc::new(templates::build_jinja_env());

    Ok(AppState {
        db,
        settings: Arc::new(RwLock::new(config)),
        bootstrap: Arc::new(RwLock::new(bootstrap)),
        session_secret: secret,
        schema_version: "2.0.0".to_string(),
        rate_limiter: Arc::new(RateLimiter::default()),
        login_limiter: Arc::new(RateLimiter::default()),
        jinja,
        jobs: JobStatusRegistry::default(),
        cover_job: Arc::new(RwLock::new(CoverJobState::default())),
    })
}

pub async fn build_app(state: AppState) -> Router {
    Router::new()
        .route("/salud", get(routes::home::salud))
        .route("/static/{*path}", get(assets::serve_static))
        .route("/covers/{filename}", get(assets::serve_cover))
        .merge(routes::router())
        .layer(RequestBodyLimitLayer::new(32 * 1024 * 1024))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::session_middleware,
        ))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::csrf_middleware,
        ))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::basic_auth_middleware,
        ))
        .layer(axum_mw::from_fn(middleware::security_headers_middleware))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            middleware::host_allowed_middleware,
        ))
        .with_state(state)
}

pub async fn serve(
    bind_addr: SocketAddr,
    config: AppSettings,
    bootstrap: BootstrapConfig,
) -> Result<()> {
    let state = build_state(config, bootstrap)?;
    let _scheduler_handles = scheduler::spawn_scheduler(state.clone());
    let app = build_app(state).await;
    let listener = TcpListener::bind(bind_addr).await?;
    let actual_addr = listener.local_addr()?;
    info!("Media Catalog v2.0 escuchando en http://{actual_addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
