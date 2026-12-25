use axum::{
    extract::{Extension, Multipart, Path, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    Form,
};
use chrono::Utc;
use mc_core::covers::save_cover_bytes;
use mc_core::models::{BookFormat, MediaStatus, MediaType, Priority};
use mc_core::numeros::{parse_non_negative_f64, parse_positive_i64, rating_to_100};
use mc_core::repo::{
    add_book_quote, add_consumo, add_external_id, add_reading_session, compute_episode_stats,
    create_house_recommendation, create_item, delete_item, get_external_ids, get_item_by_id,
    list_book_quotes, list_consumos, list_episodes, list_listas, list_season_meta, list_usuarios,
    pop_undo_action, push_undo_action, set_item_generos, set_item_tags, toggle_episode_watched,
    update_status_and_rating, upsert_season_meta, NewMediaItem,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::str::FromStr;

use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::{base_context, hx_toast_header};
use crate::AppState;

pub async fn detail(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let item = match state.db.with_conn(|c| get_item_by_id(c, user.id, id)) {
        Ok(Some(it)) => it,
        _ => return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response(),
    };

    let episodes = if item.media_type.is_episodic() {
        state
            .db
            .with_conn(|c| list_episodes(c, id))
            .unwrap_or_default()
    } else {
        vec![]
    };
    let season_meta = state
        .db
        .with_conn(|c| list_season_meta(c, id))
        .unwrap_or_default();
    let mut seasons_map: BTreeMap<i64, Vec<mc_core::models::Episode>> = BTreeMap::new();
    for ep in episodes {
        if !item.include_specials && ep.season_number == 0 {
            continue;
        }
        seasons_map.entry(ep.season_number).or_default().push(ep);
    }
    let mut active_season: Option<i64> = None;
    let seasons: Vec<serde_json::Value> = seasons_map
        .into_iter()
        .map(|(sn, eps)| {
            let watched = eps.iter().filter(|e| e.watched).count();
            let total = eps.len();
            if active_season.is_none() && watched < total && sn > 0 {
                active_season = Some(sn);
            }
            let meta = season_meta.iter().find(|m| m.season_number == sn);
            json!({
                "number": sn,
                "label": if sn == 0 { "Especiales (S00)".to_string() } else { format!("Temporada {sn}") },
                "watched": watched,
                "total": total,
                "episodes": eps,
                "rating_100": meta.and_then(|m| m.rating_100),
                "review": meta.map(|m| m.review.clone()).unwrap_or_default(),
            })
        })
        .collect();

    let consumos = state
        .db
        .with_conn(|c| list_consumos(c, id))
        .unwrap_or_default();
    let quotes = state
        .db
        .with_conn(|c| list_book_quotes(c, id))
        .unwrap_or_default();
    let all_listas = state
        .db
        .with_conn(|c| list_listas(c, user.id))
        .unwrap_or_default();

    // En otras cuentas de casa (si está habilitado compartir actividad)
    let house_copies: Vec<serde_json::Value> =
        if user.compartir_actividad_casa && all_users.len() > 1 {
            state
                .db
                .with_conn(|c| {
                    let mut stmt = c.prepare(
                        "SELECT u.nombre, m.status, m.rating_100
                     FROM media_items m JOIN usuarios u ON u.id = m.usuario_id
                     WHERE m.usuario_id != ?1 AND u.compartir_actividad_casa = 1
                       AND m.media_type = ?2 AND LOWER(m.title) = LOWER(?3)",
                    )?;
                    let rows = stmt.query_map(
                        rusqlite::params![user.id, item.media_type.as_str(), item.title],
                        |r| {
                            Ok(json!({
                                "usuario": r.get::<_, String>(0)?,
                                "status": r.get::<_, String>(1)?,
                                "rating_100": r.get::<_, Option<i64>>(2)?,
                            }))
                        },
                    )?;
                    Ok(rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default()
        } else {
            vec![]
        };

    let today_s = Utc::now().format("%Y-%m-%d").to_string();
    let mut ctx = base_context(Some(user), &all_users, "catalogo", &item.title);
    ctx.insert("item".into(), json!(item));
    ctx.insert("seasons".into(), json!(seasons));
    ctx.insert("active_season".into(), json!(active_season.unwrap_or(1)));
    ctx.insert("consumos".into(), json!(consumos));
    ctx.insert("quotes".into(), json!(quotes));
    ctx.insert("all_listas".into(), json!(all_listas));
    ctx.insert("house_copies".into(), json!(house_copies));
    ctx.insert("today".into(), json!(today_s));

    state.render("item_detail.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct EstadoForm {
    pub status: String,
    pub compact: Option<String>,
}

pub async fn estado(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<EstadoForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Ok(new_status) = MediaStatus::from_str(&form.status) else {
        return (StatusCode::BAD_REQUEST, "Estado inválido").into_response();
    };
    let prev = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten();
    let Some(prev_item) = prev else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };
    let undo_id = state
        .db
        .with_conn(|c| {
            push_undo_action(
                c,
                user.id,
                "estado",
                &format!("Cambiar estado de {}", prev_item.title),
                &json!({ "item_id": id, "prev_status": prev_item.status.as_str() }),
            )
        })
        .ok();

    let updated = state
        .db
        .with_conn(|c| update_status_and_rating(c, user.id, id, Some(new_status), None, None))
        .ok()
        .flatten();
    let Some(it) = updated else {
        return (StatusCode::NOT_FOUND, "Error actualizando").into_response();
    };

    let undo_url = undo_id.map(|u| format!("/deshacer/{u}"));
    let label = it.media_type.estado_label(it.status);
    let mut resp = state.render(
        "partials/item_status_control.html",
        json!({
            "item": it,
            "compact": form.compact.as_deref() == Some("1"),
        }),
    );
    if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header(
        &format!("Estado actualizado a «{label}»"),
        "ok",
        undo_url.as_deref(),
    )) {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

#[derive(Deserialize)]
pub struct NotaForm {
    pub rating: Option<String>,
}

pub async fn nota(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<NotaForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let rating_100 = form
        .rating
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(parse_non_negative_f64)
        .and_then(|v| rating_to_100(v, user.escala_nota.as_str()));
    let updated = state
        .db
        .with_conn(|c| update_status_and_rating(c, user.id, id, None, Some(rating_100), None))
        .ok()
        .flatten();
    let Some(it) = updated else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };

    let mut resp = state.render(
        "partials/item_rating_control.html",
        json!({
            "item": it,
            "escala_nota": user.escala_nota.as_str(),
        }),
    );
    if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header("Nota guardada", "ok", None))
    {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

pub async fn favorito(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Some(curr) = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };
    let new_fav = !curr.is_favorite;
    let updated = state
        .db
        .with_conn(|c| update_status_and_rating(c, user.id, id, None, None, Some(new_fav)))
        .ok()
        .flatten()
        .unwrap_or(curr);

    let msg = if new_fav {
        "Añadido a favoritos"
    } else {
        "Quitado de favoritos"
    };
    let mut resp = state.render("partials/item_fav_control.html", json!({ "item": updated }));
    if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header(msg, "ok", None)) {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

#[derive(Deserialize)]
pub struct ProgresoForm {
    pub delta: Option<String>,
    pub value: Option<String>,
}

pub async fn progreso(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<ProgresoForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Some(curr) = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };

    // Si es episódico y solo envían delta=+1, marcamos el siguiente episodio visto
    if curr.media_type.is_episodic() && form.value.is_none() {
        if let Some(next_ep_id) = curr.episode_stats.as_ref().and_then(|s| s.next_episode_id) {
            let _ = state
                .db
                .with_conn(|c| toggle_episode_watched(c, user.id, next_ep_id, true));
            let updated = state
                .db
                .with_conn(|c| get_item_by_id(c, user.id, id))
                .ok()
                .flatten()
                .unwrap_or(curr);
            let mut resp = state.render(
                "partials/item_progress_control.html",
                json!({ "item": updated }),
            );
            if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header(
                "Episodio marcado como visto",
                "ok",
                None,
            )) {
                resp.headers_mut().insert("HX-Trigger", hv);
            }
            return resp;
        }
    }

    let cur_val = curr.progress_current.unwrap_or(0.0);
    let next_val = if let Some(v) = form.value.as_deref().and_then(parse_non_negative_f64) {
        v
    } else if let Some(d) = form
        .delta
        .as_deref()
        .and_then(mc_core::numeros::parse_finite_f64)
    {
        (cur_val + d).max(0.0)
    } else {
        cur_val + 1.0
    };

    let _ = state.db.with_conn(|c| {
        c.execute(
            "UPDATE media_items SET progress_current = ?1, status = CASE WHEN status = 'pendiente' THEN 'en_progreso' ELSE status END, updated_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
            rusqlite::params![next_val, id, user.id],
        )?;
        Ok(())
    });

    let updated = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten()
        .unwrap_or(curr);
    let mut resp = state.render(
        "partials/item_progress_control.html",
        json!({ "item": updated }),
    );
    if let Ok(hv) =
        axum::http::HeaderValue::from_str(&hx_toast_header("Progreso actualizado", "ok", None))
    {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

pub async fn episodio_toggle(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, ep_id)): Path<(i64, i64)>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let ep_opt = state
        .db
        .with_conn(|c| {
            let eps = list_episodes(c, id)?;
            Ok(eps.into_iter().find(|e| e.id == ep_id))
        })
        .ok()
        .flatten();
    let Some(ep) = ep_opt else {
        return (StatusCode::NOT_FOUND, "Episodio no encontrado").into_response();
    };
    let new_watched = !ep.watched;
    let _ = state
        .db
        .with_conn(|c| toggle_episode_watched(c, user.id, ep_id, new_watched));
    let mut ep_updated = ep;
    ep_updated.watched = new_watched;

    let item = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten();
    let msg = if new_watched {
        format!(
            "T{}E{} visto",
            ep_updated.season_number, ep_updated.episode_number
        )
    } else {
        format!(
            "T{}E{} sin ver",
            ep_updated.season_number, ep_updated.episode_number
        )
    };
    let mut resp = state.render(
        "partials/episode_row.html",
        json!({
            "ep": ep_updated,
            "item": item,
            "user": user,
        }),
    );
    if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header(&msg, "ok", None)) {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

fn recalc_item_status_from_episodes(
    c: &rusqlite::Connection,
    user_id: i64,
    item_id: i64,
    include_specials: bool,
) -> mc_core::Result<()> {
    let stats = compute_episode_stats(c, item_id, include_specials)?;
    if stats.total <= 0 {
        return Ok(());
    }
    let airing_status: Option<String> = c
        .query_row(
            "SELECT airing_status FROM media_items WHERE id = ?1 AND usuario_id = ?2",
            rusqlite::params![item_id, user_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let ended = matches!(
        airing_status.as_deref(),
        Some("ended") | Some("completed") | Some("cancelled") | Some("finished")
    );
    let new_status = if stats.watched == 0 {
        "pendiente"
    } else if stats.watched >= stats.total {
        if ended {
            "completado"
        } else {
            "al_dia"
        }
    } else if stats.aired > 0 && stats.aired_watched >= stats.aired {
        "al_dia"
    } else {
        "en_progreso"
    };
    let today = Utc::now().format("%Y-%m-%d").to_string();
    c.execute(
        "UPDATE media_items SET
            status = ?1,
            started_at = CASE WHEN ?2 > 0 THEN COALESCE(started_at, ?3) ELSE started_at END,
            completed_at = CASE WHEN ?1 = 'completado' THEN COALESCE(completed_at, ?3) ELSE completed_at END,
            updated_at = datetime('now')
         WHERE id = ?4 AND usuario_id = ?5",
        rusqlite::params![new_status, stats.watched, today, item_id, user_id],
    )?;
    Ok(())
}

#[derive(Deserialize)]
pub struct EpisodioNotaForm {
    pub rating: Option<String>,
    pub notes: Option<String>,
}

pub async fn episodio_nota(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, ep_id)): Path<(i64, i64)>,
    Form(form): Form<EpisodioNotaForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Some(item) = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };
    let rating_100 = form
        .rating
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_non_negative_f64)
        .map(|v| v.round().clamp(0.0, 100.0) as i64);
    let notes = form.notes.unwrap_or_default().trim().to_string();

    let updated_ep = state
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE episodes SET rating_100 = ?1, notes = ?2
                 WHERE id = ?3 AND item_id = ?4
                   AND EXISTS (SELECT 1 FROM media_items WHERE id = ?4 AND usuario_id = ?5)",
                rusqlite::params![rating_100, notes, ep_id, id, user.id],
            )?;
            let eps = list_episodes(c, id)?;
            Ok(eps.into_iter().find(|e| e.id == ep_id))
        })
        .ok()
        .flatten();
    let Some(ep) = updated_ep else {
        return (StatusCode::NOT_FOUND, "Episodio no encontrado").into_response();
    };

    let mut resp = state.render(
        "partials/episode_row.html",
        json!({
            "ep": ep,
            "item": item,
            "user": user,
        }),
    );
    if let Ok(hv) =
        axum::http::HeaderValue::from_str(&hx_toast_header("Nota de episodio guardada", "ok", None))
    {
        resp.headers_mut().insert("HX-Trigger", hv);
    }
    resp
}

