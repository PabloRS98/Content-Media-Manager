use axum::{
    extract::{Extension, Query, State},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use chrono::{Datelike, Utc};
use mc_core::domain::compute_activity_stats;
use mc_core::models::MediaType;
use mc_core::repo::{list_annual_goals, list_usuarios, upsert_annual_goal};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::str::FromStr;

use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::base_context;
use crate::AppState;

pub async fn actividad(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let year = Utc::now().year() as i64;
    let stats = state
        .db
        .with_conn(|c| compute_activity_stats(c, user.id, year, None))
        .ok();
    let goals = state
        .db
        .with_conn(|c| list_annual_goals(c, user.id, year))
        .unwrap_or_default();

    let entries: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, media_type, completed_at, rating_100, cover_local, cover_url, review
                 FROM media_items
                 WHERE usuario_id = ?1 AND completed_at IS NOT NULL AND completed_at != ''
                 ORDER BY completed_at DESC, id DESC LIMIT 80",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "completed_at": r.get::<_, String>(3)?,
                    "rating_100": r.get::<_, Option<i64>>(4)?,
                    "cover_local": r.get::<_, Option<String>>(5)?,
                    "cover_url": r.get::<_, Option<String>>(6)?,
                    "review": r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                }))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let mut ctx = base_context(Some(user), &all_users, "actividad", "Diario");
    ctx.insert("stats".into(), json!(stats));
    ctx.insert("goals".into(), json!(goals));
    ctx.insert("entries".into(), json!(entries));
    ctx.insert("current_year".into(), json!(year));
    state.render("actividad.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct RetoForm {
    pub year: i64,
    pub media_type: String,
    pub target_count: i64,
}

pub async fn update_reto(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<RetoForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        upsert_annual_goal(c, user.id, form.year, &form.media_type, form.target_count)
    });
    Redirect::to("/actividad").into_response()
}

#[derive(Deserialize)]
pub struct CalParams {
    pub vista: Option<String>,
}

