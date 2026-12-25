use axum::{
    extract::{Extension, Query, State},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use mc_core::models::{BookFormat, MediaStatus, MediaType, Priority};
use mc_core::numeros::{parse_non_negative_f64, parse_positive_i64, rating_to_100};
use mc_core::repo::{
    add_external_id, add_item_to_lista, create_item, delete_item, enrich_item, get_external_ids,
    list_generos, list_listas, list_tags, list_usuarios, person_profile, query_catalog,
    sagas_summary, update_status_and_rating, upsert_episodes, CatalogQuery, NewMediaItem,
};
use serde::Deserialize;
use serde_json::json;
use std::str::FromStr;

use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::{base_context, hx_toast_header};
use crate::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct CatalogParams {
    pub q: Option<String>,
    pub tipo: Option<String>,
    pub estado: Option<String>,
    pub excluir: Option<String>,
    pub genero: Option<String>,
    pub tag: Option<String>,
    pub plataforma: Option<String>,
    pub year_from: Option<String>,
    pub year_to: Option<String>,
    pub min_nota: Option<String>,
    pub fav: Option<String>,
    pub lang: Option<String>,
    pub max_dur: Option<String>,
    pub orden: Option<String>,
    pub dir: Option<String>,
    pub vista: Option<String>,
    pub size: Option<String>,
    pub page: Option<usize>,
}

pub async fn catalogo(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<CatalogParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();

    let media_types: Vec<MediaType> = match p
        .tipo
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "todos")
        .and_then(|s| MediaType::from_str(s).ok())
    {
        Some(mt) => vec![mt],
        None if user.enabled_media_types.len() < MediaType::ALL.len() => {
            user.enabled_media_types.clone()
        }
        None => vec![],
    };
    let include_statuses: Vec<MediaStatus> = p
        .estado
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|s| MediaStatus::from_str(s).ok())
        .into_iter()
        .collect();
    let exclude_statuses: Vec<MediaStatus> = p
        .excluir
        .as_deref()
        .unwrap_or("")
        .split(',')
        .filter_map(|s| MediaStatus::from_str(s.trim()).ok())
        .collect();
    let generos: Vec<String> = p
        .genero
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| vec![s.trim().to_string()])
        .unwrap_or_default();
    let tags: Vec<String> = p
        .tag
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| vec![s.trim().to_string()])
        .unwrap_or_default();

    let sort_by = p.orden.clone().unwrap_or_else(|| "updated_at".to_string());
    let sort_desc = p
        .dir
        .as_deref()
        .map(|d| d != "asc")
        .unwrap_or(sort_by != "title");
    let vista = match p.vista.as_deref() {
        Some("lista") => "lista",
        Some("tabla") => "tabla",
        _ => "posters",
    };
    let size = match p.size.as_deref() {
        Some("s") | Some("S") => "s",
        Some("l") | Some("L") => "l",
        _ => "m",
    };
    let page = p.page.unwrap_or(1).max(1);
    let per_page = if vista == "tabla" { 60 } else { 36 };

    let cq = CatalogQuery {
        q: p.q.clone().filter(|s| !s.trim().is_empty()),
        media_types,
        include_statuses,
        exclude_statuses,
        generos,
        tags,
        plataforma: p.plataforma.clone().filter(|s| !s.trim().is_empty()),
        year_from: p.year_from.as_deref().and_then(parse_positive_i64),
        year_to: p.year_to.as_deref().and_then(parse_positive_i64),
        min_rating_100: p
            .min_nota
            .as_deref()
            .and_then(parse_non_negative_f64)
            .and_then(|v| rating_to_100(v, user.escala_nota.as_str())),
        favorites_only: matches!(p.fav.as_deref(), Some("1") | Some("true") | Some("on")),
        priority: None,
        max_duration_minutes: p.max_dur.as_deref().and_then(parse_positive_i64),
        language: p.lang.clone().filter(|s| !s.trim().is_empty()),
        sort_by: Some(sort_by.clone()),
        sort_desc,
        page,
        per_page,
    };

    let cat_page = state
        .db
        .with_conn(|c| query_catalog(c, user.id, &cq))
        .unwrap_or(mc_core::repo::CatalogPage {
            items: vec![],
            total: 0,
            page: 1,
            per_page,
        });
    let total_pages = ((cat_page.total as f64) / (per_page as f64))
        .ceil()
        .max(1.0) as usize;
    let all_generos = state.db.with_conn(list_generos).unwrap_or_default();
    let all_tags = state.db.with_conn(list_tags).unwrap_or_default();
    let all_listas = state
        .db
        .with_conn(|c| list_listas(c, user.id))
        .unwrap_or_default();

    // Active chips for progressive disclosure UI
    let mut chips = Vec::new();
    if let Some(ref v) = p.estado.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Estado: {v}"), "param": "estado"}));
    }
    if let Some(ref v) = p.genero.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Género: {v}"), "param": "genero"}));
    }
    if let Some(ref v) = p.tag.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Etiqueta: {v}"), "param": "tag"}));
    }
    if let Some(ref v) = p.plataforma.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Dónde: {v}"), "param": "plataforma"}));
    }
    if let Some(ref v) = p.year_from.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Desde: {v}"), "param": "year_from"}));
    }
    if let Some(ref v) = p.year_to.as_deref().filter(|s| !s.is_empty()) {
        chips.push(json!({"label": format!("Hasta: {v}"), "param": "year_to"}));
    }
    if matches!(p.fav.as_deref(), Some("1") | Some("true") | Some("on")) {
        chips.push(json!({"label": "Solo favoritos", "param": "fav"}));
    }

    let mut ctx = base_context(Some(user), &all_users, "catalogo", "Catálogo");
    ctx.insert("items".into(), json!(cat_page.items));
    ctx.insert("total".into(), json!(cat_page.total));
    ctx.insert("page".into(), json!(page));
    ctx.insert("total_pages".into(), json!(total_pages));
    ctx.insert("vista".into(), json!(vista));
    ctx.insert("size".into(), json!(size));
    ctx.insert("orden".into(), json!(sort_by));
    ctx.insert("dir".into(), json!(if sort_desc { "desc" } else { "asc" }));
    ctx.insert("q".into(), json!(p.q.unwrap_or_default()));
    ctx.insert("tipo".into(), json!(p.tipo.unwrap_or_default()));
    ctx.insert("estado".into(), json!(p.estado.unwrap_or_default()));
    ctx.insert("genero".into(), json!(p.genero.unwrap_or_default()));
    ctx.insert("tag".into(), json!(p.tag.unwrap_or_default()));
    ctx.insert("plataforma".into(), json!(p.plataforma.unwrap_or_default()));
    ctx.insert("year_from".into(), json!(p.year_from.unwrap_or_default()));
    ctx.insert("year_to".into(), json!(p.year_to.unwrap_or_default()));
    ctx.insert("min_nota".into(), json!(p.min_nota.unwrap_or_default()));
    ctx.insert("fav".into(), json!(p.fav.unwrap_or_default()));
    ctx.insert("lang".into(), json!(p.lang.unwrap_or_default()));
    ctx.insert("max_dur".into(), json!(p.max_dur.unwrap_or_default()));
    ctx.insert("excluir".into(), json!(p.excluir.unwrap_or_default()));
    ctx.insert("all_generos".into(), json!(all_generos));
    ctx.insert("all_tags".into(), json!(all_tags));
    ctx.insert("all_listas".into(), json!(all_listas));
    ctx.insert("chips".into(), json!(chips));

    state.render("catalogo.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct BulkForm {
    pub ids: String,
    pub action: String,
    pub value: Option<String>,
}