pub async fn marcar_hasta(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, ep_id)): Path<(i64, i64)>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        let Some(item) = get_item_by_id(c, user.id, id)? else {
            return Ok(());
        };
        let eps = list_episodes(c, id)?;
        let Some(target) = eps.iter().find(|e| e.id == ep_id) else {
            return Ok(());
        };
        let (ts, te) = (target.season_number, target.episode_number);
        let today = Utc::now().format("%Y-%m-%d").to_string();
        c.execute(
            "UPDATE episodes SET watched = 1, watched_at = COALESCE(watched_at, ?1)
             WHERE item_id = ?2 AND (season_number < ?3 OR (season_number = ?3 AND episode_number <= ?4))",
            rusqlite::params![today, id, ts, te],
        )?;
        recalc_item_status_from_episodes(c, user.id, id, item.include_specials)?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn temporada_marcar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, sn)): Path<(i64, i64)>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        let Some(item) = get_item_by_id(c, user.id, id)? else {
            return Ok(());
        };
        let prev_ids: Vec<i64> = {
            let mut stmt = c.prepare(
                "SELECT id FROM episodes WHERE item_id = ?1 AND season_number = ?2 AND watched = 0",
            )?;
            let rows = stmt.query_map(rusqlite::params![id, sn], |r| r.get(0))?;
            rows.filter_map(|x| x.ok()).collect()
        };
        let today = Utc::now().format("%Y-%m-%d").to_string();
        c.execute(
            "UPDATE episodes SET watched = 1, watched_at = COALESCE(watched_at, ?1)
             WHERE item_id = ?2 AND season_number = ?3",
            rusqlite::params![today, id, sn],
        )?;
        recalc_item_status_from_episodes(c, user.id, id, item.include_specials)?;
        if !prev_ids.is_empty() {
            let _ = push_undo_action(
                c,
                user.id,
                "temporada",
                &format!("Marcar temporada {sn}"),
                &json!({ "item_id": id, "episode_ids": prev_ids }),
            );
        }
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct SeasonNotaForm {
    pub rating: Option<String>,
    pub review: Option<String>,
}

