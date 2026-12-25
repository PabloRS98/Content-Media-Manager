use axum::{
    extract::{Extension, Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use mc_core::models::{MediaStatus, MediaType};
use mc_core::repo::{
    add_item_to_lista, create_lista, list_listas, list_usuarios, mark_watched_together,
    query_catalog, row_to_item, CatalogQuery, ITEM_SELECT_COLS,
};
use serde::Deserialize;
use serde_json::json;
use std::str::FromStr;

use crate::middleware::{require_user_or_redirect, CurrentUser};
use crate::templates::base_context;
use crate::AppState;

pub async fn index(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let listas = state
        .db
        .with_conn(|c| list_listas(c, user.id))
        .unwrap_or_default();

    let mut ctx = base_context(Some(user), &all_users, "listas", "Listas");
    ctx.insert("listas".into(), json!(listas));
    state.render("listas.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct CreateListaForm {
    pub name: String,
    pub description: Option<String>,
    pub is_ranked: Option<String>,
    pub is_shared_house: Option<String>,
    pub smart_filter_json: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<CreateListaForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let is_ranked = matches!(
        form.is_ranked.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let is_shared = matches!(
        form.is_shared_house.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let smart = form
        .smart_filter_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match state.db.with_conn(|c| {
        create_lista(
            c,
            user.id,
            &form.name,
            form.description.as_deref().unwrap_or(""),
            is_ranked,
            is_shared,
            smart,
        )
    }) {
        Ok(l) => Redirect::to(&format!("/listas/{}", l.id)).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, format!("Error creando lista: {e}")).into_response(),
    }
}

#[derive(Deserialize)]
pub struct ListDetailParams {
    pub q: Option<String>,
    pub page: Option<usize>,
}

pub async fn detail(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Query(p): Query<ListDetailParams>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let listas = state
        .db
        .with_conn(|c| list_listas(c, user.id))
        .unwrap_or_default();
    let Some(lista) = listas.into_iter().find(|l| l.id == id) else {
        return (StatusCode::NOT_FOUND, "Lista no encontrada").into_response();
    };

    let page = p.page.unwrap_or(1).max(1);
    let per_page = 36usize;
    let q_filter = p.q.clone().unwrap_or_default().trim().to_lowercase();

    let entries: Vec<serde_json::Value> = if let Some(ref smart_json) = lista.smart_filter_json {
        if !smart_json.trim().is_empty() {
            let parsed: serde_json::Value =
                serde_json::from_str(smart_json).unwrap_or_else(|_| json!({}));
            let cq = CatalogQuery {
                q: parsed
                    .get("q")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .or_else(|| {
                        if q_filter.is_empty() {
                            None
                        } else {
                            Some(q_filter.clone())
                        }
                    }),
                media_types: parsed
                    .get("tipo")
                    .and_then(|v| v.as_str())
                    .and_then(|s| MediaType::from_str(s).ok())
                    .into_iter()
                    .collect(),
                include_statuses: parsed
                    .get("estado")
                    .and_then(|v| v.as_str())
                    .and_then(|s| MediaStatus::from_str(s).ok())
                    .into_iter()
                    .collect(),
                favorites_only: parsed.get("fav").and_then(|v| v.as_bool()).unwrap_or(false),
                page,
                per_page,
                ..Default::default()
            };
            state
                .db
                .with_conn(|c| query_catalog(c, user.id, &cq))
                .map(|cp| {
                    cp.items
                        .into_iter()
                        .enumerate()
                        .map(|(i, item)| {
                            json!({
                                "position": (page - 1) * per_page + i + 1,
                                "entry_note": "",
                                "item": item,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            vec![]
        }
    } else {
        let offset = (page - 1) * per_page;
        state
            .db
            .with_conn(|c| {
                let mut stmt = c.prepare(&format!(
                    "SELECT {ITEM_SELECT_COLS}, li.position, COALESCE(li.entry_note, '')
                     FROM list_items li
                     JOIN media_items m ON m.id = li.media_item_id
                     WHERE li.list_id = ?1
                     ORDER BY li.position ASC, m.title ASC
                     LIMIT ?2 OFFSET ?3"
                ))?;
                let rows =
                    stmt.query_map(rusqlite::params![id, per_page as i64, offset as i64], |r| {
                        let item = row_to_item(r)?;
                        let pos: i64 = r.get(61)?;
                        let note: String = r.get(62)?;
                        Ok((item, pos, note))
                    })?;
                let mut out = Vec::new();
                for r in rows.flatten() {
                    if !q_filter.is_empty() && !r.0.title.to_lowercase().contains(&q_filter) {
                        continue;
                    }
                    out.push(json!({
                        "position": r.1,
                        "entry_note": r.2,
                        "item": r.0,
                    }));
                }
                Ok(out)
            })
            .unwrap_or_default()
    };

    let total_pages = ((lista.item_count.max(1) as f64) / (per_page as f64)).ceil() as usize;
    let mut ctx = base_context(Some(user), &all_users, "listas", &lista.name);
    ctx.insert("lista".into(), json!(lista));
    ctx.insert("entries".into(), json!(entries));
    ctx.insert("page".into(), json!(page));
    ctx.insert("total_pages".into(), json!(total_pages.max(1)));
    ctx.insert("q".into(), json!(p.q.unwrap_or_default()));
    state.render("lista_detail.html", serde_json::Value::Object(ctx))
}

pub async fn delete(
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
            "DELETE FROM listas WHERE id = ?1 AND usuario_id = ?2",
            rusqlite::params![id, user.id],
        )?;
        Ok(())
    });
    Redirect::to("/listas").into_response()
}

#[derive(Deserialize)]
pub struct AddToListaForm {
    pub media_item_id: i64,
    pub entry_note: Option<String>,
}

pub async fn add_item(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<AddToListaForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        add_item_to_lista(
            c,
            id,
            form.media_item_id,
            form.entry_note.as_deref().unwrap_or(""),
        )
    });
    Redirect::to(&format!("/listas/{id}")).into_response()
}

pub async fn remove_item(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, item_id)): Path<(i64, i64)>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        c.execute(
            "DELETE FROM list_items WHERE list_id = ?1 AND media_item_id = ?2",
            rusqlite::params![id, item_id],
        )?;
        Ok(())
    });
    Redirect::to(&format!("/listas/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct ReorderForm {
    pub item_id: i64,
    pub direction: String,
}

pub async fn reorder(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<ReorderForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT media_item_id FROM list_items WHERE list_id = ?1 ORDER BY position ASC, media_item_id ASC",
        )?;
        let mut order: Vec<i64> = stmt
            .query_map(rusqlite::params![id], |r| r.get(0))?
            .filter_map(|x| x.ok())
            .collect();
        if let Some(idx) = order.iter().position(|x| *x == form.item_id) {
            if form.direction == "up" && idx > 0 {
                order.swap(idx, idx - 1);
            } else if form.direction == "down" && idx + 1 < order.len() {
                order.swap(idx, idx + 1);
            }
            for (pos, mid) in order.iter().enumerate() {
                c.execute(
                    "UPDATE list_items SET position = ?1 WHERE list_id = ?2 AND media_item_id = ?3",
                    rusqlite::params![(pos + 1) as i64, id, mid],
                )?;
            }
        }
        Ok(())
    });
    Redirect::to(&format!("/listas/{id}")).into_response()
}

