use mc_core::config::{AppSettings, BootstrapConfig, ConnectionMode};
use mc_core::db::Database;
use mc_server::{build_app, build_state, scheduler};
use std::fs;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::info;

pub enum LaunchTarget {
    LocalServer {
        addr: SocketAddr,
        url: String,
        db: Database,
        shutdown_tx: Option<oneshot::Sender<()>>,
        task: JoinHandle<()>,
    },
    RemoteUrl {
        url: String,
    },
}

impl LaunchTarget {
    pub fn url(&self) -> &str {
        match self {
            LaunchTarget::LocalServer { url, .. } => url,
            LaunchTarget::RemoteUrl { url } => url,
        }
    }

    pub fn db(&self) -> Option<&Database> {
        match self {
            LaunchTarget::LocalServer { db, .. } => Some(db),
            LaunchTarget::RemoteUrl { .. } => None,
        }
    }

    pub async fn shutdown(self) {
        if let LaunchTarget::LocalServer {
            shutdown_tx, task, ..
        } = self
        {
            if let Some(tx) = shutdown_tx {
                let _ = tx.send(());
            }
            let _ = task.await;
        }
    }
}

/// Construye `AppSettings` a partir de `BootstrapConfig`, respetando variables de entorno
/// para claves de API y asegurando que los directorios de datos y backups existan.
pub fn build_settings_from_bootstrap(bootstrap: &BootstrapConfig) -> Result<AppSettings, String> {
    let mut settings = AppSettings::from_env();
    settings.data_dir = bootstrap.data_dir.clone();
    settings.backups_dir = bootstrap.backups_dir.clone();
    settings.db_path = bootstrap
        .data_dir
        .join("media.db")
        .to_string_lossy()
        .to_string();

    fs::create_dir_all(&settings.data_dir).map_err(|e| {
        format!(
            "No se pudo crear data_dir {}: {e}",
            settings.data_dir.display()
        )
    })?;
    fs::create_dir_all(&settings.backups_dir).map_err(|e| {
        format!(
            "No se pudo crear backups_dir {}: {e}",
            settings.backups_dir.display()
        )
    })?;

    Ok(settings)
}

pub fn normalize_remote_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// Arranca `mc-server` en `127.0.0.1:0` (puerto efímero real) en modo `Local` o `SyncDocker`,
/// o devuelve la URL remota en modo `RemoteDocker`.
pub async fn start_from_bootstrap(bootstrap: &BootstrapConfig) -> Result<LaunchTarget, String> {
    match &bootstrap.connection_mode {
        ConnectionMode::RemoteDocker { url } => {
            let normalized = normalize_remote_url(url);
            if normalized.is_empty() {
                return Err("La URL de RemoteDocker está vacía".to_string());
            }
            Ok(LaunchTarget::RemoteUrl { url: normalized })
        }
        ConnectionMode::Local | ConnectionMode::SyncDocker { .. } => {
            let settings = build_settings_from_bootstrap(bootstrap)?;
            let state = build_state(settings, bootstrap.clone())
                .map_err(|e| format!("Error iniciando estado de mc-server: {e}"))?;
            let db = state.db.clone();
            let _scheduler_handles = scheduler::spawn_scheduler(state.clone());
            let app = build_app(state).await;

            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|e| format!("Error en TcpListener::bind(127.0.0.1:0): {e}"))?;
            let addr = listener
                .local_addr()
                .map_err(|e| format!("Error leyendo local_addr: {e}"))?;
            let url = format!("http://{addr}");

            let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
            info!("mc-desktop servidor local embebido en {url}");

            let task = tokio::spawn(async move {
                let server = axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                });
                if let Err(e) = server.await {
                    tracing::error!("Error en mc-server embebido: {e}");
                }
            });

            Ok(LaunchTarget::LocalServer {
                addr,
                url,
                db,
                shutdown_tx: Some(shutdown_tx),
                task,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn local_mode_starts_on_ephemeral_port_and_serves_salud() {
        let dir = tempdir().unwrap();
        let bs = BootstrapConfig {
            data_dir: dir.path().to_path_buf(),
            backups_dir: dir.path().join("backups"),
            connection_mode: ConnectionMode::Local,
            minimize_to_tray: true,
            autostart: false,
            game_tracker_enabled: false,
        };

        let target = start_from_bootstrap(&bs).await.expect("launch local");
        let url = target.url().to_string();
        assert!(url.starts_with("http://127.0.0.1:"));

        let resp = reqwest::get(format!("{url}/salud"))
            .await
            .expect("GET /salud");
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.expect("json");
        assert_eq!(body["status"], "ok");

        target.shutdown().await;
    }

    #[tokio::test]
    async fn remote_docker_mode_returns_normalized_url() {
        let dir = tempdir().unwrap();
        let bs = BootstrapConfig {
            data_dir: dir.path().to_path_buf(),
            backups_dir: dir.path().join("backups"),
            connection_mode: ConnectionMode::RemoteDocker {
                url: "https://media.example.com/  ".to_string(),
            },
            minimize_to_tray: true,
            autostart: false,
            game_tracker_enabled: false,
        };

        let target = start_from_bootstrap(&bs).await.expect("launch remote");
        assert_eq!(target.url(), "https://media.example.com");
        assert!(target.db().is_none());
    }
}
