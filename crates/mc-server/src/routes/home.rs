use axum::{
    extract::{Extension, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form, Json,
};
use chrono::{Datelike, Utc};
use mc_core::auth::sign_session;
use mc_core::domain::{compute_activity_stats, duel_of_three, recommend_local};
use mc_core::models::{MediaStatus, MediaType, ProviderSearchResult};
use mc_core::providers::{detect_input, DetectedInput};
use mc_core::repo::{
    count_by_media_type, count_by_status_for_types, create_usuario, list_annual_goals,
    list_usuarios, query_catalog, CatalogQuery,
};
use serde::Deserialize;
use serde_json::json;
use std::str::FromStr;
use std::time::Duration;

use crate::middleware::{build_session_cookie, require_user_or_redirect, CurrentUser};
use crate::templates::base_context;
use crate::AppState;

/// Endpoint de salud rápido y silencioso (`SELECT 1` + versión de esquema en memoria).
pub async fn salud(State(state): State<AppState>) -> Response {
    let ok = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?))
        .is_ok();
    if ok {
        (
            StatusCode::OK,
            Json(json!({
                "status": "ok",
                "schema_version": state.schema_version,
                "version": env!("CARGO_PKG_VERSION"),
            })),
        )
            .into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "error" })),
        )
            .into_response()
    }
}

pub async fn index(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let uid = user.id;
    let year = Utc::now().year() as i64;

    let enabled_filter: Vec<MediaType> = if user.enabled_media_types.len() < MediaType::ALL.len() {
        user.enabled_media_types.clone()
    } else {
        vec![]
    };

    let status_counts = state
        .db
        .with_conn(|c| count_by_status_for_types(c, uid, &user.enabled_media_types))
        .unwrap_or_default();
    let total_items: i64 = status_counts.values().sum();

    let continuing = state
        .db
        .with_conn(|c| {
            query_catalog(
                c,
                uid,
                &CatalogQuery {
                    media_types: enabled_filter.clone(),
                    include_statuses: vec![MediaStatus::EnProgreso],
                    sort_by: Some("updated_at".to_string()),
                    sort_desc: true,
                    per_page: 12,
                    page: 1,
                    ..Default::default()
                },
            )
        })
        .map(|p| p.items)
        .unwrap_or_default();

    let recommendations = state
        .db
        .with_conn(|c| recommend_local(c, uid, 6))
        .unwrap_or_default();

    let duel = state
        .db
        .with_conn(|c| duel_of_three(c, uid))
        .unwrap_or_default();

    let wishlist = state
        .db
        .with_conn(|c| {
            query_catalog(
                c,
                uid,
                &CatalogQuery {
                    media_types: enabled_filter.clone(),
                    include_statuses: vec![MediaStatus::Wishlist],
                    sort_by: Some("updated_at".to_string()),
                    sort_desc: true,
                    per_page: 8,
                    page: 1,
                    ..Default::default()
                },
            )
        })
        .map(|p| p.items)
        .unwrap_or_default();

    let recent_completed = state
        .db
        .with_conn(|c| {
            query_catalog(
                c,
                uid,
                &CatalogQuery {
                    media_types: enabled_filter.clone(),
                    include_statuses: vec![MediaStatus::Completado],
                    sort_by: Some("completed_at".to_string()),
                    sort_desc: true,
                    per_page: 8,
                    page: 1,
                    ..Default::default()
                },
            )
        })
        .map(|p| p.items)
        .unwrap_or_default();

    let today_s = Utc::now().format("%Y-%m-%d").to_string();
    let allowed_type_strs: Vec<&str> = user
        .enabled_media_types
        .iter()
        .map(|mt| mt.as_str())
        .collect();
    let upcoming: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, media_type, release_date, cover_local, cover_url
                 FROM media_items
                 WHERE usuario_id = ?1 AND release_date IS NOT NULL AND release_date >= ?2
                 ORDER BY release_date ASC LIMIT 24",
            )?;
            let rows = stmt.query_map(rusqlite::params![uid, today_s], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "release_date": r.get::<_, String>(3)?,
                    "cover_local": r.get::<_, Option<String>>(4)?,
                    "cover_url": r.get::<_, Option<String>>(5)?,
                }))
            })?;
            Ok(rows
                .filter_map(|x| x.ok())
                .filter(|v| {
                    allowed_type_strs.is_empty()
                        || v.get("media_type")
                            .and_then(|s| s.as_str())
                            .map(|mt| allowed_type_strs.contains(&mt))
                            .unwrap_or(true)
                })
                .take(8)
                .collect())
        })
        .unwrap_or_default();

    let activity = state
        .db
        .with_conn(|c| compute_activity_stats(c, uid, year, None))
        .ok();
    let goals = state
        .db
        .with_conn(|c| list_annual_goals(c, uid, year))
        .unwrap_or_default();

    let show_onboarding_hint = !user.onboarding_done;

    let mut ctx = base_context(Some(user), &all_users, "inicio", "Inicio");
    ctx.insert("total_items".into(), json!(total_items));
    ctx.insert(
        "count_en_progreso".into(),
        json!(status_counts.get("en_progreso").copied().unwrap_or(0)),
    );
    ctx.insert(
        "count_pendiente".into(),
        json!(status_counts.get("pendiente").copied().unwrap_or(0)),
    );
    ctx.insert(
        "count_al_dia".into(),
        json!(status_counts.get("al_dia").copied().unwrap_or(0)),
    );
    ctx.insert(
        "count_completado".into(),
        json!(status_counts.get("completado").copied().unwrap_or(0)),
    );
    ctx.insert(
        "count_wishlist".into(),
        json!(status_counts.get("wishlist").copied().unwrap_or(0)),
    );
    ctx.insert("continuing".into(), json!(continuing));
    ctx.insert("recommendations".into(), json!(recommendations));
    ctx.insert("duel".into(), json!(duel));
    ctx.insert("wishlist".into(), json!(wishlist));
    ctx.insert("recent_completed".into(), json!(recent_completed));
    ctx.insert("upcoming".into(), json!(upcoming));
    ctx.insert("activity".into(), json!(activity));
    ctx.insert("goals".into(), json!(goals));
    ctx.insert("current_year".into(), json!(year));
    ctx.insert("show_onboarding_hint".into(), json!(show_onboarding_hint));

    state.render("home.html", serde_json::Value::Object(ctx))
}

