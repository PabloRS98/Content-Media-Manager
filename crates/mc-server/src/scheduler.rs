use chrono::{NaiveTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub name: String,
    pub last_run: Option<String>,
    pub last_status: String,
    pub last_message: String,
}

#[derive(Clone, Default)]
pub struct JobStatusRegistry {
    inner: Arc<Mutex<BTreeMap<String, JobRecord>>>,
}

impl JobStatusRegistry {
    pub fn record(&self, name: &str, status: &str, message: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(
                name.to_string(),
                JobRecord {
                    name: name.to_string(),
                    last_run: Some(Utc::now().to_rfc3339()),
                    last_status: status.to_string(),
                    last_message: message.to_string(),
                },
            );
        }
    }

    pub fn snapshot(&self) -> Vec<JobRecord> {
        self.inner
            .lock()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }
}

pub fn spawn_scheduler(state: AppState) -> Vec<JoinHandle<()>> {
    let settings = state.settings_snapshot();
    if !settings.enable_scheduler {
        info!("Scheduler desactivado por configuración");
        return vec![];
    }

    state.jobs.record(
        "backup_diario",
        "programado",
        "Programado a las 04:45 hora local",
    );
    state.jobs.record(
        "refresco_seguidos",
        "programado",
        "Cada 6 horas (series, anime, manga, podcasts)",
    );
    state.jobs.record(
        "sync_steam",
        "programado",
        "Según toggle en settings_kv (cada 12 h)",
    );

    let mut handles = Vec::new();

    // 1. Backup diario rotativo (comprueba cada minuto si son las 04:45 local)
    {
        let st = state.clone();
        handles.push(tokio::spawn(async move {
            let mut last_backup_day: Option<String> = None;
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let cfg = st.settings_snapshot();
                let tz = Tz::from_str(&cfg.timezone).unwrap_or(chrono_tz::UTC);
                let now_local = Utc::now().with_timezone(&tz);
                let day_s = now_local.format("%Y-%m-%d").to_string();
                let target = NaiveTime::from_hms_opt(4, 45, 0).unwrap();
                if now_local.time() >= target
                    && last_backup_day.as_deref() != Some(day_s.as_str())
                    && now_local.time() < NaiveTime::from_hms_opt(5, 30, 0).unwrap()
                {
                    let bdir = st.backups_dir();
                    let keep = cfg.backup_keep;
                    match st.db.backup_daily(&bdir, keep) {
                        Ok(p) => {
                            last_backup_day = Some(day_s);
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            st.jobs
                                .record("backup_diario", "ok", &format!("Backup creado: {name}"));
                            info!("Backup diario creado: {}", p.display());
                        }
                        Err(e) => {
                            st.jobs
                                .record("backup_diario", "error", &format!("Error: {e}"));
                            warn!("Error en backup diario: {e}");
                        }
                    }
                }
            }
        }));
    }

    // 2. Refresco periódico de seguidos (cada 6h) + aviso Telegram agrupado
    {
        let st = state.clone();
        handles.push(tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
                let summary = refresh_following_once(&st).await;
                st.jobs.record("refresco_seguidos", "ok", &summary);
            }
        }));
    }

    // 3. Sync automático opcional de Steam (cada 12h si STEAM_AUTO_SYNC=1)
    {
        let st = state.clone();
        handles.push(tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(12 * 3600)).await;
                let enabled = st
                    .db
                    .with_conn(|c| mc_core::config::get_setting_kv(c, "STEAM_AUTO_SYNC"))
                    .ok()
                    .flatten()
                    .map(|v| matches!(v.as_str(), "1" | "true" | "yes"))
                    .unwrap_or(false);
                if !enabled {
                    st.jobs
                        .record("sync_steam", "omitido", "Auto-sync desactivado");
                    continue;
                }
                let cfg = st.settings_snapshot();
                if cfg.steam_api_key.is_empty() || cfg.steam_id.is_empty() {
                    st.jobs.record(
                        "sync_steam",
                        "omitido",
                        "Falta STEAM_API_KEY o STEAM_ID",
                    );
                    continue;
                }
                match mc_core::providers::steam_user::fetch_owned_games(
                    &cfg.steam_api_key,
                    &cfg.steam_id,
                )
                .await
                {
                    Ok(games) => {
                        let msg = format!("Sincronizados {} juegos de Steam", games.len());
                        st.jobs.record("sync_steam", "ok", &msg);
                    }
                    Err(e) => {
                        st.jobs
                            .record("sync_steam", "error", &format!("Error Steam: {e}"));
                    }
                }
            }
        }));
    }

    handles
}

async fn refresh_following_once(state: &AppState) -> String {
    let cfg = state.settings_snapshot();
    let users = state
        .db
        .with_conn(mc_core::repo::list_usuarios)
        .unwrap_or_default();
    let multi_user = users.len() > 1;
    let mut refreshed = 0usize;
    let mut notified_groups: Vec<String> = Vec::new();

    for u in users {
        let items = state
            .db
            .with_conn(|c| {
                mc_core::repo::query_catalog(
                    c,
                    u.id,
                    &mc_core::repo::CatalogQuery {
                        media_types: vec![
                            mc_core::models::MediaType::Serie,
                            mc_core::models::MediaType::Anime,
                            mc_core::models::MediaType::Podcast,
                        ],
                        include_statuses: vec![
                            mc_core::models::MediaStatus::EnProgreso,
                            mc_core::models::MediaStatus::AlDia,
                        ],
                        per_page: 200,
                        page: 1,
                        ..Default::default()
                    },
                )
            })
            .map(|p| p.items)
            .unwrap_or_default();

        for it in items {
            let new_eps = if it.media_type == mc_core::models::MediaType::Podcast {
                if let (Some(src), Some(ext)) = (
                    it.external_source.as_deref(),
                    it.external_id.as_deref(),
                ) {
                    if src == "rss" {
                        mc_core::providers::itunes_rss::fetch_and_parse_feed(ext)
                            .await
                            .ok()
                            .map(|pf| pf.episodes)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(eps) = new_eps {
                let before = state
                    .db
                    .with_conn(|c| mc_core::repo::list_episodes(c, it.id))
                    .map(|v| v.len())
                    .unwrap_or(0);
                let _ = state
                    .db
                    .with_conn(|c| mc_core::repo::upsert_episodes(c, it.id, &eps));
                let after = state
                    .db
                    .with_conn(|c| mc_core::repo::list_episodes(c, it.id))
                    .map(|v| v.len())
                    .unwrap_or(before);
                refreshed += 1;
                if after > before {
                    let delta = after - before;
                    let prefix = if multi_user {
                        format!("[{}] ", u.nombre)
                    } else {
                        String::new()
                    };
                    notified_groups.push(format!("{prefix}{} (+{} ep.)", it.title, delta));
                }
            }
        }

        if !notified_groups.is_empty() && !cfg.telegram_bot_token.is_empty() {
            let chat_id = u
                .telegram_chat_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&cfg.telegram_chat_id);
            if !chat_id.is_empty() {
                let text = format!(
                    "Media Catalog — Nuevos episodios:\n{}",
                    notified_groups.join("\n")
                );
                let _ = mc_core::providers::telegram::send_message(
                    &cfg.telegram_bot_token,
                    chat_id,
                    &text,
                )
                .await;
            }
        }
    }

    format!(
        "Refrescados {refreshed} seguidos, {} novedades",
        notified_groups.len()
    )
}