pub async fn catalogo_lote(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<BulkForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let ids: Vec<i64> = form
        .ids
        .split(',')
        .filter_map(|s| s.trim().parse::<i64>().ok())
        .collect();
    if ids.is_empty() {
        return Redirect::to("/catalogo").into_response();
    }
    let val = form.value.unwrap_or_default();
    let uid = user.id;

    let mut count = 0usize;
    let _ = state.db.with_conn(|c| {
        for id in &ids {
            match form.action.as_str() {
                "estado" => {
                    if let Ok(st) = MediaStatus::from_str(&val) {
                        if update_status_and_rating(c, uid, *id, Some(st), None, None)?.is_some() {
                            count += 1;
                        }
                    }
                }
                "lista" => {
                    if let Ok(lid) = val.parse::<i64>() {
                        add_item_to_lista(c, lid, *id, "")?;
                        count += 1;
                    }
                }
                "favorito" => {
                    if update_status_and_rating(c, uid, *id, None, None, Some(true))?.is_some() {
                        count += 1;
                    }
                }
                "eliminar" if delete_item(c, uid, *id)? => {
                    count += 1;
                }
                _ => {}
            }
        }
        Ok(())
    });

    let mut resp = Redirect::to("/catalogo").into_response();
    if let Ok(hv) = HeaderValue::from_str(&hx_toast_header(
        &format!("Lote aplicado a {count} obras"),
        "ok",
        None,
    )) {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

fn clean_book_query(title: &str) -> String {
    let mut s = title.trim().to_string();
    // Quitar sufijos tipo "(World of Warcraft, #9)" o "(Harry Potter #8)" al final
    while let Some(end) = s.rfind(')') {
        if end != s.len() - 1 {
            break;
        }
        if let Some(start) = s.rfind('(') {
            if start < end {
                s = s[..start].trim().to_string();
                continue;
            }
        }
        break;
    }
    // Quitar sufijo " by <autor>" al final (importaciones de Goodreads)
    if let Some(idx) = s.to_lowercase().rfind(" by ") {
        if idx > 2 {
            s = s[..idx].trim().to_string();
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn render_cover_job_banner(st: &crate::CoverJobState) -> String {
    if st.running {
        format!(
            r#"<div id="mc-cover-job" class="mc-panel" style="border-color:var(--accent);margin-bottom:14px;" hx-get="/catalogo/completar-portadas/estado" hx-trigger="every 2s" hx-swap="outerHTML">
                <div class="mc-row mc-between">
                    <strong>Completando portadas… ({}/{})</strong>
                    <span class="mc-muted" style="font-size:0.84rem;">URLs halladas: {} · WebP cacheadas: {}</span>
                </div>
            </div>"#,
            st.processed, st.total, st.found_urls, st.cached_webp
        )
    } else if st.finished {
        format!(
            r#"<div id="mc-cover-job" class="mc-panel" style="border-color:var(--positive);margin-bottom:14px;">
                <div class="mc-row mc-between">
                    <span><strong>Portadas completadas.</strong> URLs halladas: {} · WebP cacheadas: {}</span>
                    <a href="/catalogo" class="mc-btn mc-btn-sm mc-btn-primary">Recargar catálogo</a>
                </div>
            </div>"#,
            st.found_urls, st.cached_webp
        )
    } else {
        r#"<div id="mc-cover-job"></div>"#.to_string()
    }
}

pub async fn completar_portadas_estado(State(state): State<AppState>) -> Response {
    let snap = state
        .cover_job
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    axum::response::Html(render_cover_job_banner(&snap)).into_response()
}

pub async fn completar_portadas(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };

    // Evitar ejecuciones duplicadas en paralelo
    {
        if let Ok(g) = state.cover_job.read() {
            if g.running {
                return axum::response::Html(render_cover_job_banner(&g)).into_response();
            }
        }
    }

    let uid = user.id;
    let data_dir = state.data_dir();
    let db = state.db.clone();
    let jobs = state.jobs.clone();
    let cfg = state.settings_snapshot();
    let cover_job = state.cover_job.clone();

    let no_url_count: usize = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM media_items WHERE usuario_id = ?1 AND (cover_url IS NULL OR cover_url = '')",
                rusqlite::params![uid],
                |r| r.get::<_, i64>(0),
            )?
            .min(200) as usize)
        })
        .unwrap_or(0);
    let missing_local_count: usize = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM media_items WHERE usuario_id = ?1 AND (cover_local IS NULL OR cover_local = '') AND cover_url IS NOT NULL AND cover_url != ''",
                rusqlite::params![uid],
                |r| r.get::<_, i64>(0),
            )?
            .min(200) as usize)
        })
        .unwrap_or(0);

    let initial = crate::CoverJobState {
        running: true,
        total: no_url_count + missing_local_count,
        processed: 0,
        found_urls: 0,
        cached_webp: 0,
        finished: false,
    };
    if let Ok(mut g) = cover_job.write() {
        *g = initial.clone();
    }

    tokio::spawn(async move {
        let timeout_dur = std::time::Duration::from_secs(7);

        // Paso 1: hasta 200 ítems sin cover_url
        struct MissingCoverRow {
            id: i64,
            title: String,
            mt_s: String,
            creator: Option<String>,
            isbn: Option<String>,
        }
        let no_url: Vec<MissingCoverRow> = db
            .with_conn(|c| {
                let mut stmt = c.prepare(
                    "SELECT id, title, media_type, creator, isbn FROM media_items
                     WHERE usuario_id = ?1 AND (cover_url IS NULL OR cover_url = '')
                     ORDER BY cover_checked_at IS NOT NULL, cover_checked_at ASC, id ASC
                     LIMIT 200",
                )?;
                let rows = stmt.query_map(rusqlite::params![uid], |r| {
                    Ok(MissingCoverRow {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        mt_s: r.get(2)?,
                        creator: r.get(3)?,
                        isbn: r.get(4)?,
                    })
                })?;
                Ok(rows.filter_map(|x| x.ok()).collect())
            })
            .unwrap_or_default();

        let mut found_url_count = 0usize;
        let mut ok_count = 0usize;
        let mut processed = 0usize;

        for MissingCoverRow {
            id,
            title,
            mt_s,
            creator,
            isbn,
        } in no_url
        {
            let mt = MediaType::from_str(&mt_s).unwrap_or(MediaType::Pelicula);
            let clean_title = clean_book_query(&title);
            let ext_ids = db
                .with_conn(|c| get_external_ids(c, id))
                .unwrap_or_default();
            let imdb_id = ext_ids
                .iter()
                .find(|e| e.source == "imdb")
                .map(|e| e.external_id.clone());

            let mut found_cover: Option<String> = None;
            let mut found_ext: Option<(&str, String)> = None;

            match mt {
                MediaType::Pelicula | MediaType::Serie if !cfg.tmdb_api_key.is_empty() => {
                    let query = imdb_id.as_deref().unwrap_or(&title);
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tmdb::search(
                            query,
                            mt,
                            &cfg.tmdb_api_key,
                            &cfg.tmdb_language,
                        ),
                    )
                    .await
                    {
                        if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                            found_cover = first.cover_url;
                            found_ext = Some(("tmdb", first.external_id));
                        }
                    }
                }
                MediaType::Pelicula => {}
                MediaType::Serie => {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tvmaze::search(&title),
                    )
                    .await
                    {
                        if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                            found_cover = first.cover_url;
                            found_ext = Some(("tvmaze", first.external_id));
                        }
                    }
                }
                MediaType::Anime | MediaType::Manga => {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::anilist::search(&title, mt, 5),
                    )
                    .await
                    {
                        if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                            found_cover = first.cover_url;
                            found_ext = Some(("anilist", first.external_id));
                        }
                    }
                }
                MediaType::Libro => {
                    // 1. Probar ISBN directo en Open Library si existe
                    if let Some(isbn_raw) = isbn.as_deref().filter(|s| !s.trim().is_empty()) {
                        let clean_isbn: String = isbn_raw
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .collect();
                        if !clean_isbn.is_empty() {
                            if let Ok(Ok(Some(d))) = tokio::time::timeout(
                                timeout_dur,
                                mc_core::providers::openlibrary::fetch_by_isbn(&clean_isbn),
                            )
                            .await
                            {
                                if d.cover_url.is_some() {
                                    found_cover = d.cover_url;
                                    found_ext = Some(("openlibrary", d.external_id));
                                }
                            }
                        }
                    }

                    // 2. Consultas inteligentes: (título limpio + autor), luego solo título limpio
                    let mut book_queries = Vec::new();
                    if let Some(auth) = creator.as_deref().map(str::trim).filter(|s| !s.is_empty())
                    {
                        book_queries.push(format!("{clean_title} {auth}"));
                    }
                    if !clean_title.is_empty() {
                        book_queries.push(clean_title.clone());
                    }

                    for bq in book_queries {
                        if found_cover.is_some() {
                            break;
                        }
                        if let Ok(Ok(res)) = tokio::time::timeout(
                            timeout_dur,
                            mc_core::providers::googlebooks::search(
                                &bq,
                                &cfg.google_books_api_key,
                                5,
                            ),
                        )
                        .await
                        {
                            if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                                found_cover = first.cover_url;
                                found_ext = Some(("googlebooks", first.external_id));
                            }
                        }
                        if found_cover.is_none() {
                            if let Ok(Ok(res)) = tokio::time::timeout(
                                timeout_dur,
                                mc_core::providers::openlibrary::search(&bq, 5),
                            )
                            .await
                            {
                                if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some())
                                {
                                    found_cover = first.cover_url;
                                    found_ext = Some(("openlibrary", first.external_id));
                                }
                            }
                        }
                    }
                }
                MediaType::Videojuego => {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::steam_store::search(&title),
                    )
                    .await
                    {
                        if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                            found_cover = first.cover_url;
                            found_ext = Some(("steam", first.external_id));
                        }
                    }
                    if found_cover.is_none() && !cfg.rawg_api_key.is_empty() {
                        if let Ok(Ok(res)) = tokio::time::timeout(
                            timeout_dur,
                            mc_core::providers::igdb_rawg::rawg_search(
                                &title,
                                &cfg.rawg_api_key,
                                5,
                            ),
                        )
                        .await
                        {
                            if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                                found_cover = first.cover_url;
                                found_ext = Some(("rawg", first.external_id));
                            }
                        }
                    }
                }
                MediaType::Podcast => {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::itunes_rss::search_itunes(&title, 5),
                    )
                    .await
                    {
                        if let Some(first) = res.into_iter().find(|r| r.cover_url.is_some()) {
                            found_cover = first.cover_url;
                            found_ext = Some(("itunes", first.external_id));
                        }
                    }
                }
            }

            if found_cover.is_none() {
                found_cover = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    mc_core::providers::wikipedia::find_cover(&clean_title),
                )
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten();
            }

            if let Some(url) = found_cover {
                let local = mc_core::covers::download_and_cache_cover(&data_dir, &url)
                    .await
                    .ok();
                let cached_here = local.is_some();
                let _ = db.with_conn(|c| {
                    // Regla sagrada: nunca sobrescribir title ni borrar external_ids previos
                    c.execute(
                        "UPDATE media_items SET
                            cover_url = ?1,
                            cover_local = COALESCE(?2, cover_local),
                            cover_checked_at = datetime('now')
                         WHERE id = ?3 AND usuario_id = ?4",
                        rusqlite::params![url, local, id, uid],
                    )?;
                    if let Some((src, eid)) = found_ext.as_ref() {
                        let _ = add_external_id(c, id, src, eid, None);
                    }
                    Ok(())
                });
                found_url_count += 1;
                if cached_here {
                    ok_count += 1;
                }
            } else {
                let _ = db.with_conn(|c| {
                    c.execute(
                        "UPDATE media_items SET cover_checked_at = datetime('now') WHERE id = ?1 AND usuario_id = ?2",
                        rusqlite::params![id, uid],
                    )?;
                    Ok(())
                });
            }
            processed += 1;
            if let Ok(mut g) = cover_job.write() {
                g.processed = processed;
                g.found_urls = found_url_count;
                g.cached_webp = ok_count;
            }
        }

        // Paso 2: descargar/convertir a WebP hasta 200 ítems que ya tengan cover_url pero no cover_local
        let missing: Vec<(i64, String)> = db
            .with_conn(|c| {
                let mut stmt = c.prepare(
                    "SELECT id, cover_url FROM media_items
                     WHERE usuario_id = ?1 AND (cover_local IS NULL OR cover_local = '')
                       AND cover_url IS NOT NULL AND cover_url != ''
                     LIMIT 200",
                )?;
                let rows = stmt.query_map(rusqlite::params![uid], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                Ok(rows.filter_map(|x| x.ok()).collect())
            })
            .unwrap_or_default();

        for (id, url) in missing {
            if let Ok(filename) = mc_core::covers::download_and_cache_cover(&data_dir, &url).await {
                let _ = db.with_conn(|c| {
                    c.execute(
                        "UPDATE media_items SET cover_local = ?1, cover_checked_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
                        rusqlite::params![filename, id, uid],
                    )?;
                    Ok(())
                });
                ok_count += 1;
            }
            processed += 1;
            if let Ok(mut g) = cover_job.write() {
                g.processed = processed;
                g.found_urls = found_url_count;
                g.cached_webp = ok_count;
            }
        }

        if let Ok(mut g) = cover_job.write() {
            g.running = false;
            g.finished = true;
            g.found_urls = found_url_count;
            g.cached_webp = ok_count;
        }
        jobs.record(
            "completar_portadas",
            "ok",
            &format!("URLs halladas: {found_url_count}, WebP cacheadas: {ok_count}"),
        );
    });

    axum::response::Html(render_cover_job_banner(&initial)).into_response()
}