pub async fn bienvenida_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let counts_by_type = user_opt
        .as_ref()
        .and_then(|u| state.db.with_conn(|c| count_by_media_type(c, u.id)).ok())
        .unwrap_or_default();
    let mut ctx = base_context(user_opt.as_ref(), &all_users, "bienvenida", "Bienvenida");
    ctx.insert("counts_by_type".into(), json!(counts_by_type));
    state.render("bienvenida.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct BienvenidaForm {
    pub nombre: Option<String>,
    pub idioma: Option<String>,
    pub tema: Option<String>,
    pub escala_nota: Option<String>,
    pub accion: Option<String>,
    pub medios_present: Option<String>,
    pub reset_colors: Option<String>,
    pub media_libro: Option<String>,
    pub media_pelicula: Option<String>,
    pub media_serie: Option<String>,
    pub media_anime: Option<String>,
    pub media_manga: Option<String>,
    pub media_videojuego: Option<String>,
    pub media_podcast: Option<String>,
    pub color_libro: Option<String>,
    pub color_pelicula: Option<String>,
    pub color_serie: Option<String>,
    pub color_anime: Option<String>,
    pub color_manga: Option<String>,
    pub color_videojuego: Option<String>,
    pub color_podcast: Option<String>,
}

fn collect_selected_media(
    media_libro: &Option<String>,
    media_pelicula: &Option<String>,
    media_serie: &Option<String>,
    media_anime: &Option<String>,
    media_manga: &Option<String>,
    media_videojuego: &Option<String>,
    media_podcast: &Option<String>,
) -> Vec<MediaType> {
    let pairs = [
        (media_libro, MediaType::Libro),
        (media_pelicula, MediaType::Pelicula),
        (media_serie, MediaType::Serie),
        (media_anime, MediaType::Anime),
        (media_manga, MediaType::Manga),
        (media_videojuego, MediaType::Videojuego),
        (media_podcast, MediaType::Podcast),
    ];
    pairs
        .into_iter()
        .filter(|(opt, _)| opt.is_some())
        .map(|(_, mt)| mt)
        .collect()
}

