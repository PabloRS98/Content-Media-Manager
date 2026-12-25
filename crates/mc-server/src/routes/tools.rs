use axum::{
    extract::{Extension, Multipart, Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use mc_core::config::{get_setting_kv, provider_assistant_catalog, set_setting_kv};
use mc_core::db::Database;
use mc_core::duplicates::{find_duplicates, merge_items};
use mc_core::exports::{export_csv_utf8_bom, export_json_v2};
use mc_core::imports::{
    import_games_csv, import_goodreads_csv, import_imdb_csv, import_json_backup,
    import_letterboxd_zip, import_opml_podcasts, import_trakt_csv,
};
use mc_core::models::{ImportReport, MediaStatus, MediaType};
use mc_core::repo::{add_external_id, create_item, list_generos, list_usuarios, NewMediaItem};
use serde::Deserialize;
use serde_json::json;
use std::path::Path as FsPath;

use crate::assets::is_safe_basename;
use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::base_context;
use crate::AppState;

fn is_steam_auto_sync_enabled(db: &Database) -> bool {
    db.with_conn(|c| get_setting_kv(c, "STEAM_AUTO_SYNC"))
        .ok()
        .flatten()
        .map(|v| matches!(v.as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub async fn sync_steam_library_for_user(
    db: &Database,
    _data_dir: &FsPath,
    user_id: i64,
    api_key: &str,
    steam_id: &str,
) -> mc_core::Result<ImportReport> {
    let games = mc_core::providers::steam_user::fetch_owned_games(api_key, steam_id).await?;
    let mut created = 0usize;
    let mut updated = 0usize;
    let mut skipped = 0usize;

    let mut ach_budget = 10usize;
    for g in games {
        let title_trim = g.name.trim();
        if title_trim.is_empty() {
            skipped += 1;
            continue;
        }
        let cover_vertical = mc_core::providers::steam_store::vertical_cover_url(&g.app_id);

        let existing_id: Option<(i64, i64)> = db
            .with_conn(|c| {
                // 1. Buscar por external_ids ('steam', app_id)
                let by_ext: Option<(i64, i64)> = c
                    .query_row(
                        "SELECT m.id, COALESCE(m.title_locked, 0)
                         FROM media_items m
                         JOIN external_ids e ON e.media_item_id = m.id
                         WHERE m.usuario_id = ?1 AND e.source = 'steam' AND e.external_id = ?2
                         LIMIT 1",
                        rusqlite::params![user_id, g.app_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                if by_ext.is_some() {
                    return Ok(by_ext);
                }
                // 2. Fallback por título normalizado de videojuego
                let by_title: Option<(i64, i64)> = c
                    .query_row(
                        "SELECT id, COALESCE(title_locked, 0)
                         FROM media_items
                         WHERE usuario_id = ?1 AND media_type = 'videojuego' AND LOWER(TRIM(title)) = LOWER(TRIM(?2))
                         LIMIT 1",
                        rusqlite::params![user_id, title_trim],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                Ok(by_title)
            })
            .unwrap_or(None);

        let ach_pct: Option<f64> = if g.playtime_hours > 0.0 && ach_budget > 0 {
            ach_budget -= 1;
            mc_core::providers::steam_user::fetch_achievements(api_key, steam_id, &g.app_id)
                .await
                .and_then(|(unlocked, total)| {
                    if total > 0 {
                        Some(((unlocked as f64 / total as f64) * 1000.0).round() / 10.0)
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        if let Some((item_id, _title_locked)) = existing_id {
            let _ = db.with_conn(|c| {
                // Guardar playtime_hours (NUNCA hltb_main) y nunca sobrescribir title
                c.execute(
                    "UPDATE media_items SET
                        playtime_hours = CASE WHEN ?1 > COALESCE(playtime_hours, 0) THEN ?1 ELSE playtime_hours END,
                        plataforma = COALESCE(NULLIF(plataforma, ''), 'Steam'),
                        storefront = COALESCE(NULLIF(storefront, ''), 'Steam'),
                        cover_url = COALESCE(NULLIF(cover_url, ''), ?2),
                        achievements_pct = COALESCE(?3, achievements_pct),
                        updated_at = datetime('now')
                     WHERE id = ?4 AND usuario_id = ?5",
                    rusqlite::params![g.playtime_hours, cover_vertical, ach_pct, item_id, user_id],
                )?;
                let _ = add_external_id(c, item_id, "steam", &g.app_id, None);
                Ok(())
            });
            updated += 1;
        } else {
            let status = if g.playtime_hours > 0.0 {
                MediaStatus::EnProgreso
            } else {
                MediaStatus::Pendiente
            };
            let new_item = NewMediaItem {
                media_type: Some(MediaType::Videojuego),
                title: title_trim.to_string(),
                external_source: Some("steam".to_string()),
                external_id: Some(g.app_id.clone()),
                cover_url: Some(cover_vertical),
                status: Some(status),
                playtime_hours: if g.playtime_hours > 0.0 {
                    Some(g.playtime_hours)
                } else {
                    None
                },
                plataforma: Some("Steam".to_string()),
                storefront: Some("Steam".to_string()),
                ..Default::default()
            };
            if let Ok(created_item) = db.with_conn(|c| create_item(c, user_id, &new_item)) {
                let _ = db.with_conn(|c| {
                    if let Some(pct) = ach_pct {
                        let _ = c.execute(
                            "UPDATE media_items SET achievements_pct = ?1 WHERE id = ?2 AND usuario_id = ?3",
                            rusqlite::params![pct, created_item.id, user_id],
                        );
                    }
                    let _ = add_external_id(c, created_item.id, "steam", &g.app_id, None);
                    Ok(())
                });
                created += 1;
            } else {
                skipped += 1;
            }
        }
    }

    Ok(ImportReport {
        source: "steam".to_string(),
        created,
        updated,
        skipped,
        errors: vec![],
        details: vec![],
    })
}

pub async fn importar_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let cfg = state.settings_snapshot();
    let mut ctx = base_context(Some(user), &all_users, "importar", "Importar y Exportar");
    ctx.insert(
        "steam_configured".into(),
        json!(!cfg.steam_api_key.is_empty() && !cfg.steam_id.is_empty()),
    );
    ctx.insert(
        "steam_auto_sync".into(),
        json!(is_steam_auto_sync_enabled(&state.db)),
    );
    ctx.insert("report".into(), json!(null));
    state.render("importar.html", serde_json::Value::Object(ctx))
}

pub async fn importar_steam_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let cfg = state.settings_snapshot();
    let mut ctx = base_context(Some(user), &all_users, "importar", "Importar y Exportar");
    ctx.insert(
        "steam_configured".into(),
        json!(!cfg.steam_api_key.is_empty() && !cfg.steam_id.is_empty()),
    );
    ctx.insert(
        "steam_auto_sync".into(),
        json!(is_steam_auto_sync_enabled(&state.db)),
    );

    if cfg.steam_api_key.trim().is_empty() || cfg.steam_id.trim().is_empty() {
        ctx.insert("report".into(), json!(null));
        ctx.insert(
            "error_msg".into(),
            json!("Configura STEAM_API_KEY y STEAM_ID en Ajustes → Asistente de Claves API para importar tu biblioteca de Steam."),
        );
        return state.render("importar.html", serde_json::Value::Object(ctx));
    }

    match sync_steam_library_for_user(
        &state.db,
        &state.data_dir(),
        user.id,
        &cfg.steam_api_key,
        &cfg.steam_id,
    )
    .await
    {
        Ok(rep) => {
            state.jobs.record(
                "sync_steam",
                "ok",
                &format!(
                    "Steam: {} creados, {} actualizados",
                    rep.created, rep.updated
                ),
            );
            ctx.insert("report".into(), json!(rep));
            ctx.insert("error_msg".into(), json!(null));
        }
        Err(e) => {
            ctx.insert("report".into(), json!(null));
            ctx.insert("error_msg".into(), json!(e.to_string()));
        }
    }
    state.render("importar.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct SteamAutoSyncForm {
    pub enabled: Option<String>,
}

pub async fn importar_steam_auto_sync(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<SteamAutoSyncForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let on = matches!(
        form.enabled.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let _ = state
        .db
        .with_conn(|c| set_setting_kv(c, "STEAM_AUTO_SYNC", if on { "1" } else { "0" }));
    Redirect::to("/importar").into_response()
}

pub async fn importar_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(source): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let mut file_bytes: Vec<u8> = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") || field.name() == Some("archivo") {
            if let Ok(b) = field.bytes().await {
                file_bytes = b.to_vec();
                break;
            }
        }
    }

    let report_res = if file_bytes.is_empty() {
        Err(mc_core::McError::Validation(
            "Sube un archivo válido".into(),
        ))
    } else {
        let uid = user.id;
        state.db.with_conn(|c| match source.as_str() {
            "json" => {
                let val: serde_json::Value = serde_json::from_slice(&file_bytes)?;
                import_json_backup(c, uid, &val)
            }
            "letterboxd" => import_letterboxd_zip(c, uid, &file_bytes),
            "goodreads" => import_goodreads_csv(c, uid, &file_bytes),
            "imdb" => import_imdb_csv(c, uid, &file_bytes),
            "trakt" => import_trakt_csv(c, uid, &file_bytes),
            "juegos" | "games" => import_games_csv(c, uid, &file_bytes),
            "opml" => {
                let xml = String::from_utf8_lossy(&file_bytes);
                import_opml_podcasts(c, uid, &xml)
            }
            _ => Err(mc_core::McError::Validation(format!(
                "Fuente desconocida: {source}"
            ))),
        })
    };

    let cfg = state.settings_snapshot();
    let mut ctx = base_context(Some(user), &all_users, "importar", "Importar y Exportar");
    ctx.insert(
        "steam_configured".into(),
        json!(!cfg.steam_api_key.is_empty() && !cfg.steam_id.is_empty()),
    );
    match report_res {
        Ok(rep) => {
            ctx.insert("report".into(), json!(rep));
            ctx.insert("error_msg".into(), json!(null));
        }
        Err(e) => {
            ctx.insert("report".into(), json!(null));
            ctx.insert("error_msg".into(), json!(e.to_string()));
        }
    }
    state.render("importar.html", serde_json::Value::Object(ctx))
}

pub async fn exportar_json(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    match state.db.with_conn(|c| export_json_v2(c, user.id)) {
        Ok(val) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"media-catalog-backup-v2.json\"",
                ),
            ],
            serde_json::to_string_pretty(&val).unwrap_or_default(),
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Error: {e}")).into_response(),
    }
}

pub async fn exportar_csv(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    match state
        .db
        .with_conn(|c| export_csv_utf8_bom(c, user.id, None))
    {
        Ok(csv_body) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"media-catalog.csv\"",
                ),
            ],
            csv_body,
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Error: {e}")).into_response(),
    }
}

pub async fn generos_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let generos: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT g.id, g.nombre, COUNT(mig.media_item_id) AS cnt
                 FROM generos g
                 LEFT JOIN media_item_generos mig ON mig.genero_id = g.id
                 LEFT JOIN media_items m ON m.id = mig.media_item_id AND m.usuario_id = ?1
                 GROUP BY g.id
                 ORDER BY g.nombre ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "nombre": r.get::<_, String>(1)?,
                    "count": r.get::<_, i64>(2)?,
                }))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();
    let _ = list_generos;
    let mut ctx = base_context(Some(user), &all_users, "generos", "Géneros");
    ctx.insert("generos".into(), json!(generos));
    state.render("generos.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct RenombrarGeneroForm {
    pub genero_id: i64,
    pub nuevo_nombre: String,
}

pub async fn generos_renombrar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<RenombrarGeneroForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let nombre = form.nuevo_nombre.trim();
    if !nombre.is_empty() {
        let uid = user.id;
        let _ = state.db.with_conn(|c| {
            // Buscar o crear género destino (sin tocar filas de otras cuentas)
            c.execute(
                "INSERT OR IGNORE INTO generos (nombre) VALUES (?1)",
                rusqlite::params![nombre],
            )?;
            let target_id: i64 = c.query_row(
                "SELECT id FROM generos WHERE nombre = ?1",
                rusqlite::params![nombre],
                |r| r.get(0),
            )?;
            if target_id != form.genero_id {
                c.execute(
                    "INSERT OR IGNORE INTO media_item_generos (media_item_id, genero_id)
                     SELECT mig.media_item_id, ?1
                     FROM media_item_generos mig
                     WHERE mig.genero_id = ?2
                       AND mig.media_item_id IN (SELECT id FROM media_items WHERE usuario_id = ?3)",
                    rusqlite::params![target_id, form.genero_id, uid],
                )?;
                c.execute(
                    "DELETE FROM media_item_generos
                     WHERE genero_id = ?1
                       AND media_item_id IN (SELECT id FROM media_items WHERE usuario_id = ?2)",
                    rusqlite::params![form.genero_id, uid],
                )?;
                c.execute(
                    "DELETE FROM generos
                     WHERE id = ?1
                       AND NOT EXISTS (SELECT 1 FROM media_item_generos WHERE genero_id = ?1)",
                    rusqlite::params![form.genero_id],
                )?;
            }
            Ok(())
        });
    }
    Redirect::to("/generos").into_response()
}

#[derive(Deserialize)]
pub struct FusionarGeneroForm {
    pub source_id: i64,
    pub target_id: i64,
}

pub async fn generos_fusionar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<FusionarGeneroForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if form.source_id != form.target_id {
        let uid = user.id;
        let _ = state.db.with_conn(|c| {
            c.execute(
                "INSERT OR IGNORE INTO media_item_generos (media_item_id, genero_id)
                 SELECT mig.media_item_id, ?1
                 FROM media_item_generos mig
                 WHERE mig.genero_id = ?2
                   AND mig.media_item_id IN (SELECT id FROM media_items WHERE usuario_id = ?3)",
                rusqlite::params![form.target_id, form.source_id, uid],
            )?;
            c.execute(
                "DELETE FROM media_item_generos
                 WHERE genero_id = ?1
                   AND media_item_id IN (SELECT id FROM media_items WHERE usuario_id = ?2)",
                rusqlite::params![form.source_id, uid],
            )?;
            c.execute(
                "DELETE FROM generos
                 WHERE id = ?1
                   AND NOT EXISTS (SELECT 1 FROM media_item_generos WHERE genero_id = ?1)",
                rusqlite::params![form.source_id],
            )?;
            Ok(())
        });
    }
    Redirect::to("/generos").into_response()
}

