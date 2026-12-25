use axum::{
    extract::{Extension, Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use mc_core::domain::generate_ical;
use mc_core::models::{MediaStatus, SyncPayload};
use mc_core::repo::{
    get_usuario_by_webhook_token, list_episodes, toggle_episode_watched, update_status_and_rating,
};
use mc_core::sync::{apply_sync_delta, export_sync_delta};
use mc_core::webhooks::{parse_jellyfin_webhook, parse_plex_webhook, ScrobbleEvent};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::middleware::CurrentUser;
use crate::AppState;

fn apply_scrobble(state: &AppState, user_id: i64, ev: &ScrobbleEvent) -> bool {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    state
        .db
        .with_conn(|c| {
            let item_id: Option<i64> = c
                .query_row(
                    "SELECT id FROM media_items WHERE usuario_id = ?1 AND media_type = ?2 AND LOWER(title) = LOWER(?3) LIMIT 1",
                    rusqlite::params![user_id, ev.media_type.as_str(), ev.title.trim()],
                    |r| r.get(0),
                )
                .ok();
            let Some(iid) = item_id else {
                return Ok(false);
            };
            if let (Some(sn), Some(en)) = (ev.season_number, ev.episode_number) {
                let eps = list_episodes(c, iid)?;
                if let Some(ep) = eps
                    .iter()
                    .find(|e| e.season_number == sn && e.episode_number == en)
                {
                    let _ = toggle_episode_watched(c, user_id, ep.id, true)?;
                    return Ok(true);
                }
            }
            let _ = update_status_and_rating(c, user_id, iid, Some(MediaStatus::Completado), None, None)?;
            c.execute(
                "UPDATE media_items SET completed_at = COALESCE(completed_at, ?1) WHERE id = ?2",
                rusqlite::params![today, iid],
            )?;
            Ok(true)
        })
        .unwrap_or(false)
}

pub async fn webhook_plex(
    State(state): State<AppState>,
    Path(token): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let Some(user) = state
        .db
        .with_conn(|c| get_usuario_by_webhook_token(c, &token))
        .ok()
        .flatten()
    else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "Token inválido" })),
        )
            .into_response();
    };
    let mut payload_val: Option<Value> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("payload") {
            if let Ok(txt) = field.text().await {
                payload_val = serde_json::from_str(&txt).ok();
                break;
            }
        }
    }
    let Some(val) = payload_val else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "Falta campo payload" })),
        )
            .into_response();
    };
    match parse_plex_webhook(&val) {
        Some(ev) => {
            let applied = apply_scrobble(&state, user.id, &ev);
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "matched": applied, "event": ev })),
            )
                .into_response()
        }
        None => (StatusCode::OK, Json(json!({ "ok": true, "ignored": true }))).into_response(),
    }
}

pub async fn webhook_jellyfin(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(payload): Json<Value>,
) -> Response {
    let Some(user) = state
        .db
        .with_conn(|c| get_usuario_by_webhook_token(c, &token))
        .ok()
        .flatten()
    else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "Token inválido" })),
        )
            .into_response();
    };
    match parse_jellyfin_webhook(&payload) {
        Some(ev) => {
            let applied = apply_scrobble(&state, user.id, &ev);
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "matched": applied, "event": ev })),
            )
                .into_response()
        }
        None => (StatusCode::OK, Json(json!({ "ok": true, "ignored": true }))).into_response(),
    }
}

pub async fn ical_feed(State(state): State<AppState>, Path(raw_token): Path<String>) -> Response {
    let token = raw_token
        .strip_suffix(".ics")
        .unwrap_or(&raw_token)
        .to_string();
    let Some(user) = state
        .db
        .with_conn(|c| get_usuario_by_webhook_token(c, &token))
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Calendario no encontrado").into_response();
    };
    match state
        .db
        .with_conn(|c| generate_ical(c, user.id, &format!("Media Catalog — {}", user.nombre)))
    {
        Ok(ics) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/calendar; charset=utf-8")],
            ics,
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error iCal: {e}"),
        )
            .into_response(),
    }
}

fn auth_sync_user(
    state: &AppState,
    headers: &HeaderMap,
    session_user: Option<&mc_core::models::Usuario>,
) -> Option<mc_core::models::Usuario> {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(tok) = auth.strip_prefix("Bearer ").map(str::trim) {
            if let Ok(Some(u)) = state.db.with_conn(|c| get_usuario_by_webhook_token(c, tok)) {
                return Some(u);
            }
        }
    }
    session_user.cloned()
}

#[derive(Deserialize)]
pub struct SyncQuery {
    pub since: Option<String>,
}

pub async fn sync_delta_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(q): Query<SyncQuery>,
) -> Response {
    let Some(user) = auth_sync_user(&state, &headers, user_opt.as_ref()) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "No autorizado" })),
        )
            .into_response();
    };
    match state
        .db
        .with_conn(|c| export_sync_delta(c, user.id, q.since.as_deref(), "mc-server"))
    {
        Ok(payload) => (StatusCode::OK, Json(payload)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn sync_delta_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Json(payload): Json<SyncPayload>,
) -> Response {
    let Some(user) = auth_sync_user(&state, &headers, user_opt.as_ref()) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "No autorizado" })),
        )
            .into_response();
    };
    match state
        .db
        .with_conn(|c| apply_sync_delta(c, user.id, &payload))
    {
        Ok((created, updated)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "created": created, "updated": updated })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn sync_pull(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Query(q): Query<SyncQuery>,
) -> Response {
    sync_delta_get(
        State(state),
        headers,
        Extension(CurrentUser(user_opt)),
        Query(q),
    )
    .await
}

pub async fn sync_push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Json(payload): Json<SyncPayload>,
) -> Response {
    sync_delta_post(
        State(state),
        headers,
        Extension(CurrentUser(user_opt)),
        Json(payload),
    )
    .await
}
