use axum::{
    extract::{Extension, Multipart, Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use mc_core::config::provider_assistant_catalog;
use mc_core::duplicates::{find_duplicates, merge_items};
use mc_core::exports::{export_csv_utf8_bom, export_json_v2};
use mc_core::imports::{
    import_games_csv, import_goodreads_csv, import_imdb_csv, import_json_backup,
    import_letterboxd_zip, import_opml_podcasts, import_trakt_csv,
};
use mc_core::repo::{list_generos, list_usuarios};
use serde::Deserialize;
use serde_json::json;

use crate::assets::is_safe_basename;
use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::base_context;
use crate::AppState;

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
    ctx.insert("steam_configured".into(), json!(!cfg.steam_api_key.is_empty() && !cfg.steam_id.is_empty()));
    ctx.insert("report".into(), json!(null));
    state.render("importar.html", serde_json::Value::Object(ctx))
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
        Err(mc_core::McError::Validation("Sube un archivo válido".into()))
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
    ctx.insert("steam_configured".into(), json!(!cfg.steam_api_key.is_empty() && !cfg.steam_id.is_empty()));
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
    match state.db.with_conn(|c| export_csv_utf8_bom(c, user.id, None)) {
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
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let nombre = form.nuevo_nombre.trim();
    if !nombre.is_empty() {
        let _ = state.db.with_conn(|c| {
            c.execute(
                "UPDATE OR IGNORE generos SET nombre = ?1 WHERE id = ?2",
                rusqlite::params![nombre, form.genero_id],
            )?;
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
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if form.source_id != form.target_id {
        let _ = state.db.with_conn(|c| {
            c.execute(
                "INSERT OR IGNORE INTO media_item_generos (media_item_id, genero_id)
                 SELECT media_item_id, ?1 FROM media_item_generos WHERE genero_id = ?2",
                rusqlite::params![form.target_id, form.source_id],
            )?;
            c.execute(
                "DELETE FROM media_item_generos WHERE genero_id = ?1",
                rusqlite::params![form.source_id],
            )?;
            c.execute(
                "DELETE FROM generos WHERE id = ?1",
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
    if !is_safe_basename(&filename) || (!filename.ends_with(".db") && !filename.ends_with(".sqlite")) {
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