pub async fn duplicados_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let pairs = state
        .db
        .with_conn(|c| find_duplicates(c, user.id))
        .unwrap_or_default();
    let mut ctx = base_context(Some(user), &all_users, "duplicados", "Duplicados");
    ctx.insert("pairs".into(), json!(pairs));
    state.render("duplicados.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct MergeForm {
    pub keep_id: i64,
    pub merge_id: i64,
}

pub async fn duplicados_fusionar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<MergeForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state
        .db
        .with_conn(|c| merge_items(c, user.id, form.keep_id, form.merge_id));
    Redirect::to("/herramientas/duplicados").into_response()
}

pub async fn estado_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let cfg = state.settings_snapshot();
    let jobs = state.jobs.snapshot();
    let providers = provider_assistant_catalog();

    let mut backups: Vec<serde_json::Value> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(state.backups_dir()) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.ends_with(".db") || name.ends_with(".sqlite") {
                let size = ent.metadata().map(|m| m.len()).unwrap_or(0);
                backups.push(json!({ "name": name, "size_kb": size / 1024 }));
            }
        }
    }
    backups.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));

    let missing_covers: i64 = state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM media_items WHERE usuario_id = ?1 AND (cover_local IS NULL OR cover_local = '') AND (cover_url IS NULL OR cover_url = '')",
                rusqlite::params![user.id],
                |r| r.get(0),
            )?)
        })
        .unwrap_or(0);
    let recs: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT hr.id, u.nombre, hr.title, hr.media_type, hr.message, hr.created_at
                 FROM house_recommendations hr JOIN usuarios u ON u.id = hr.from_usuario_id
                 WHERE hr.to_usuario_id = ?1 ORDER BY hr.id DESC LIMIT 20",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "from": r.get::<_, String>(1)?,
                    "title": r.get::<_, String>(2)?,
                    "media_type": r.get::<_, String>(3)?,
                    "message": r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    "created_at": r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                }))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let mut ctx = base_context(Some(user), &all_users, "estado", "Estado del sistema");
    ctx.insert("schema_version".into(), json!(state.schema_version));
    ctx.insert("version".into(), json!(env!("CARGO_PKG_VERSION")));
    ctx.insert("jobs".into(), json!(jobs));
    ctx.insert("backups".into(), json!(backups));
    ctx.insert("providers".into(), json!(providers));
    ctx.insert("missing_covers".into(), json!(missing_covers));
    ctx.insert("house_recs".into(), json!(recs));
    ctx.insert("timezone".into(), json!(cfg.timezone));
    state.render("estado.html", serde_json::Value::Object(ctx))
}

pub async fn download_backup(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(filename): Path<String>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !is_safe_basename(&filename)
        || (!filename.ends_with(".db") && !filename.ends_with(".sqlite"))
    {
        return (StatusCode::BAD_REQUEST, "Archivo inválido").into_response();
    }
    let full = state.backups_dir().join(&filename);
    let Ok(bytes) = tokio::fs::read(&full).await else {
        return (StatusCode::NOT_FOUND, "Backup no encontrado").into_response();
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        bytes,
    )
        .into_response()
}
