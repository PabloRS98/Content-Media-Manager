use axum::{
    extract::{Extension, Query, State},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use mc_core::models::{BookFormat, MediaStatus, MediaType, Priority};
use mc_core::numeros::{parse_non_negative_f64, parse_positive_i64, rating_to_100};
use mc_core::repo::{
    add_item_to_lista, create_item, delete_item, list_generos, list_listas, list_tags,
    list_usuarios, person_profile, query_catalog, sagas_summary, update_status_and_rating,
    CatalogQuery, NewMediaItem,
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

    let media_types: Vec<MediaType> = p
        .tipo
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "todos")
        .and_then(|s| MediaType::from_str(s).ok())
        .into_iter()
        .collect();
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
    let total_pages = ((cat_page.total as f64) / (per_page as f64)).ceil().max(1.0) as usize;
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

pub async fn completar_portadas(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let uid = user.id;
    let data_dir = state.data_dir();
    let db = state.db.clone();
    let jobs = state.jobs.clone();

    tokio::spawn(async move {
        let missing: Vec<(i64, String)> = db
            .with_conn(|c| {
                let mut stmt = c.prepare(
                    "SELECT id, cover_url FROM media_items
                     WHERE usuario_id = ?1 AND (cover_local IS NULL OR cover_local = '')
                       AND cover_url IS NOT NULL AND cover_url != ''
                     LIMIT 50",
                )?;
                let rows = stmt.query_map(rusqlite::params![uid], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                Ok(rows.filter_map(|x| x.ok()).collect())
            })
            .unwrap_or_default();

        let mut ok_count = 0usize;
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
        }
        jobs.record(
            "completar_portadas",
            "ok",
            &format!("Portadas cacheadas: {ok_count}"),
        );
    });

    (
        StatusCode::OK,
        [(
            "HX-Trigger",
            hx_toast_header("Completando portadas en segundo plano…", "info", None),
        )],
        "Completando portadas en segundo plano…",
    )
        .into_response()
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
        Ok(created) => Redirect::to(&format!("/item/{}", created.id)).into_response(),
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

    let mut ctx = base_context(Some(user), &all_users, "catalogo", &format!("Persona: {nombre}"));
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
