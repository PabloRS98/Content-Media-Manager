use axum::{
    extract::{Extension, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    Form, Json,
};
use chrono::{Datelike, Utc};
use mc_core::config::get_setting_kv;
use mc_core::domain::{compute_activity_stats, duel_of_three, recommend_local};
use mc_core::models::{MediaStatus, MediaType};
use mc_core::providers::{detect_input, DetectedInput};
use mc_core::repo::{
    count_by_status, create_usuario, list_annual_goals, list_usuarios, query_catalog, CatalogQuery,
};
use serde::Deserialize;
use serde_json::json;
use std::str::FromStr;

use crate::middleware::{require_user_or_redirect, CurrentUser};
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

    let status_counts = state
        .db
        .with_conn(|c| count_by_status(c, uid))
        .unwrap_or_default();
    let total_items: i64 = status_counts.values().sum();

    let continuing = state
        .db
        .with_conn(|c| {
            query_catalog(
                c,
                uid,
                &CatalogQuery {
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
    let upcoming: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, media_type, release_date, cover_local, cover_url
                 FROM media_items
                 WHERE usuario_id = ?1 AND release_date IS NOT NULL AND release_date >= ?2
                 ORDER BY release_date ASC LIMIT 8",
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
            Ok(rows.filter_map(|x| x.ok()).collect())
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

    let show_onboarding_hint = total_items == 0
        && state
            .db
            .with_conn(|c| get_setting_kv(c, "ONBOARDING_DONE"))
            .ok()
            .flatten()
            .is_none();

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
    let ctx = base_context(user_opt.as_ref(), &all_users, "bienvenida", "Bienvenida");
    state.render("bienvenida.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct BienvenidaForm {
    pub nombre: Option<String>,
    pub idioma: Option<String>,
    pub tema: Option<String>,
    pub escala_nota: Option<String>,
    pub accion: Option<String>,
}

pub async fn bienvenida_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<BienvenidaForm>,
) -> Response {
    let idioma = form.idioma.as_deref().unwrap_or("es");
    let tema = form.tema.as_deref().unwrap_or("vintage-dark");
    let escala = form.escala_nota.as_deref().unwrap_or("stars_5");

    let _ = state.db.with_conn(|c| {
        mc_core::config::set_setting_kv(c, "ONBOARDING_DONE", "1")?;
        if let Some(u) = user_opt.as_ref() {
            c.execute(
                "UPDATE usuarios SET idioma_preferido = ?1, tema = ?2, escala_nota = ?3 WHERE id = ?4",
                rusqlite::params![idioma, tema, escala, u.id],
            )?;
        } else if let Some(nombre) = form.nombre.as_deref().filter(|s| !s.trim().is_empty()) {
            let u = create_usuario(c, nombre, None)?;
            c.execute(
                "UPDATE usuarios SET idioma_preferido = ?1, tema = ?2, escala_nota = ?3 WHERE id = ?4",
                rusqlite::params![idioma, tema, escala, u.id],
            )?;
        }
        Ok(())
    });

    if form.accion.as_deref() == Some("importar") {
        Redirect::to("/importar").into_response()
    } else {
        Redirect::to("/").into_response()
    }
}

#[derive(Deserialize)]
pub struct PaletaQuery {
    pub q: Option<String>,
    pub tipo: Option<String>,
    pub lang: Option<String>,
    pub mode: Option<String>,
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
    let detected = detect_input(&q);
    let detected_info = match &detected {
        DetectedInput::Isbn { isbn } => Some(json!({ "kind": "isbn", "label": format!("ISBN detectado: {isbn}"), "value": isbn, "tipo": "libro" })),
        DetectedInput::Imdb { id } => Some(json!({ "kind": "imdb", "label": format!("IMDb detectado: {id}"), "value": id, "tipo": "pelicula" })),
        DetectedInput::Tmdb { media_type, id } => Some(json!({ "kind": "tmdb", "label": format!("TMDB ({}) detectado: {id}", media_type.label_es()), "value": id, "tipo": media_type.as_str() })),
        DetectedInput::Steam { app_id } => Some(json!({ "kind": "steam", "label": format!("Steam App detectado: {app_id}"), "value": app_id, "tipo": "videojuego" })),
        DetectedInput::AniList { media_type, id } => Some(json!({ "kind": "anilist", "label": format!("AniList ({}) detectado: {id}", media_type.label_es()), "value": id, "tipo": media_type.as_str() })),
        DetectedInput::RssUrl { url } => Some(json!({ "kind": "rss", "label": "Feed RSS/Atom de podcast detectado", "value": url, "tipo": "podcast" })),
        DetectedInput::Text { .. } => None,
    };

    let media_types = params
        .tipo
        .as_deref()
        .and_then(|s| MediaType::from_str(s).ok())
        .into_iter()
        .collect();

    let local_results = if q.is_empty() {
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
        "tipo": params.tipo.unwrap_or_default(),
        "lang": params.lang.unwrap_or_else(|| user.idioma_preferido.clone()),
        "mode": params.mode.unwrap_or_else(|| "buscar".to_string()),
        "detected": detected_info,
        "results": local_results,
        "escala_nota": user.escala_nota.as_str(),
    });
    state.render("partials/paleta_results.html", ctx)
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