#[cfg(test)]
mod tests {
    use super::clean_book_query;

    #[test]
    fn cleans_goodreads_series_and_author_suffixes() {
        assert_eq!(
            clean_book_query("Thrall: Twilight of the Aspects (World of WarCraft, #9)"),
            "Thrall: Twilight of the Aspects"
        );
        assert_eq!(
            clean_book_query("Harry Potter and the Goblet of Fire by J. K. Rowling"),
            "Harry Potter and the Goblet of Fire"
        );
        assert_eq!(clean_book_query("El camino"), "El camino");
    }
}

pub async fn manual_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let mut ctx = base_context(Some(user), &all_users, "catalogo", "Añadir obra");
    ctx.insert(
        "prefill_title".into(),
        json!(p.get("q").cloned().unwrap_or_default()),
    );
    ctx.insert(
        "prefill_tipo".into(),
        json!(p.get("tipo").cloned().unwrap_or_else(|| "pelicula".into())),
    );
    state.render("manual.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct AddItemForm {
    pub title: String,
    pub media_type: Option<String>,
    pub status: Option<String>,
    pub rating: Option<String>,
    pub completed_at: Option<String>,
    pub started_at: Option<String>,
    pub release_date: Option<String>,
    pub year: Option<String>,
    pub creator: Option<String>,
    pub original_title: Option<String>,
    pub overview: Option<String>,
    pub cover_url: Option<String>,
    pub generos: Option<String>,
    pub tags: Option<String>,
    pub saga: Option<String>,
    pub saga_order: Option<String>,
    pub priority: Option<String>,
    pub plataforma: Option<String>,
    pub storefront: Option<String>,
    pub book_format: Option<String>,
    pub page_count: Option<String>,
    pub runtime_minutes: Option<String>,
    pub volumes_total: Option<String>,
    pub hltb_main: Option<String>,
    pub isbn: Option<String>,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
}