pub async fn bienvenida_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<BienvenidaForm>,
) -> Response {
    let idioma = form.idioma.as_deref().unwrap_or("es");
    let tema = form.tema.as_deref().unwrap_or("vintage-dark");
    let escala = form.escala_nota.as_deref().unwrap_or("stars_5");
    let enabled_csv = if form.medios_present.is_some() {
        let selected = collect_selected_media(
            &form.media_libro,
            &form.media_pelicula,
            &form.media_serie,
            &form.media_anime,
            &form.media_manga,
            &form.media_videojuego,
            &form.media_podcast,
        );
        MediaType::to_enabled_csv(&selected)
    } else {
        None
    };

    let colors_json = if form.reset_colors.is_some() {
        None
    } else {
        let mut cmap = std::collections::BTreeMap::new();
        for (mt, val) in [
            (MediaType::Libro, form.color_libro.as_deref()),
            (MediaType::Pelicula, form.color_pelicula.as_deref()),
            (MediaType::Serie, form.color_serie.as_deref()),
            (MediaType::Anime, form.color_anime.as_deref()),
            (MediaType::Manga, form.color_manga.as_deref()),
            (MediaType::Videojuego, form.color_videojuego.as_deref()),
            (MediaType::Podcast, form.color_podcast.as_deref()),
        ] {
            if let Some(c) = val.map(str::trim) {
                if MediaType::is_valid_hex_color(c) {
                    cmap.insert(mt.as_str().to_string(), c.to_lowercase());
                }
            }
        }
        MediaType::serialize_category_colors(&cmap)
    };

    let created_user = state
        .db
        .with_conn(|c| {
            mc_core::config::set_setting_kv(c, "ONBOARDING_DONE", "1")?;
            if let Some(u) = user_opt.as_ref() {
                c.execute(
                    "UPDATE usuarios SET idioma_preferido = ?1, tema = ?2, escala_nota = ?3, enabled_media_types = ?4, category_colors = ?5, onboarding_done = 1 WHERE id = ?6",
                    rusqlite::params![idioma, tema, escala, enabled_csv, colors_json, u.id],
                )?;
                Ok(None)
            } else if let Some(nombre) = form.nombre.as_deref().filter(|s| !s.trim().is_empty()) {
                let u = create_usuario(c, nombre, None)?;
                c.execute(
                    "UPDATE usuarios SET idioma_preferido = ?1, tema = ?2, escala_nota = ?3, enabled_media_types = ?4, category_colors = ?5, onboarding_done = 1 WHERE id = ?6",
                    rusqlite::params![idioma, tema, escala, enabled_csv, colors_json, u.id],
                )?;
                Ok(Some(u))
            } else {
                Ok(None)
            }
        })
        .ok()
        .flatten();

    let dest = if form.accion.as_deref() == Some("importar") {
        "/importar"
    } else {
        "/"
    };
    let mut resp = Redirect::to(dest).into_response();
    if let Some(new_u) = created_user {
        let cfg = state.settings_snapshot();
        if let Ok(tok) = sign_session(new_u.id, new_u.sesion_version, &state.session_secret) {
            if let Ok(hv) = HeaderValue::from_str(&build_session_cookie(&tok, cfg.secure_cookies)) {
                resp.headers_mut().append(header::SET_COOKIE, hv);
            }
        }
    }
    resp
}

pub async fn bienvenida_omitir(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let _ = state.db.with_conn(|c| {
        mc_core::config::set_setting_kv(c, "ONBOARDING_DONE", "1")?;
        if let Some(u) = user_opt.as_ref() {
            c.execute(
                "UPDATE usuarios SET onboarding_done = 1 WHERE id = ?1",
                rusqlite::params![u.id],
            )?;
        }
        Ok(())
    });
    Redirect::to("/").into_response()
}

#[derive(Deserialize)]
pub struct PaletaQuery {
    pub q: Option<String>,
    pub tipo: Option<String>,
    pub lang: Option<String>,
    pub mode: Option<String>,
}

fn tmdb_lang_from_short(lang: &str, fallback: &str) -> String {
    match lang.trim().to_lowercase().as_str() {
        "es" => "es-ES".to_string(),
        "en" => "en-US".to_string(),
        "orig" => "en-US".to_string(),
        _ => {
            if fallback.trim().is_empty() {
                "es-ES".to_string()
            } else {
                fallback.trim().to_string()
            }
        }
    }
}

fn search_result_to_json(r: ProviderSearchResult, fallback_mt: MediaType) -> serde_json::Value {
    let mt = r.media_type.unwrap_or(fallback_mt);
    json!({
        "source": r.source,
        "external_id": r.external_id,
        "media_type": mt.as_str(),
        "title": r.title,
        "year": r.year,
        "creator": r.creator,
        "overview": r.overview,
        "cover_url": r.cover_url,
    })
}

