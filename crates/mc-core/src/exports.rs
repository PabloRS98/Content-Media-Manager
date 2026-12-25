use crate::error::Result;
use crate::models::MediaType;
use crate::repo::{query_catalog, CatalogQuery};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// Exporta el catálogo completo de un usuario en formato JSON v2.0 (restaurable 1-clic).
pub fn export_json_v2(conn: &Connection, usuario_id: i64) -> Result<Value> {
    let items = query_catalog(
        conn,
        usuario_id,
        &CatalogQuery {
            per_page: 50_000,
            page: 1,
            ..Default::default()
        },
    )?
    .items;

    let mut episodes_all = Vec::new();
    let mut consumos_all = Vec::new();
    let mut quotes_all = Vec::new();
    let mut sessions_all = Vec::new();
    let mut season_meta_all = Vec::new();

    for it in &items {
        let eps = crate::repo::list_episodes(conn, it.id)?;
        for e in eps {
            episodes_all.push(serde_json::to_value(e)?);
        }
        for c in crate::repo::list_consumos(conn, it.id)? {
            consumos_all.push(serde_json::to_value(c)?);
        }
        for q in crate::repo::list_book_quotes(conn, it.id)? {
            quotes_all.push(serde_json::to_value(q)?);
        }
        for sm in crate::repo::list_season_meta(conn, it.id)? {
            season_meta_all.push(serde_json::to_value(sm)?);
        }
        let mut stmt = conn.prepare(
            "SELECT id, media_item_id, session_date, pages_read, minutes, note, created_at
             FROM reading_sessions WHERE media_item_id = ?1",
        )?;
        let rows = stmt.query_map(params![it.id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "media_item_id": r.get::<_, i64>(1)?,
                "session_date": r.get::<_, String>(2)?,
                "pages_read": r.get::<_, Option<i64>>(3)?,
                "minutes": r.get::<_, Option<i64>>(4)?,
                "note": r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                "created_at": r.get::<_, Option<String>>(6)?.unwrap_or_default(),
            }))
        })?;
        for r in rows {
            sessions_all.push(r?);
        }
    }

    let listas = crate::repo::list_listas(conn, usuario_id)?;
    let mut listas_json = Vec::new();
    for l in listas {
        let mut stmt = conn.prepare(
            "SELECT m.title, m.media_type, li.position, COALESCE(li.entry_note, '')
             FROM list_items li JOIN media_items m ON m.id = li.media_item_id
             WHERE li.list_id = ?1 ORDER BY li.position ASC",
        )?;
        let entries: Vec<Value> = stmt
            .query_map(params![l.id], |r| {
                Ok(json!({
                    "title": r.get::<_, String>(0)?,
                    "media_type": r.get::<_, String>(1)?,
                    "position": r.get::<_, i64>(2)?,
                    "entry_note": r.get::<_, String>(3)?,
                }))
            })?
            .filter_map(|x| x.ok())
            .collect();
        let mut lv = serde_json::to_value(l)?;
        if let Some(obj) = lv.as_object_mut() {
            obj.insert("entries".to_string(), Value::Array(entries));
        }
        listas_json.push(lv);
    }

    let mut goals = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT year, media_type, target_count FROM annual_goals WHERE usuario_id = ?1",
        )?;
        let rows = stmt.query_map(params![usuario_id], |r| {
            Ok(json!({
                "year": r.get::<_, i64>(0)?,
                "media_type": r.get::<_, String>(1)?,
                "target_count": r.get::<_, i64>(2)?,
            }))
        })?;
        for r in rows {
            goals.push(r?);
        }
    }

    Ok(json!({
        "format": "media-catalog-backup",
        "version": "2.0.0",
        "exported_at": Utc::now().to_rfc3339(),
        "items": items,
        "episodes": episodes_all,
        "listas": listas_json,
        "consumos": consumos_all,
        "book_quotes": quotes_all,
        "reading_sessions": sessions_all,
        "season_meta": season_meta_all,
        "annual_goals": goals,
    }))
}

/// Exporta el catálogo a CSV con BOM UTF-8 (compatible con Excel).
pub fn export_csv_utf8_bom(
    conn: &Connection,
    usuario_id: i64,
    media_type_filter: Option<MediaType>,
) -> Result<String> {
    let items = query_catalog(
        conn,
        usuario_id,
        &CatalogQuery {
            media_types: media_type_filter.into_iter().collect(),
            per_page: 50_000,
            page: 1,
            sort_by: Some("title".to_string()),
            sort_desc: false,
            ..Default::default()
        },
    )?
    .items;

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "id",
        "media_type",
        "title",
        "original_title",
        "year",
        "creator",
        "status",
        "priority",
        "rating_100",
        "public_rating",
        "is_favorite",
        "generos",
        "tags",
        "plataforma",
        "saga",
        "started_at",
        "completed_at",
        "isbn",
        "external_source",
        "external_id",
        "notes",
        "review",
    ])
    .map_err(|e| crate::error::McError::ImportExport(e.to_string()))?;

    for it in items {
        wtr.write_record([
            it.id.to_string(),
            it.media_type.as_str().to_string(),
            it.title,
            it.original_title.unwrap_or_default(),
            it.year.map(|y| y.to_string()).unwrap_or_default(),
            it.creator.unwrap_or_default(),
            it.status.as_str().to_string(),
            it.priority.as_str().to_string(),
            it.rating_100.map(|r| r.to_string()).unwrap_or_default(),
            it.public_rating
                .map(|r| format!("{r:.1}"))
                .unwrap_or_default(),
            if it.is_favorite { "1" } else { "0" }.to_string(),
            it.generos.join(", "),
            it.tags.join(", "),
            it.plataforma.or(it.storefront).unwrap_or_default(),
            it.saga.unwrap_or_default(),
            it.started_at.unwrap_or_default(),
            it.completed_at.unwrap_or_default(),
            it.isbn.unwrap_or_default(),
            it.external_source.unwrap_or_default(),
            it.external_id.unwrap_or_default(),
            it.notes,
            it.review,
        ])
        .map_err(|e| crate::error::McError::ImportExport(e.to_string()))?;
    }

    let raw = wtr
        .into_inner()
        .map_err(|e| crate::error::McError::ImportExport(e.to_string()))?;
    let mut out = String::from("\u{FEFF}");
    out.push_str(&String::from_utf8_lossy(&raw));
    Ok(out)
}
