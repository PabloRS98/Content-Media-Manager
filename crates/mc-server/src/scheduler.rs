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
                            st.jobs.record(
                                "backup_diario",
                                "ok",
                                &format!("Backup creado: {name}"),
                            );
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
                    st.jobs
                        .record("sync_steam", "omitido", "Falta STEAM_API_KEY o STEAM_ID");
                    continue;
                }
                let users = st
                    .db
                    .with_conn(mc_core::repo::list_usuarios)
                    .unwrap_or_default();
                let mut total_created = 0usize;
                let mut total_updated = 0usize;
                let mut last_err: Option<String> = None;
                let data_dir = st.data_dir();
                for u in users {
                    match crate::routes::tools::sync_steam_library_for_user(
                        &st.db,
                        &data_dir,
                        u.id,
                        &cfg.steam_api_key,
                        &cfg.steam_id,
                    )
                    .await
                    {
                        Ok(rep) => {
                            total_created += rep.created;
                            total_updated += rep.updated;
                        }
                        Err(e) => {
                            last_err = Some(e.to_string());
                        }
                    }
                }
                if let Some(err) = last_err {
                    st.jobs
                        .record("sync_steam", "error", &format!("Error Steam: {err}"));
                } else {
                    let msg = format!(
                        "Steam auto-sync: {total_created} creados, {total_updated} actualizados"
                    );
                    st.jobs.record("sync_steam", "ok", &msg);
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
            let ext_ids = state
                .db
                .with_conn(|c| mc_core::repo::get_external_ids(c, it.id))
                .unwrap_or_default();
            let find_ext = |src: &str| -> Option<String> {
                ext_ids
                    .iter()
                    .find(|e| e.source == src)
                    .map(|e| e.external_id.clone())
                    .or_else(|| {
                        if it.external_source.as_deref() == Some(src) {
                            it.external_id.clone()
                        } else {
                            None
                        }
                    })
            };

            let new_eps = match it.media_type {
                mc_core::models::MediaType::Podcast => {
                    let feed_url = find_ext("rss")
                        .or_else(|| {
                            it.external_id
                                .clone()
                                .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                        })
                        .or_else(|| {
                            ext_ids.iter().find_map(|e| {
                                e.url.clone().filter(|u| {
                                    u.starts_with("http://") || u.starts_with("https://")
                                })
                            })
                        });
                    if let Some(url) = feed_url {
                        mc_core::providers::itunes_rss::fetch_and_parse_feed(&url)
                            .await
                            .ok()
                            .map(|pf| pf.episodes)
                    } else {
                        None
                    }
                }
                mc_core::models::MediaType::Serie => {
                    let tmdb_id = find_ext("tmdb").and_then(|s| s.parse::<i64>().ok());
                    if let (Some(tid), false) = (tmdb_id, cfg.tmdb_api_key.is_empty()) {
                        mc_core::providers::tmdb::fetch_tv_details(
                            tid,
                            &cfg.tmdb_api_key,
                            &cfg.tmdb_language,
                        )
                        .await
                        .ok()
                        .flatten()
                        .map(|d| d.episodes)
                    } else if let Some(tvm_id) = find_ext("tvmaze") {
                        mc_core::providers::tvmaze::fetch_details(&tvm_id)
                            .await
                            .ok()
                            .flatten()
                            .map(|d| d.episodes)
                    } else {
                        None
                    }
                }
                mc_core::models::MediaType::Anime => {
                    let ani_id = find_ext("anilist").and_then(|s| s.parse::<i64>().ok());
                    let tmdb_id = find_ext("tmdb").and_then(|s| s.parse::<i64>().ok());
                    if let Some(aid) = ani_id {
                        mc_core::providers::anilist::fetch_details(
                            aid,
                            mc_core::models::MediaType::Anime,
                        )
                        .await
                        .ok()
                        .flatten()
                        .map(|d| d.episodes)
                    } else if let (Some(tid), false) = (tmdb_id, cfg.tmdb_api_key.is_empty()) {
                        mc_core::providers::tmdb::fetch_tv_details(
                            tid,
                            &cfg.tmdb_api_key,
                            &cfg.tmdb_language,
                        )
                        .await
                        .ok()
                        .flatten()
                        .map(|d| d.episodes)
                    } else {
                        None
                    }
                }
                _ => None,
            };

            if let Some(eps) = new_eps {
                if eps.is_empty() {
                    continue;
                }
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
                    // Si estaba en al_dia o completado y hay episodios ya emitidos sin ver, pasar a en_progreso
                    let today_s = Utc::now().format("%Y-%m-%d").to_string();
                    let has_unwatched_aired: bool = state
                        .db
                        .with_conn(|c| {
                            Ok(c.query_row(
                                "SELECT EXISTS(
                                    SELECT 1 FROM episodes
                                    WHERE item_id = ?1 AND watched = 0
                                      AND air_date IS NOT NULL AND air_date != '' AND air_date <= ?2
                                )",
                                rusqlite::params![it.id, today_s],
                                |r| r.get::<_, i64>(0),
                            )? != 0)
                        })
                        .unwrap_or(false);
                    if has_unwatched_aired
                        && matches!(
                            it.status,
                            mc_core::models::MediaStatus::AlDia
                                | mc_core::models::MediaStatus::Completado
                        )
                    {
                        let _ = state.db.with_conn(|c| {
                            c.execute(
                                "UPDATE media_items SET status = 'en_progreso', updated_at = datetime('now') WHERE id = ?1 AND usuario_id = ?2",
                                rusqlite::params![it.id, u.id],
                            )?;
                            Ok(())
                        });
                    }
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
