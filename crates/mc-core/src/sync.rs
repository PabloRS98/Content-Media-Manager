use crate::error::Result;
use crate::models::SyncPayload;
use crate::repo::{hydrate_item, row_to_item, ITEM_SELECT_COLS};
use chrono::Utc;
use rusqlite::{params, Connection};

/// Exporta los cambios desde `since` (timestamp SQLite `YYYY-MM-DD HH:MM:SS` o ISO)
/// para sincronización diferencial Desktop ↔ Docker.
pub fn export_sync_delta(
    conn: &Connection,
    usuario_id: i64,
    since: Option<&str>,
    instance_id: &str,
) -> Result<SyncPayload> {
    let since_val = since.unwrap_or("1970-01-01 00:00:00");
    let mut stmt = conn.prepare(&format!(
        "SELECT {ITEM_SELECT_COLS} FROM media_items m
         WHERE m.usuario_id = ?1 AND m.updated_at >= ?2
         ORDER BY m.updated_at ASC"
    ))?;
    let rows = stmt.query_map(params![usuario_id, since_val], row_to_item)?;
    let mut items_vec = Vec::new();
    for r in rows {
        let mut it = r?;
        let _ = hydrate_item(conn, &mut it);
        items_vec.push(serde_json::to_value(it)?);
    }

    Ok(SyncPayload {
        generated_at: Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        source_instance: instance_id.to_string(),
        items: items_vec,
        ..Default::default()
    })
}

/// Aplica un delta de sincronización resolviendo conflictos por `updated_at` (last-write-wins).
pub fn apply_sync_delta(
    conn: &Connection,
    usuario_id: i64,
    payload: &SyncPayload,
) -> Result<(usize, usize)> {
    let mut created = 0usize;
    let mut updated = 0usize;

    for raw in &payload.items {
        let title = raw
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let mt_s = raw
            .get("media_type")
            .and_then(|v| v.as_str())
            .unwrap_or("pelicula");
        let incoming_ts = raw.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let existing: Option<(i64, String)> = conn
            .query_row(
                "SELECT id, updated_at FROM media_items
                 WHERE usuario_id = ?1 AND media_type = ?2 AND LOWER(title) = LOWER(?3) LIMIT 1",
                params![usuario_id, mt_s, title],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();

        match existing {
            Some((id, local_ts)) => {
                if incoming_ts > local_ts.as_str() {
                    let status = raw
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("pendiente");
                    let r100 = raw.get("rating_100").and_then(|v| v.as_i64());
                    let r10 = r100.map(|r| (r as f64 / 10.0).round() as i64);
                    let notes = raw.get("notes").and_then(|v| v.as_str()).unwrap_or("");
                    let review = raw.get("review").and_then(|v| v.as_str()).unwrap_or("");
                    conn.execute(
                        "UPDATE media_items SET status = ?1, rating_100 = ?2, rating = ?3, notes = ?4, review = ?5, updated_at = ?6 WHERE id = ?7",
                        params![status, r100, r10, notes, review, incoming_ts, id],
                    )?;
                    updated += 1;
                }
            }
            None => {
                let mut single = serde_json::json!({ "items": [raw] });
                if let Some(obj) = single["items"][0].as_object_mut() {
                    obj.remove("id");
                }
                let rep = crate::imports::import_json_backup(conn, usuario_id, &single)?;
                created += rep.created;
            }
        }
    }

    Ok((created, updated))
}