pub async fn paleta(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(params): Query<PaletaQuery>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let q = params.q.unwrap_or_default().trim().to_string();
    let tipo_s = params.tipo.unwrap_or_default().trim().to_string();
    let lang = params.lang.unwrap_or_else(|| user.idioma_preferido.clone());
    let mode = params
        .mode
        .unwrap_or_else(|| "local".to_string())
        .trim()
        .to_lowercase();
    let cfg = state.settings_snapshot();
    let tmdb_lang = tmdb_lang_from_short(&lang, &cfg.tmdb_language);
    let timeout_dur = Duration::from_secs(8);

    let detected = detect_input(&q);
    let detected_info = match &detected {
        DetectedInput::Isbn { isbn } => Some(
            json!({ "kind": "isbn", "label": format!("ISBN detectado: {isbn}"), "value": isbn, "tipo": "libro" }),
        ),
        DetectedInput::Imdb { id } => Some(
            json!({ "kind": "imdb", "label": format!("IMDb detectado: {id}"), "value": id, "tipo": "pelicula" }),
        ),
        DetectedInput::Tmdb { media_type, id } => Some(
            json!({ "kind": "tmdb", "label": format!("TMDB ({}) detectado: {id}", media_type.label_es()), "value": id, "tipo": media_type.as_str() }),
        ),
        DetectedInput::Steam { app_id } => Some(
            json!({ "kind": "steam", "label": format!("Steam App detectado: {app_id}"), "value": app_id, "tipo": "videojuego" }),
        ),
        DetectedInput::AniList { media_type, id } => Some(
            json!({ "kind": "anilist", "label": format!("AniList ({}) detectado: {id}", media_type.label_es()), "value": id, "tipo": media_type.as_str() }),
        ),
        DetectedInput::RssUrl { url } => Some(
            json!({ "kind": "rss", "label": "Feed RSS/Atom de podcast detectado", "value": url, "tipo": "podcast" }),
        ),
        DetectedInput::Text { .. } => None,
    };

    let mut external_results: Vec<serde_json::Value> = Vec::new();

    // 1. Si el detector reconoció un ID/URL concreto, consultarlo en vivo
    match &detected {
        DetectedInput::Isbn { isbn } => {
            if let Ok(Ok(Some(d))) = tokio::time::timeout(
                timeout_dur,
                mc_core::providers::openlibrary::fetch_by_isbn(isbn),
            )
            .await
            {
                external_results.push(json!({
                    "source": "openlibrary",
                    "external_id": isbn,
                    "media_type": "libro",
                    "title": d.title.unwrap_or_else(|| isbn.clone()),
                    "year": d.year,
                    "creator": d.creator,
                    "overview": d.overview.unwrap_or_default(),
                    "cover_url": d.cover_url,
                }));
            }
        }
        DetectedInput::Tmdb { media_type, id } if !cfg.tmdb_api_key.is_empty() => {
            if let Ok(tid) = id.parse::<i64>() {
                let det = if *media_type == MediaType::Pelicula {
                    tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tmdb::fetch_movie_details(
                            tid,
                            &cfg.tmdb_api_key,
                            &tmdb_lang,
                        ),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .flatten()
                } else {
                    tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tmdb::fetch_tv_details(
                            tid,
                            &cfg.tmdb_api_key,
                            &tmdb_lang,
                        ),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .flatten()
                };
                if let Some(d) = det {
                    external_results.push(json!({
                        "source": "tmdb",
                        "external_id": id,
                        "media_type": media_type.as_str(),
                        "title": d.title.unwrap_or_else(|| id.clone()),
                        "year": d.year,
                        "creator": d.creator,
                        "overview": d.overview.unwrap_or_default(),
                        "cover_url": d.cover_url,
                    }));
                }
            }
        }
        DetectedInput::Steam { app_id } => {
            external_results.push(json!({
                "source": "steam",
                "external_id": app_id,
                "media_type": "videojuego",
                "title": format!("Steam App #{app_id}"),
                "year": serde_json::Value::Null,
                "creator": serde_json::Value::Null,
                "overview": "Importado desde URL de Steam Store.",
                "cover_url": mc_core::providers::steam_store::vertical_cover_url(app_id),
            }));
        }
        DetectedInput::AniList { media_type, id } => {
            if let Ok(aid) = id.parse::<i64>() {
                if let Ok(Ok(Some(d))) = tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::anilist::fetch_details(aid, *media_type),
                )
                .await
                {
                    external_results.push(json!({
                        "source": "anilist",
                        "external_id": id,
                        "media_type": media_type.as_str(),
                        "title": d.title.unwrap_or_else(|| id.clone()),
                        "year": d.year,
                        "creator": d.creator,
                        "overview": d.overview.unwrap_or_default(),
                        "cover_url": d.cover_url,
                    }));
                }
            }
        }
        DetectedInput::RssUrl { url } => {
            if let Ok(Ok(pf)) = tokio::time::timeout(
                timeout_dur,
                mc_core::providers::itunes_rss::fetch_and_parse_feed(url),
            )
            .await
            {
                external_results.push(json!({
                    "source": "rss",
                    "external_id": url,
                    "media_type": "podcast",
                    "title": if pf.title.is_empty() { url.clone() } else { pf.title },
                    "year": serde_json::Value::Null,
                    "creator": pf.author,
                    "overview": pf.description,
                    "cover_url": pf.cover_url,
                }));
            }
        }
        DetectedInput::Imdb { id } if !cfg.tmdb_api_key.is_empty() => {
            if let Ok(Ok(res)) = tokio::time::timeout(
                timeout_dur,
                mc_core::providers::tmdb::search(
                    id,
                    MediaType::Pelicula,
                    &cfg.tmdb_api_key,
                    &tmdb_lang,
                ),
            )
            .await
            {
                for r in res.into_iter().take(4) {
                    external_results.push(search_result_to_json(r, MediaType::Pelicula));
                }
            }
        }
        _ => {}
    }

    // 2. Búsqueda externa por texto cuando mode == "externo"
    if mode == "externo" && !q.is_empty() && external_results.is_empty() {
        match tipo_s.as_str() {
            "libro" => {
                if let Ok(Ok(res)) = tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::googlebooks::search(&q, &cfg.google_books_api_key, 8),
                )
                .await
                {
                    for r in res {
                        external_results.push(search_result_to_json(r, MediaType::Libro));
                    }
                }
                if external_results.is_empty() {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::openlibrary::search(&q, 8),
                    )
                    .await
                    {
                        for r in res {
                            external_results.push(search_result_to_json(r, MediaType::Libro));
                        }
                    }
                }
            }
            "pelicula" => {
                if !cfg.tmdb_api_key.is_empty() {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tmdb::search(
                            &q,
                            MediaType::Pelicula,
                            &cfg.tmdb_api_key,
                            &tmdb_lang,
                        ),
                    )
                    .await
                    {
                        for r in res.into_iter().take(8) {
                            external_results.push(search_result_to_json(r, MediaType::Pelicula));
                        }
                    }
                }
                if external_results.is_empty() {
                    let cover = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::wikipedia::find_cover(&q),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .flatten();
                    external_results.push(json!({
                        "source": "wikipedia",
                        "external_id": q,
                        "media_type": "pelicula",
                        "title": q,
                        "year": serde_json::Value::Null,
                        "creator": serde_json::Value::Null,
                        "overview": "",
                        "cover_url": cover,
                    }));
                }
            }
            "serie" => {
                if !cfg.tmdb_api_key.is_empty() {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::tmdb::search(
                            &q,
                            MediaType::Serie,
                            &cfg.tmdb_api_key,
                            &tmdb_lang,
                        ),
                    )
                    .await
                    {
                        for r in res.into_iter().take(8) {
                            external_results.push(search_result_to_json(r, MediaType::Serie));
                        }
                    }
                }
                if external_results.is_empty() {
                    if let Ok(Ok(res)) =
                        tokio::time::timeout(timeout_dur, mc_core::providers::tvmaze::search(&q))
                            .await
                    {
                        for r in res.into_iter().take(8) {
                            external_results.push(search_result_to_json(r, MediaType::Serie));
                        }
                    }
                }
            }
            "anime" => {
                if let Ok(Ok(res)) = tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::anilist::search(&q, MediaType::Anime, 8),
                )
                .await
                {
                    for r in res {
                        external_results.push(search_result_to_json(r, MediaType::Anime));
                    }
                }
            }
            "manga" => {
                if let Ok(Ok(res)) = tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::anilist::search(&q, MediaType::Manga, 8),
                )
                .await
                {
                    for r in res {
                        external_results.push(search_result_to_json(r, MediaType::Manga));
                    }
                }
            }
            "videojuego" => {
                if let Ok(Ok(res)) =
                    tokio::time::timeout(timeout_dur, mc_core::providers::steam_store::search(&q))
                        .await
                {
                    for r in res.into_iter().take(6) {
                        external_results.push(search_result_to_json(r, MediaType::Videojuego));
                    }
                }
                if !cfg.rawg_api_key.is_empty() {
                    if let Ok(Ok(res)) = tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::igdb_rawg::rawg_search(&q, &cfg.rawg_api_key, 4),
                    )
                    .await
                    {
                        for r in res {
                            external_results.push(search_result_to_json(r, MediaType::Videojuego));
                        }
                    }
                }
            }
            "podcast" => {
                if let Ok(Ok(res)) = tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::itunes_rss::search_itunes(&q, 8),
                )
                .await
                {
                    for r in res {
                        external_results.push(search_result_to_json(r, MediaType::Podcast));
                    }
                }
            }
            _ => {
                // Mix rápido en paralelo (Todos): libros + TV + juegos Steam + anime AniList
                let q_b = q.clone();
                let q_tv = q.clone();
                let q_g = q.clone();
                let q_a = q.clone();
                let gb_key = cfg.google_books_api_key.clone();
                let tmdb_key = cfg.tmdb_api_key.clone();
                let tmdb_l = tmdb_lang.clone();
                let (books, shows, games, animes) = tokio::join!(
                    tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::googlebooks::search(&q_b, &gb_key, 3)
                    ),
                    async {
                        if !tmdb_key.is_empty() {
                            tokio::time::timeout(
                                timeout_dur,
                                mc_core::providers::tmdb::search(
                                    &q_tv,
                                    MediaType::Serie,
                                    &tmdb_key,
                                    &tmdb_l,
                                ),
                            )
                            .await
                        } else {
                            tokio::time::timeout(
                                timeout_dur,
                                mc_core::providers::tvmaze::search(&q_tv),
                            )
                            .await
                        }
                    },
                    tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::steam_store::search(&q_g)
                    ),
                    tokio::time::timeout(
                        timeout_dur,
                        mc_core::providers::anilist::search(&q_a, MediaType::Anime, 3)
                    ),
                );
                if let Ok(Ok(res)) = books {
                    for r in res.into_iter().take(3) {
                        external_results.push(search_result_to_json(r, MediaType::Libro));
                    }
                }
                if let Ok(Ok(res)) = shows {
                    for r in res.into_iter().take(3) {
                        external_results.push(search_result_to_json(r, MediaType::Serie));
                    }
                }
                if let Ok(Ok(res)) = games {
                    for r in res.into_iter().take(3) {
                        external_results.push(search_result_to_json(r, MediaType::Videojuego));
                    }
                }
                if let Ok(Ok(res)) = animes {
                    for r in res.into_iter().take(3) {
                        external_results.push(search_result_to_json(r, MediaType::Anime));
                    }
                }
            }
        }
    }

    let media_types = MediaType::from_str(&tipo_s).ok().into_iter().collect();

    let local_results = if q.is_empty() || mode == "externo" {
        vec![]
    } else {
        state
            .db
            .with_conn(|c| {
                query_catalog(
                    c,
                    user.id,
                    &CatalogQuery {
                        q: Some(q.clone()),
                        media_types,
                        per_page: 12,
                        page: 1,
                        sort_by: Some("updated_at".to_string()),
                        sort_desc: true,
                        ..Default::default()
                    },
                )
            })
            .map(|p| p.items)
            .unwrap_or_default()
    };

    let ctx = json!({
        "q": q,
        "tipo": tipo_s,
        "lang": lang,
        "mode": mode,
        "detected": detected_info,
        "results": local_results,
        "external_results": external_results,
        "escala_nota": user.escala_nota.as_str(),
    });
    state.render("partials/paleta_results.html", ctx)
}