pub async fn agregar_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<AddItemForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let mt = form
        .media_type
        .as_deref()
        .and_then(|s| MediaType::from_str(s).ok())
        .unwrap_or(MediaType::Pelicula);
    let status = form
        .status
        .as_deref()
        .and_then(|s| MediaStatus::from_str(s).ok())
        .unwrap_or(MediaStatus::Pendiente);
    let priority = form
        .priority
        .as_deref()
        .and_then(|s| Priority::from_str(s).ok())
        .unwrap_or(Priority::Media);
    let rating_100 = form
        .rating
        .as_deref()
        .and_then(parse_non_negative_f64)
        .and_then(|v| rating_to_100(v, user.escala_nota.as_str()));
    let opt = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(String::from)
    };
    let split = |s: &Option<String>| -> Vec<String> {
        s.as_deref()
            .unwrap_or("")
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    };

    let input = NewMediaItem {
        media_type: Some(mt),
        title: form.title,
        original_title: opt(&form.original_title),
        external_source: opt(&form.external_source),
        external_id: opt(&form.external_id),
        cover_url: opt(&form.cover_url),
        year: form.year.as_deref().and_then(parse_positive_i64),
        creator: opt(&form.creator),
        overview: form.overview.unwrap_or_default(),
        status: Some(status),
        priority: Some(priority),
        rating_100,
        runtime_minutes: form.runtime_minutes.as_deref().and_then(parse_positive_i64),
        page_count: form.page_count.as_deref().and_then(parse_positive_i64),
        hltb_main: form.hltb_main.as_deref().and_then(parse_non_negative_f64),
        storefront: opt(&form.storefront),
        book_format: form
            .book_format
            .as_deref()
            .and_then(|s| BookFormat::from_str(s).ok()),
        isbn: opt(&form.isbn),
        volumes_total: form.volumes_total.as_deref().and_then(parse_positive_i64),
        plataforma: opt(&form.plataforma),
        saga: opt(&form.saga),
        saga_order: form.saga_order.as_deref().and_then(parse_positive_i64),
        release_date: opt(&form.release_date),
        started_at: opt(&form.started_at),
        completed_at: opt(&form.completed_at),
        generos: split(&form.generos),
        tags: split(&form.tags),
        ..Default::default()
    };

    match state.db.with_conn(|c| create_item(c, user.id, &input)) {
        Ok(created) => {
            let db = state.db.clone();
            let data_dir = state.data_dir();
            let cfg = state.settings_snapshot();
            let item_id = created.id;
            let uid = user.id;
            let title = created.title.clone();
            let cover_url_opt = created.cover_url.clone();
            let ext_src = created.external_source.clone();
            let ext_id = created.external_id.clone();

            // Enriquecimiento en segundo plano (nunca sobrescribe title ni borra external_ids)
            tokio::spawn(async move {
                // 1. Descargar y cachear portada en WebP
                if let Some(url) = cover_url_opt.filter(|u| !u.trim().is_empty()) {
                    if let Ok(fname) =
                        mc_core::covers::download_and_cache_cover(&data_dir, &url).await
                    {
                        let _ = db.with_conn(|c| {
                            c.execute(
                                "UPDATE media_items SET cover_local = ?1, cover_checked_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
                                rusqlite::params![fname, item_id, uid],
                            )?;
                            Ok(())
                        });
                    }
                }

                // 2. Traer detalles y episodios según tipo/proveedor
                let timeout_dur = std::time::Duration::from_secs(8);
                match mt {
                    MediaType::Serie => {
                        let det = if ext_src.as_deref() == Some("tmdb")
                            && !cfg.tmdb_api_key.is_empty()
                        {
                            if let Some(tid) = ext_id.as_deref().and_then(|s| s.parse::<i64>().ok())
                            {
                                tokio::time::timeout(
                                    timeout_dur,
                                    mc_core::providers::tmdb::fetch_tv_details(
                                        tid,
                                        &cfg.tmdb_api_key,
                                        &cfg.tmdb_language,
                                    ),
                                )
                                .await
                                .ok()
                                .and_then(|r| r.ok())
                                .flatten()
                            } else {
                                None
                            }
                        } else if ext_src.as_deref() == Some("tvmaze") {
                            if let Some(eid) = ext_id.as_deref() {
                                tokio::time::timeout(
                                    timeout_dur,
                                    mc_core::providers::tvmaze::fetch_details(eid),
                                )
                                .await
                                .ok()
                                .and_then(|r| r.ok())
                                .flatten()
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(d) = det {
                            let eps = d.episodes.clone();
                            let _ = db.with_conn(|c| {
                                let _ = enrich_item(c, uid, item_id, &d, false);
                                if !eps.is_empty() {
                                    let _ = upsert_episodes(c, item_id, &eps);
                                }
                                Ok(())
                            });
                        }
                    }
                    MediaType::Pelicula => {
                        if ext_src.as_deref() == Some("tmdb") && !cfg.tmdb_api_key.is_empty() {
                            if let Some(tid) = ext_id.as_deref().and_then(|s| s.parse::<i64>().ok())
                            {
                                if let Ok(Ok(Some(d))) = tokio::time::timeout(
                                    timeout_dur,
                                    mc_core::providers::tmdb::fetch_movie_details(
                                        tid,
                                        &cfg.tmdb_api_key,
                                        &cfg.tmdb_language,
                                    ),
                                )
                                .await
                                {
                                    let _ =
                                        db.with_conn(|c| enrich_item(c, uid, item_id, &d, false));
                                }
                            }
                        }
                    }
                    MediaType::Anime | MediaType::Manga => {
                        if ext_src.as_deref() == Some("anilist") {
                            if let Some(aid) = ext_id.as_deref().and_then(|s| s.parse::<i64>().ok())
                            {
                                if let Ok(Ok(Some(d))) = tokio::time::timeout(
                                    timeout_dur,
                                    mc_core::providers::anilist::fetch_details(aid, mt),
                                )
                                .await
                                {
                                    let eps = d.episodes.clone();
                                    let _ = db.with_conn(|c| {
                                        let _ = enrich_item(c, uid, item_id, &d, false);
                                        if !eps.is_empty() {
                                            let _ = upsert_episodes(c, item_id, &eps);
                                        }
                                        Ok(())
                                    });
                                }
                            }
                        }
                    }
                    MediaType::Podcast => {
                        if let Some(feed_url) = ext_id
                            .as_deref()
                            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                        {
                            if let Ok(Ok(pf)) = tokio::time::timeout(
                                timeout_dur,
                                mc_core::providers::itunes_rss::fetch_and_parse_feed(feed_url),
                            )
                            .await
                            {
                                let _ = db.with_conn(|c| {
                                    if !pf.episodes.is_empty() {
                                        let _ = upsert_episodes(c, item_id, &pf.episodes);
                                    }
                                    Ok(())
                                });
                            }
                        }
                    }
                    MediaType::Videojuego => {
                        if let Some(hltb) = tokio::time::timeout(
                            timeout_dur,
                            mc_core::providers::hltb::lookup(&title),
                        )
                        .await
                        .ok()
                        .flatten()
                        {
                            let _ = db.with_conn(|c| {
                                c.execute(
                                    "UPDATE media_items SET
                                        hltb_main = COALESCE(hltb_main, ?1),
                                        hltb_extra = COALESCE(hltb_extra, ?2),
                                        hltb_100 = COALESCE(hltb_100, ?3)
                                     WHERE id = ?4 AND usuario_id = ?5",
                                    rusqlite::params![
                                        hltb.main_hours,
                                        hltb.extra_hours,
                                        hltb.completionist_hours,
                                        item_id,
                                        uid
                                    ],
                                )?;
                                Ok(())
                            });
                        }
                        if ext_src.as_deref() == Some("rawg") && !cfg.rawg_api_key.is_empty() {
                            if let Some(rid) = ext_id.as_deref() {
                                if let Ok(Ok(Some(d))) = tokio::time::timeout(
                                    timeout_dur,
                                    mc_core::providers::igdb_rawg::rawg_fetch_details(
                                        rid,
                                        &cfg.rawg_api_key,
                                    ),
                                )
                                .await
                                {
                                    let _ =
                                        db.with_conn(|c| enrich_item(c, uid, item_id, &d, false));
                                }
                            }
                        }
                    }
                    MediaType::Libro => {}
                }
            });

            Redirect::to(&format!("/item/{}", created.id)).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, format!("Error creando obra: {e}")).into_response(),
    }
}

#[derive(Deserialize)]
pub struct PersonaParams {
    pub nombre: Option<String>,
}

pub async fn persona(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<PersonaParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let nombre = p.nombre.unwrap_or_default().trim().to_string();
    let items = if nombre.is_empty() {
        vec![]
    } else {
        state
            .db
            .with_conn(|c| person_profile(c, user.id, &nombre))
            .unwrap_or_default()
    };
    let total = items.len();
    let done = items
        .iter()
        .filter(|i| i.status == MediaStatus::Completado)
        .count();
    let pct_done = if total > 0 {
        (done as f64 / total as f64 * 100.0).round() as i64
    } else {
        0
    };
    let rated: Vec<i64> = items.iter().filter_map(|i| i.rating_100).collect();
    let avg_rating = if !rated.is_empty() {
        Some((rated.iter().sum::<i64>() as f64 / rated.len() as f64).round() as i64)
    } else {
        None
    };

    let mut ctx = base_context(
        Some(user),
        &all_users,
        "catalogo",
        &format!("Persona: {nombre}"),
    );
    ctx.insert("nombre".into(), json!(nombre));
    ctx.insert("items".into(), json!(items));
    ctx.insert("total".into(), json!(total));
    ctx.insert("done".into(), json!(done));
    ctx.insert("pct_done".into(), json!(pct_done));
    ctx.insert("avg_rating".into(), json!(avg_rating));
    state.render("persona.html", serde_json::Value::Object(ctx))
}

pub async fn sagas(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let summary = state
        .db
        .with_conn(|c| sagas_summary(c, user.id))
        .unwrap_or_default();

    let mut groups = Vec::new();
    for (name, total, done) in summary {
        let items = state
            .db
            .with_conn(|c| {
                let mut stmt = c.prepare(&format!(
                    "SELECT {} FROM media_items m
                     WHERE m.usuario_id = ?1 AND m.saga = ?2
                     ORDER BY COALESCE(m.saga_order, 9999) ASC, COALESCE(m.year, 9999) ASC, LOWER(m.title) ASC",
                    mc_core::repo::ITEM_SELECT_COLS
                ))?;
                let rows = stmt.query_map(rusqlite::params![user.id, name], mc_core::repo::row_to_item)?;
                Ok(rows.filter_map(|x| x.ok()).collect::<Vec<_>>())
            })
            .unwrap_or_default();
        groups.push(json!({
            "name": name,
            "total": total,
            "done": done,
            "pct": if total > 0 { (done as f64 / total as f64 * 100.0).round() as i64 } else { 0 },
            "items": items,
        }));
    }

    let mut ctx = base_context(Some(user), &all_users, "sagas", "Sagas");
    ctx.insert("groups".into(), json!(groups));
    state.render("sagas.html", serde_json::Value::Object(ctx))
}