#[derive(Deserialize)]
pub struct WatchedTogetherForm {
    pub title: String,
    pub media_type: String,
}

pub async fn watched_together(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path(id): Path<i64>,
    Form(form): Form<WatchedTogetherForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let uids: Vec<i64> = all_users.iter().map(|u| u.id).collect();
    if let Ok(mt) = MediaType::from_str(&form.media_type) {
        let _ = state
            .db
            .with_conn(|c| mark_watched_together(c, &uids, &form.title, mt));
    }
    Redirect::to(&format!("/listas/{id}")).into_response()
}

pub async fn export(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Path((id, raw_export)): Path<(i64, String)>,
) -> Response {
    let Some(fmt) = raw_export.strip_prefix("exportar.").map(String::from) else {
        return (StatusCode::NOT_FOUND, "Ruta no encontrada").into_response();
    };
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let listas = state
        .db
        .with_conn(|c| list_listas(c, user.id))
        .unwrap_or_default();
    let Some(lista) = listas.into_iter().find(|l| l.id == id) else {
        return (StatusCode::NOT_FOUND, "Lista no encontrada").into_response();
    };
    type ExportRow = (i64, String, String, Option<i64>, Option<i64>, String);
    let items: Vec<ExportRow> = state
        .db
        .with_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT li.position, m.title, m.media_type, m.year, m.rating_100, COALESCE(li.entry_note,'')
                 FROM list_items li JOIN media_items m ON m.id = li.media_item_id
                 WHERE li.list_id = ?1 ORDER BY li.position ASC",
            )?;
            let rows = stmt.query_map(rusqlite::params![id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?;
            Ok(rows.filter_map(|x| x.ok()).collect())
        })
        .unwrap_or_default();

    match fmt.as_str() {
        "md" => {
            let mut out = format!("# {}\n\n{}\n\n", lista.name, lista.description);
            for (pos, title, mt, year, r100, note) in items {
                let y = year.map(|y| format!(" ({y})")).unwrap_or_default();
                let r = r100.map(|r| format!(" — {r}/100")).unwrap_or_default();
                out.push_str(&format!("{pos}. **{title}**{y} [{mt}]{r}\n"));
                if !note.is_empty() {
                    out.push_str(&format!("   - {note}\n"));
                }
            }
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
                out,
            )
                .into_response()
        }
        "csv" => {
            let mut wtr = csv::Writer::from_writer(Vec::new());
            let _ = wtr.write_record([
                "posicion",
                "titulo",
                "tipo",
                "anio",
                "nota_100",
                "nota_entrada",
            ]);
            for (pos, title, mt, year, r100, note) in items {
                let _ = wtr.write_record([
                    pos.to_string(),
                    title,
                    mt,
                    year.map(|y| y.to_string()).unwrap_or_default(),
                    r100.map(|r| r.to_string()).unwrap_or_default(),
                    note,
                ]);
            }
            let raw = wtr.into_inner().unwrap_or_default();
            let mut out = String::from("\u{FEFF}");
            out.push_str(&String::from_utf8_lossy(&raw));
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
                out,
            )
                .into_response()
        }
        _ => (
            StatusCode::BAD_REQUEST,
            "Formato no soportado (usa md o csv)",
        )
            .into_response(),
    }
}