pub async fn temporada_nota(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, sn)): Path<(i64, i64)>,
    Form(form): Form<SeasonNotaForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let rating_100 = form
        .rating
        .as_deref()
        .and_then(parse_non_negative_f64)
        .and_then(|v| rating_to_100(v, user.escala_nota.as_str()));
    let _ = state.db.with_conn(|c| {
        upsert_season_meta(
            c,
            id,
            sn,
            rating_100,
            form.review.as_deref().unwrap_or(""),
            None,
            None,
        )
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn toggle_especiales(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        c.execute(
            "UPDATE media_items SET include_specials = CASE WHEN include_specials = 1 THEN 0 ELSE 1 END WHERE id = ?1 AND usuario_id = ?2",
            rusqlite::params![id, user.id],
        )?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct EditItemForm {
    pub title: String,
    pub original_title: Option<String>,
    pub media_type: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    pub creator: Option<String>,
    pub overview: Option<String>,
    pub notes: Option<String>,
    pub review: Option<String>,
    pub has_spoilers: Option<String>,
    pub generos: Option<String>,
    pub tags: Option<String>,
    pub saga: Option<String>,
    pub saga_order: Option<String>,
    pub plataforma: Option<String>,
    pub storefront: Option<String>,
    pub book_format: Option<String>,
    pub audiobook_minutes: Option<String>,
    pub page_count: Option<String>,
    pub runtime_minutes: Option<String>,
    pub volumes_current: Option<String>,
    pub volumes_total: Option<String>,
    pub playtime_hours: Option<String>,
    pub hltb_main: Option<String>,
    pub hltb_extra: Option<String>,
    pub hltb_100: Option<String>,
    pub exe_process_name: Option<String>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub pace: Option<String>,
    pub moods: Option<String>,
    pub cover_url: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub release_date: Option<String>,
}

pub async fn editar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<EditItemForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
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

    let rating_100 = form
        .rating
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(parse_non_negative_f64)
        .and_then(|v| rating_to_100(v, user.escala_nota.as_str()));
    let rating_10 = rating_100.map(|r| (r as f64 / 10.0).round() as i64);
    let mt = form
        .media_type
        .as_deref()
        .and_then(|s| MediaType::from_str(s).ok());
    let st = form
        .status
        .as_deref()
        .and_then(|s| MediaStatus::from_str(s).ok());
    let pr = form
        .priority
        .as_deref()
        .and_then(|s| Priority::from_str(s).ok());
    let bf = form
        .book_format
        .as_deref()
        .and_then(|s| BookFormat::from_str(s).ok())
        .map(|b| b.as_str().to_string());
    let spoilers = matches!(
        form.has_spoilers.as_deref(),
        Some("1") | Some("on") | Some("true")
    );

    let _ = state.db.with_conn(|c| {
        c.execute(
            r#"UPDATE media_items SET
                title = ?1,
                original_title = ?2,
                media_type = COALESCE(?3, media_type),
                status = COALESCE(?4, status),
                priority = COALESCE(?5, priority),
                rating_100 = ?6,
                rating = ?7,
                year = ?8,
                creator = ?9,
                overview = ?10,
                notes = ?11,
                review = ?12,
                has_spoilers = ?13,
                saga = ?14,
                saga_order = ?15,
                plataforma = ?16,
                storefront = ?17,
                book_format = ?18,
                audiobook_minutes = ?19,
                page_count = ?20,
                runtime_minutes = ?21,
                volumes_current = ?22,
                volumes_total = ?23,
                playtime_hours = ?24,
                hltb_main = ?25,
                hltb_extra = ?26,
                hltb_100 = ?27,
                exe_process_name = ?28,
                isbn = ?29,
                publisher = ?30,
                pace = ?31,
                moods = ?32,
                cover_url = COALESCE(NULLIF(?33, ''), cover_url),
                started_at = ?34,
                completed_at = ?35,
                release_date = ?36,
                title_locked = 1,
                updated_at = datetime('now')
             WHERE id = ?37 AND usuario_id = ?38"#,
            rusqlite::params![
                form.title.trim(),
                opt(&form.original_title),
                mt.map(|t| t.as_str().to_string()),
                st.map(|s| s.as_str().to_string()),
                pr.map(|p| p.as_str().to_string()),
                rating_100,
                rating_10,
                form.year.as_deref().and_then(parse_positive_i64),
                opt(&form.creator),
                form.overview.unwrap_or_default(),
                form.notes.unwrap_or_default(),
                form.review.unwrap_or_default(),
                if spoilers { 1 } else { 0 },
                opt(&form.saga),
                form.saga_order.as_deref().and_then(parse_positive_i64),
                opt(&form.plataforma),
                opt(&form.storefront),
                bf,
                form.audiobook_minutes
                    .as_deref()
                    .and_then(parse_positive_i64),
                form.page_count.as_deref().and_then(parse_positive_i64),
                form.runtime_minutes.as_deref().and_then(parse_positive_i64),
                form.volumes_current.as_deref().and_then(parse_positive_i64),
                form.volumes_total.as_deref().and_then(parse_positive_i64),
                form.playtime_hours
                    .as_deref()
                    .and_then(parse_non_negative_f64),
                form.hltb_main.as_deref().and_then(parse_non_negative_f64),
                form.hltb_extra.as_deref().and_then(parse_non_negative_f64),
                form.hltb_100.as_deref().and_then(parse_non_negative_f64),
                opt(&form.exe_process_name),
                opt(&form.isbn),
                opt(&form.publisher),
                opt(&form.pace),
                opt(&form.moods),
                form.cover_url.unwrap_or_default().trim().to_string(),
                opt(&form.started_at),
                opt(&form.completed_at),
                opt(&form.release_date),
                id,
                user.id,
            ],
        )?;
        set_item_generos(c, id, &split(&form.generos))?;
        set_item_tags(c, id, &split(&form.tags))?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn eliminar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    headers: axum::http::HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let undo_id = state
        .db
        .with_conn(|c| {
            let Some(item) = get_item_by_id(c, user.id, id)? else {
                return Ok(None);
            };
            let ext_ids = get_external_ids(c, id)?;
            let consumos = list_consumos(c, id)?;
            let quotes = list_book_quotes(c, id)?;
            let eps = list_episodes(c, id)?;
            let eps_snap: Vec<serde_json::Value> = eps
                .into_iter()
                .take(300)
                .map(|e| {
                    json!({
                        "season_number": e.season_number,
                        "episode_number": e.episode_number,
                        "name": e.name,
                        "overview": e.overview,
                        "air_date": e.air_date,
                        "runtime_minutes": e.runtime_minutes,
                        "watched": e.watched,
                        "watched_at": e.watched_at,
                        "rating_100": e.rating_100,
                        "notes": e.notes,
                        "audio_url": e.audio_url,
                    })
                })
                .collect();
            let snapshot = json!({
                "item": item,
                "external_ids": ext_ids,
                "consumos": consumos,
                "quotes": quotes,
                "episodes": eps_snap,
            });
            let aid = push_undo_action(
                c,
                user.id,
                "eliminar_item",
                &format!("Eliminar «{}»", item.title),
                &snapshot,
            )?;
            delete_item(c, user.id, id)?;
            Ok(Some((aid, item.title)))
        })
        .ok()
        .flatten();

    let is_htmx = headers.get("hx-request").is_some();
    if is_htmx {
        if let Some((aid, title)) = undo_id {
            let undo_url = format!("/deshacer/{aid}");
            let mut resp = (StatusCode::OK, "Eliminado").into_response();
            if let Ok(hv) = axum::http::HeaderValue::from_str(&hx_toast_header(
                &format!("Eliminado «{title}»"),
                "info",
                Some(&undo_url),
            )) {
                resp.headers_mut().insert("HX-Trigger", hv);
            }
            if let Ok(loc) = axum::http::HeaderValue::from_str("/catalogo") {
                resp.headers_mut().insert("HX-Redirect", loc);
            }
            return resp;
        }
    }
    if let Some((aid, _)) = undo_id {
        Redirect::to(&format!("/catalogo?undo={aid}")).into_response()
    } else {
        Redirect::to("/catalogo").into_response()
    }
}

#[derive(Deserialize)]
pub struct ConsumoForm {
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub rating: Option<String>,
    pub format: Option<String>,
    pub review: Option<String>,
}

pub async fn add_consumo_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<ConsumoForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let rating_100 = form
        .rating
        .as_deref()
        .and_then(parse_non_negative_f64)
        .and_then(|v| rating_to_100(v, user.escala_nota.as_str()));
    let _ = state.db.with_conn(|c| {
        add_consumo(
            c,
            id,
            form.started_at.as_deref().filter(|s| !s.trim().is_empty()),
            form.completed_at
                .as_deref()
                .filter(|s| !s.trim().is_empty()),
            rating_100,
            form.review.as_deref().unwrap_or(""),
            form.format.as_deref().filter(|s| !s.trim().is_empty()),
        )
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn delete_consumo_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, cid)): Path<(i64, i64)>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        c.execute(
            "DELETE FROM consumos
             WHERE id = ?1 AND media_item_id = ?2
               AND EXISTS (SELECT 1 FROM media_items WHERE id = ?2 AND usuario_id = ?3)",
            rusqlite::params![cid, id, user.id],
        )?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct CitaForm {
    pub page: Option<String>,
    pub chapter: Option<String>,
    pub quote_text: String,
    pub note: Option<String>,
}

pub async fn add_cita_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<CitaForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if !form.quote_text.trim().is_empty() {
        let _ = state.db.with_conn(|c| {
            add_book_quote(
                c,
                id,
                form.page.as_deref().and_then(parse_positive_i64),
                form.chapter.as_deref().filter(|s| !s.trim().is_empty()),
                form.quote_text.trim(),
                form.note.as_deref().unwrap_or(""),
            )
        });
    }
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn delete_cita_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, qid)): Path<(i64, i64)>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        c.execute(
            "DELETE FROM book_quotes
             WHERE id = ?1 AND media_item_id = ?2
               AND EXISTS (SELECT 1 FROM media_items WHERE id = ?2 AND usuario_id = ?3)",
            rusqlite::params![qid, id, user.id],
        )?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct SesionForm {
    pub session_date: Option<String>,
    pub pages_read: Option<String>,
    pub minutes: Option<String>,
    pub note: Option<String>,
}

pub async fn add_sesion_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<SesionForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let date = form
        .session_date
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());
    let _ = state.db.with_conn(|c| {
        add_reading_session(
            c,
            id,
            &date,
            form.pages_read.as_deref().and_then(parse_positive_i64),
            form.minutes.as_deref().and_then(parse_positive_i64),
            form.note.as_deref().unwrap_or(""),
        )
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn upload_portada(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let data_dir = state.data_dir();
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("portada") || field.name() == Some("file") {
            if let Ok(bytes) = field.bytes().await {
                if let Ok(filename) = save_cover_bytes(&data_dir, &bytes) {
                    let _ = state.db.with_conn(|c| {
                        c.execute(
                            "UPDATE media_items SET cover_local = ?1, cover_checked_at = datetime('now'), updated_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
                            rusqlite::params![filename, id, user.id],
                        )?;
                        Ok(())
                    });
                }
            }
        }
    }
    Redirect::to(&format!("/item/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct RecomendarForm {
    pub to_usuario_id: i64,
    pub message: Option<String>,
}

pub async fn recomendar_casa(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<RecomendarForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    if let Ok(Some(it)) = state.db.with_conn(|c| get_item_by_id(c, user.id, id)) {
        let _ = state.db.with_conn(|c| {
            create_house_recommendation(
                c,
                user.id,
                form.to_usuario_id,
                Some(it.id),
                &it.title,
                it.media_type,
                form.message.as_deref().unwrap_or(""),
            )
        });
    }
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn portadas_alternativas(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let Some(item) = state
        .db
        .with_conn(|c| get_item_by_id(c, user.id, id))
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Obra no encontrada").into_response();
    };
    let ext_ids = state
        .db
        .with_conn(|c| get_external_ids(c, id))
        .unwrap_or_default();
    let cfg = state.settings_snapshot();
    let mut candidates: Vec<String> = Vec::new();
    let push_unique = |list: &mut Vec<String>, u: String| {
        if (u.starts_with("http://") || u.starts_with("https://")) && !list.contains(&u) {
            list.push(u);
        }
    };

    // 1. Si hay ID TMDB o se puede buscar en TMDB
    if !cfg.tmdb_api_key.is_empty()
        && matches!(
            item.media_type,
            MediaType::Pelicula | MediaType::Serie | MediaType::Anime
        )
    {
        if let Some(tid) = ext_ids
            .iter()
            .find(|e| e.source == "tmdb")
            .and_then(|e| e.external_id.parse::<i64>().ok())
        {
            if let Ok(posters) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::tmdb::fetch_posters(tid, item.media_type, &cfg.tmdb_api_key),
            )
            .await
            .unwrap_or(Ok(vec![]))
            {
                for p in posters.into_iter().take(6) {
                    push_unique(&mut candidates, p);
                }
            }
        }
    }

    // 2. Por tipo de medio
    match item.media_type {
        MediaType::Anime | MediaType::Manga => {
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::anilist::search(&item.title, item.media_type, 6),
            )
            .await
            {
                for r in res {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
        }
        MediaType::Videojuego => {
            if let Some(app_id) = ext_ids
                .iter()
                .find(|e| e.source == "steam")
                .map(|e| e.external_id.clone())
            {
                push_unique(
                    &mut candidates,
                    mc_core::providers::steam_store::vertical_cover_url(&app_id),
                );
            }
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::steam_store::search(&item.title),
            )
            .await
            {
                for r in res.into_iter().take(5) {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
        }
        MediaType::Libro => {
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::googlebooks::search(&item.title, &cfg.google_books_api_key, 4),
            )
            .await
            {
                for r in res {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::openlibrary::search(&item.title, 4),
            )
            .await
            {
                for r in res {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
        }
        MediaType::Serie => {
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::tvmaze::search(&item.title),
            )
            .await
            {
                for r in res.into_iter().take(4) {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
        }
        MediaType::Podcast => {
            if let Ok(Ok(res)) = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                mc_core::providers::itunes_rss::search_itunes(&item.title, 4),
            )
            .await
            {
                for r in res {
                    if let Some(c) = r.cover_url {
                        push_unique(&mut candidates, c);
                    }
                }
            }
        }
        _ => {}
    }

    // 3. Wikipedia fallback si hay pocos
    if candidates.len() < 3 {
        if let Ok(Ok(Some(url))) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            mc_core::providers::wikipedia::find_cover(&item.title),
        )
        .await
        {
            push_unique(&mut candidates, url);
        }
    }

    candidates.truncate(12);
    state.render(
        "partials/cover_alternatives.html",
        json!({
            "item_id": id,
            "candidates": candidates,
        }),
    )
}

#[derive(Deserialize)]
pub struct CoverUrlForm {
    pub cover_url: String,
}

pub async fn portada_url_post(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<CoverUrlForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let url = form.cover_url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return (StatusCode::BAD_REQUEST, "URL de portada inválida").into_response();
    }
    let data_dir = state.data_dir();
    let local_opt = mc_core::covers::download_and_cache_cover(&data_dir, url)
        .await
        .ok();
    let _ = state.db.with_conn(|c| {
        c.execute(
            "UPDATE media_items SET cover_url = ?1, cover_local = COALESCE(?2, cover_local), cover_checked_at = datetime('now'), updated_at = datetime('now') WHERE id = ?3 AND usuario_id = ?4",
            rusqlite::params![url, local_opt, id, user.id],
        )?;
        Ok(())
    });
    Redirect::to(&format!("/item/{id}")).into_response()
}

pub async fn deshacer(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(action_id): Path<i64>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let popped = state
        .db
        .with_conn(|c| pop_undo_action(c, user.id, Some(action_id)))
        .ok()
        .flatten();
    let Some(act) = popped else {
        return (StatusCode::NOT_FOUND, "Acción ya deshecha o inexistente").into_response();
    };
    let payload: serde_json::Value = serde_json::from_str(&act.payload_json).unwrap_or_default();

    let restored_item_id: Option<i64> = state
        .db
        .with_conn(|c| {
            let mut restored = None;
            match act.action_type.as_str() {
                "estado" => {
                    if let (Some(iid), Some(prev)) = (
                        payload.get("item_id").and_then(|v| v.as_i64()),
                        payload.get("prev_status").and_then(|v| v.as_str()),
                    ) {
                        if let Ok(st) = MediaStatus::from_str(prev) {
                            update_status_and_rating(c, user.id, iid, Some(st), None, None)?;
                        }
                    }
                }
                "temporada" => {
                    if let Some(arr) = payload.get("episode_ids").and_then(|v| v.as_array()) {
                        for eid in arr.iter().filter_map(|v| v.as_i64()) {
                            c.execute(
                                "UPDATE episodes SET watched = 0, watched_at = NULL WHERE id = ?1",
                                rusqlite::params![eid],
                            )?;
                        }
                    }
                }
                "eliminar_item" => {
                    if let Some(item_val) = payload.get("item") {
                        if let Ok(it) = serde_json::from_value::<mc_core::models::MediaItem>(item_val.clone()) {
                            let new_in = NewMediaItem {
                                media_type: Some(it.media_type),
                                title: it.title.clone(),
                                original_title: it.original_title.clone(),
                                external_source: it.external_source.clone(),
                                external_id: it.external_id.clone(),
                                cover_url: it.cover_url.clone(),
                                year: it.year,
                                creator: it.creator.clone(),
                                overview: it.overview.clone(),
                                status: Some(it.status),
                                priority: Some(it.priority),
                                rating_100: it.rating_100,
                                runtime_minutes: it.runtime_minutes,
                                page_count: it.page_count,
                                hltb_main: it.hltb_main,
                                hltb_extra: it.hltb_extra,
                                hltb_100: it.hltb_100,
                                playtime_hours: it.playtime_hours,
                                storefront: it.storefront.clone(),
                                book_format: it.book_format,
                                isbn: it.isbn.clone(),
                                volumes_total: it.volumes_total,
                                plataforma: it.plataforma.clone(),
                                saga: it.saga.clone(),
                                saga_order: it.saga_order,
                                release_date: it.release_date.clone(),
                                started_at: it.started_at.clone(),
                                completed_at: it.completed_at.clone(),
                                notes: it.notes.clone(),
                                review: it.review.clone(),
                                generos: it.generos.clone(),
                                tags: it.tags.clone(),
                                ..Default::default()
                            };
                            let created = create_item(c, user.id, &new_in)?;
                            if let Some(cl) = it.cover_local.as_deref() {
                                let _ = c.execute(
                                    "UPDATE media_items SET cover_local = ?1 WHERE id = ?2",
                                    rusqlite::params![cl, created.id],
                                );
                            }
                            if let Some(exts) = payload.get("external_ids").and_then(|v| v.as_array()) {
                                for e in exts {
                                    if let (Some(src), Some(eid)) = (
                                        e.get("source").and_then(|v| v.as_str()),
                                        e.get("external_id").and_then(|v| v.as_str()),
                                    ) {
                                        let eurl = e.get("external_url").and_then(|v| v.as_str());
                                        let _ = add_external_id(c, created.id, src, eid, eurl);
                                    }
                                }
                            }
                            if let Some(cons) = payload.get("consumos").and_then(|v| v.as_array()) {
                                for co in cons {
                                    let _ = add_consumo(
                                        c,
                                        created.id,
                                        co.get("started_at").and_then(|v| v.as_str()),
                                        co.get("completed_at").and_then(|v| v.as_str()),
                                        co.get("rating_100").and_then(|v| v.as_i64()),
                                        co.get("review").and_then(|v| v.as_str()).unwrap_or(""),
                                        co.get("format").and_then(|v| v.as_str()),
                                    );
                                }
                            }
                            if let Some(qs) = payload.get("quotes").and_then(|v| v.as_array()) {
                                for q in qs {
                                    if let Some(qt) = q.get("quote_text").and_then(|v| v.as_str()) {
                                        let _ = add_book_quote(
                                            c,
                                            created.id,
                                            q.get("page").and_then(|v| v.as_i64()),
                                            q.get("chapter").and_then(|v| v.as_str()),
                                            qt,
                                            q.get("note").and_then(|v| v.as_str()).unwrap_or(""),
                                        );
                                    }
                                }
                            }
                            if let Some(eps) = payload.get("episodes").and_then(|v| v.as_array()) {
                                for e in eps {
                                    let sn = e.get("season_number").and_then(|v| v.as_i64()).unwrap_or(1);
                                    let en = e.get("episode_number").and_then(|v| v.as_i64()).unwrap_or(1);
                                    let _ = c.execute(
                                        "INSERT OR IGNORE INTO episodes (item_id, season_number, episode_number, name, overview, air_date, runtime_minutes, watched, watched_at, rating_100, notes, audio_url)
                                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                                        rusqlite::params![
                                            created.id,
                                            sn,
                                            en,
                                            e.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                                            e.get("overview").and_then(|v| v.as_str()).unwrap_or(""),
                                            e.get("air_date").and_then(|v| v.as_str()),
                                            e.get("runtime_minutes").and_then(|v| v.as_i64()),
                                            if e.get("watched").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 },
                                            e.get("watched_at").and_then(|v| v.as_str()),
                                            e.get("rating_100").and_then(|v| v.as_i64()),
                                            e.get("notes").and_then(|v| v.as_str()).unwrap_or(""),
                                            e.get("audio_url").and_then(|v| v.as_str()),
                                        ],
                                    );
                                }
                            }
                            restored = Some(created.id);
                        }
                    }
                }
                _ => {}
            }
            Ok(restored)
        })
        .ok()
        .flatten();

    let mut resp = (
        StatusCode::OK,
        [(
            "HX-Trigger",
            hx_toast_header(&format!("Deshecho: {}", act.label), "info", None),
        )],
        "Deshecho",
    )
        .into_response();
    if let Some(rid) = restored_item_id {
        if let Ok(hv) = axum::http::HeaderValue::from_str(&format!("/item/{rid}")) {
            resp.headers_mut().insert("HX-Redirect", hv);
        }
    }
    resp
}