pub async fn calendario(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<CalParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let today_s = Utc::now().format("%Y-%m-%d").to_string();
    let vista = if p.vista.as_deref() == Some("mes") {
        "mes"
    } else {
        "agenda"
    };

    let upcoming_events: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut events = Vec::new();
            let mut stmt = c.prepare(
                "SELECT m.id, m.title, m.media_type, e.season_number, e.episode_number, COALESCE(e.name,''), e.air_date
                 FROM episodes e JOIN media_items m ON m.id = e.item_id
                 WHERE m.usuario_id = ?1 AND e.air_date >= ?2
                 ORDER BY e.air_date ASC LIMIT 60",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id, today_s], |r| {
                Ok(json!({
                    "item_id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "label": format!("T{}E{} {}", r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?),
                    "date": r.get::<_, String>(6)?,
                    "kind": "episodio",
                }))
            })?;
            for r in rows.flatten() {
                events.push(r);
            }
            let mut stmt2 = c.prepare(
                "SELECT id, title, media_type, release_date
                 FROM media_items WHERE usuario_id = ?1 AND release_date >= ?2
                 ORDER BY release_date ASC LIMIT 40",
            )?;
            let rows2 = stmt2.query_map(rusqlite::params![user.id, today_s], |r| {
                Ok(json!({
                    "item_id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "label": "Estreno",
                    "date": r.get::<_, String>(3)?,
                    "kind": "estreno",
                }))
            })?;
            for r in rows2.flatten() {
                events.push(r);
            }
            Ok(events)
        })
        .unwrap_or_default();

    let recent_unwatched: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT m.id, m.title, m.media_type, e.season_number, e.episode_number, COALESCE(e.name,''), e.air_date
                 FROM episodes e JOIN media_items m ON m.id = e.item_id
                 WHERE m.usuario_id = ?1 AND e.watched = 0 AND e.air_date < ?2
                 ORDER BY e.air_date DESC LIMIT 20",
            )?;
            let rows = stmt.query_map(rusqlite::params![user.id, today_s], |r| {
                Ok(json!({
                    "item_id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "label": format!("T{}E{} {}", r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?),
                    "date": r.get::<_, String>(6)?,
                }))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let mut ctx = base_context(Some(user), &all_users, "calendario", "Calendario");
    ctx.insert("vista".into(), json!(vista));
    ctx.insert("events".into(), json!(upcoming_events));
    ctx.insert("recent_unwatched".into(), json!(recent_unwatched));
    ctx.insert("ical_token".into(), json!(user.webhook_token.clone().unwrap_or_default()));
    state.render("calendario.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct StatsParams {
    pub year: Option<String>,
    pub tipo: Option<String>,
}

pub async fn estadisticas(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<StatsParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let current_year = Utc::now().year() as i64;
    let year: i64 = p
        .year
        .as_deref()
        .and_then(|s| s.parse().ok())
        .unwrap_or(current_year);
    let mt_filter = p.tipo.as_deref().and_then(|s| MediaType::from_str(s).ok());

    let stats = state
        .db
        .with_conn(|c| compute_activity_stats(c, user.id, year, mt_filter))
        .ok();

    let (by_status, by_type_all, total_items, abandoned, total_hours) = state
        .db
        .with_conn(|c| {
            let mut st_map: BTreeMap<String, i64> = BTreeMap::new();
            let mut stmt = c.prepare(
                "SELECT status, COUNT(*) FROM media_items WHERE usuario_id = ?1 GROUP BY status",
            )?;
            for r in stmt.query_map(rusqlite::params![user.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?.flatten() {
                st_map.insert(r.0, r.1);
            }
            let mut ty_map: BTreeMap<String, i64> = BTreeMap::new();
            let mut stmt2 = c.prepare(
                "SELECT media_type, COUNT(*) FROM media_items WHERE usuario_id = ?1 GROUP BY media_type",
            )?;
            for r in stmt2.query_map(rusqlite::params![user.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?.flatten() {
                ty_map.insert(r.0, r.1);
            }
            let total: i64 = st_map.values().sum();
            let aband = st_map.get("abandonado").copied().unwrap_or(0);
            let mins_films: f64 = c
                .query_row(
                    "SELECT COALESCE(SUM(runtime_minutes), 0) FROM media_items WHERE usuario_id = ?1 AND media_type = 'pelicula' AND status = 'completado'",
                    rusqlite::params![user.id],
                    |r| r.get(0),
                )
                .unwrap_or(0.0);
            let mins_audio: f64 = c
                .query_row(
                    "SELECT COALESCE(SUM(audiobook_minutes), 0) FROM media_items WHERE usuario_id = ?1 AND book_format = 'audiolibro'",
                    rusqlite::params![user.id],
                    |r| r.get(0),
                )
                .unwrap_or(0.0);
            let game_hrs: f64 = c
                .query_row(
                    "SELECT COALESCE(SUM(COALESCE(playtime_hours, hltb_main, 0)), 0) FROM media_items WHERE usuario_id = ?1 AND media_type = 'videojuego' AND status IN ('completado', 'en_progreso')",
                    rusqlite::params![user.id],
                    |r| r.get(0),
                )
                .unwrap_or(0.0);
            let ep_mins: f64 = c
                .query_row(
                    "SELECT COALESCE(SUM(COALESCE(e.runtime_minutes, 40)), 0) FROM episodes e JOIN media_items m ON m.id = e.item_id WHERE m.usuario_id = ?1 AND e.watched = 1",
                    rusqlite::params![user.id],
                    |r| r.get(0),
                )
                .unwrap_or(0.0);
            Ok((st_map, ty_map, total, aband, (mins_films + mins_audio + ep_mins) / 60.0 + game_hrs))
        })
        .unwrap_or_default();

    let abandon_pct = if total_items > 0 {
        ((abandoned as f64 / total_items as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let chart_data = json!({
        "by_type": by_type_all,
        "by_status": by_status,
    });

    let years: Vec<i64> = (current_year - 4..=current_year).rev().collect();
    let mut ctx = base_context(Some(user), &all_users, "estadisticas", "Estadísticas");
    ctx.insert("stats".into(), json!(stats));
    ctx.insert("by_status".into(), json!(by_status));
    ctx.insert("by_type_all".into(), json!(by_type_all));
    ctx.insert("total_items".into(), json!(total_items));
    ctx.insert("total_hours".into(), json!(total_hours.round() as i64));
    ctx.insert("abandon_pct".into(), json!(abandon_pct));
    ctx.insert("chart_data_json".into(), json!(chart_data.to_string()));
    ctx.insert("selected_year".into(), json!(year));
    ctx.insert("selected_tipo".into(), json!(p.tipo.unwrap_or_default()));
    ctx.insert("years".into(), json!(years));

    state.render("estadisticas.html", serde_json::Value::Object(ctx))
}

pub async fn wrapped(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(p): Query<StatsParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let current_year = Utc::now().year() as i64;
    let year: i64 = p
        .year
        .as_deref()
        .and_then(|s| s.parse().ok())
        .unwrap_or(current_year);
    let stats = state
        .db
        .with_conn(|c| compute_activity_stats(c, user.id, year, None))
        .ok();
    let top_items: Vec<serde_json::Value> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, media_type, rating_100, cover_local, cover_url
                 FROM media_items
                 WHERE usuario_id = ?1 AND completed_at LIKE ?2 AND rating_100 IS NOT NULL
                 ORDER BY rating_100 DESC LIMIT 5",
            )?;
            let pref = format!("{year:04}-%");
            let rows = stmt.query_map(rusqlite::params![user.id, pref], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "media_type": r.get::<_, String>(2)?,
                    "rating_100": r.get::<_, Option<i64>>(3)?,
                    "cover_local": r.get::<_, Option<String>>(4)?,
                    "cover_url": r.get::<_, Option<String>>(5)?,
                }))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    let mut ctx = base_context(Some(user), &all_users, "estadisticas", &format!("Resumen {year}"));
    ctx.insert("year".into(), json!(year));
    ctx.insert("stats".into(), json!(stats));
    ctx.insert("top_items".into(), json!(top_items));
    state.render("wrapped.html", serde_json::Value::Object(ctx))
}