pub async fn descubrir(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let existing_titles: std::collections::HashSet<String> = state
        .db
        .with_conn(|c| {
            let mut stmt =
                c.prepare("SELECT LOWER(TRIM(title)) FROM media_items WHERE usuario_id = ?1")?;
            let rows = stmt.query_map(rusqlite::params![user.id], |r| r.get::<_, String>(0))?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let top_creators: Vec<(String, String)> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT creator, media_type FROM media_items
                 WHERE usuario_id = ?1 AND creator IS NOT NULL AND TRIM(creator) != ''
                   AND rating_100 IS NOT NULL
                 ORDER BY rating_100 DESC LIMIT 3",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let cfg = state.settings_snapshot();
    let timeout_dur = Duration::from_secs(6);
    let mut recs: Vec<serde_json::Value> = Vec::new();
    for (creator, mt_s) in top_creators {
        let mt = MediaType::from_str(&mt_s).unwrap_or(MediaType::Libro);
        let found: Vec<ProviderSearchResult> = match mt {
            MediaType::Libro => tokio::time::timeout(
                timeout_dur,
                mc_core::providers::openlibrary::search(&creator, 4),
            )
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default(),
            MediaType::Anime | MediaType::Manga => tokio::time::timeout(
                timeout_dur,
                mc_core::providers::anilist::search(&creator, mt, 4),
            )
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default(),
            MediaType::Pelicula | MediaType::Serie if !cfg.tmdb_api_key.is_empty() => {
                tokio::time::timeout(
                    timeout_dur,
                    mc_core::providers::tmdb::search(
                        &creator,
                        mt,
                        &cfg.tmdb_api_key,
                        &cfg.tmdb_language,
                    ),
                )
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default()
            }
            MediaType::Serie => {
                tokio::time::timeout(timeout_dur, mc_core::providers::tvmaze::search(&creator))
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
            }
            MediaType::Videojuego => tokio::time::timeout(
                timeout_dur,
                mc_core::providers::steam_store::search(&creator),
            )
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default(),
            _ => vec![],
        };
        for r in found {
            if !existing_titles.contains(&r.title.trim().to_lowercase()) {
                recs.push(search_result_to_json(r, mt));
            }
            if recs.len() >= 6 {
                break;
            }
        }
        if recs.len() >= 6 {
            break;
        }
    }

    state.render(
        "partials/paleta_results.html",
        json!({
            "q": "",
            "tipo": "",
            "lang": user.idioma_preferido,
            "mode": "externo",
            "detected": serde_json::Value::Null,
            "results": [],
            "external_results": recs,
            "escala_nota": user.escala_nota.as_str(),
        }),
    )
}

#[derive(Deserialize)]
pub struct TiempoQuery {
    pub minutos: Option<i64>,
    pub tipo: Option<String>,
}

pub async fn tengo_tiempo(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(params): Query<TiempoQuery>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let mins = params.minutos.unwrap_or(90).clamp(10, 600);
    let media_types = params
        .tipo
        .as_deref()
        .and_then(|s| MediaType::from_str(s).ok())
        .into_iter()
        .collect();

    let items = state
        .db
        .with_conn(|c| {
            query_catalog(
                c,
                user.id,
                &CatalogQuery {
                    media_types,
                    include_statuses: vec![MediaStatus::Pendiente, MediaStatus::EnProgreso],
                    max_duration_minutes: Some(mins),
                    per_page: 6,
                    page: 1,
                    sort_by: Some("public_rating".to_string()),
                    sort_desc: true,
                    ..Default::default()
                },
            )
        })
        .map(|p| p.items)
        .unwrap_or_default();

    state.render(
        "partials/suggestions_panel.html",
        json!({
            "heading": format!("Para {mins} minutos o menos"),
            "items": items,
            "escala_nota": user.escala_nota.as_str(),
        }),
    )
}

pub async fn sugerencia(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let recs = state
        .db
        .with_conn(|c| recommend_local(c, user.id, 6))
        .unwrap_or_default();
    let items: Vec<_> = recs.into_iter().map(|r| r.item).collect();
    state.render(
        "partials/suggestions_panel.html",
        json!({
            "heading": "Porque te gustó…",
            "items": items,
            "escala_nota": user.escala_nota.as_str(),
        }),
    )
}

pub async fn duelo(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let recs = state
        .db
        .with_conn(|c| duel_of_three(c, user.id))
        .unwrap_or_default();
    let items: Vec<_> = recs.into_iter().map(|r| r.item).collect();
    state.render(
        "partials/suggestions_panel.html",
        json!({
            "heading": "Duelo de 3",
            "items": items,
            "escala_nota": user.escala_nota.as_str(),
        }),
    )
}
