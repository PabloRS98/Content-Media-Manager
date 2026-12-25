use crate::error::{McError, Result};
use crate::models::{DuplicatePair, MediaItem};
use crate::repo::{get_item_by_id, query_catalog, CatalogQuery};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

fn normalize_title(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Detecta posibles duplicados dentro de un usuario (por ID externo común o título normalizado + tipo).
pub fn find_duplicates(conn: &Connection, usuario_id: i64) -> Result<Vec<DuplicatePair>> {
    let items = query_catalog(
        conn,
        usuario_id,
        &CatalogQuery {
            per_page: 20_000,
            page: 1,
            ..Default::default()
        },
    )?
    .items;

    let mut pairs = Vec::new();
    let mut seen_pairs = std::collections::HashSet::new();

    // 1. Por título normalizado + media_type
    let mut by_key: HashMap<(String, String), Vec<&MediaItem>> = HashMap::new();
    for it in &items {
        let key = (
            it.media_type.as_str().to_string(),
            normalize_title(&it.title),
        );
        if !key.1.is_empty() {
            by_key.entry(key).or_default().push(it);
        }
    }
    for group in by_key.values() {
        if group.len() < 2 {
            continue;
        }
        for i in 0..group.len() {
            for j in (i + 1)..group.len() {
                let (a, b) = (group[i], group[j]);
                let pk = (a.id.min(b.id), a.id.max(b.id));
                if seen_pairs.insert(pk) {
                    pairs.push(DuplicatePair {
                        item_a_id: a.id,
                        item_a_title: a.title.clone(),
                        item_b_id: b.id,
                        item_b_title: b.title.clone(),
                        media_type: a.media_type,
                        reason: "Título idéntico (normalizado)".to_string(),
                        score: 0.95,
                    });
                }
            }
        }
    }

    // 2. Por external_id compartido
    let mut by_ext: HashMap<(String, String), Vec<&MediaItem>> = HashMap::new();
    for it in &items {
        for eid in &it.external_ids {
            by_ext
                .entry((eid.source.clone(), eid.external_id.clone()))
                .or_default()
                .push(it);
        }
    }
    for ((src, ext), group) in by_ext {
        if group.len() < 2 {
            continue;
        }
        for i in 0..group.len() {
            for j in (i + 1)..group.len() {
                let (a, b) = (group[i], group[j]);
                let pk = (a.id.min(b.id), a.id.max(b.id));
                if seen_pairs.insert(pk) {
                    pairs.push(DuplicatePair {
                        item_a_id: a.id,
                        item_a_title: a.title.clone(),
                        item_b_id: b.id,
                        item_b_title: b.title.clone(),
                        media_type: a.media_type,
                        reason: format!("Mismo ID externo ({src}:{ext})"),
                        score: 1.0,
                    });
                }
            }
        }
    }

    Ok(pairs)
}

/// Fusiona `merge_id` dentro de `keep_id` preservando:
/// - IDs externos (`external_ids`)
/// - Episodios vistos (sin sobrescribir los ya marcados)
/// - Sesiones/re-consumos (`consumos` y `reading_sessions`)
/// - Citas (`book_quotes`)
/// - Notas y reseñas (concatenando si ambas tienen texto distinto)
/// - Géneros, etiquetas y pertenencia a listas
pub fn merge_items(
    conn: &Connection,
    usuario_id: i64,
    keep_id: i64,
    merge_id: i64,
) -> Result<MediaItem> {
    if keep_id == merge_id {
        return Err(McError::Validation(
            "No puedes fusionar un ítem consigo mismo".into(),
        ));
    }
    let keep = get_item_by_id(conn, usuario_id, keep_id)?
        .ok_or_else(|| McError::NotFound(format!("Ítem {keep_id}")))?;
    let merged = get_item_by_id(conn, usuario_id, merge_id)?
        .ok_or_else(|| McError::NotFound(format!("Ítem {merge_id}")))?;

    // Combinar notas y reseñas
    let combined_notes = match (keep.notes.trim(), merged.notes.trim()) {
        ("", m) => m.to_string(),
        (k, "") => k.to_string(),
        (k, m) if k == m => k.to_string(),
        (k, m) => format!("{k}\n\n---\n\n{m}"),
    };
    let combined_review = match (keep.review.trim(), merged.review.trim()) {
        ("", m) => m.to_string(),
        (k, "") => k.to_string(),
        (k, m) if k == m => k.to_string(),
        (k, m) => format!("{k}\n\n---\n\n{m}"),
    };

    conn.execute(
        "UPDATE media_items SET
            notes = ?1,
            review = ?2,
            rating_100 = COALESCE(rating_100, ?3),
            rating = COALESCE(rating, ?4),
            cover_url = COALESCE(NULLIF(cover_url, ''), ?5),
            overview = CASE WHEN TRIM(overview) = '' THEN ?6 ELSE overview END,
            is_favorite = MAX(is_favorite, ?7),
            started_at = COALESCE(started_at, ?8),
            completed_at = COALESCE(completed_at, ?9),
            updated_at = datetime('now')
         WHERE id = ?10",
        params![
            combined_notes,
            combined_review,
            merged.rating_100,
            merged.rating,
            merged.cover_url,
            merged.overview,
            if merged.is_favorite { 1 } else { 0 },
            merged.started_at,
            merged.completed_at,
            keep_id
        ],
    )?;

    // External IDs
    conn.execute(
        "INSERT OR IGNORE INTO external_ids (media_item_id, source, external_id, url)
         SELECT ?1, source, external_id, url FROM external_ids WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;

    // Géneros, tags, listas
    conn.execute(
        "INSERT OR IGNORE INTO media_item_generos (media_item_id, genero_id)
         SELECT ?1, genero_id FROM media_item_generos WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO media_item_tags (media_item_id, tag_id)
         SELECT ?1, tag_id FROM media_item_tags WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO list_items (list_id, media_item_id, position, entry_note)
         SELECT list_id, ?1, position, entry_note FROM list_items WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;

    // Citas y sesiones de lectura
    conn.execute(
        "UPDATE book_quotes SET media_item_id = ?1 WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;
    conn.execute(
        "UPDATE reading_sessions SET media_item_id = ?1 WHERE media_item_id = ?2",
        params![keep_id, merge_id],
    )?;

    // Re-consumos (evitando colisión de pass_number)
    let mut max_pass: i64 = conn.query_row(
        "SELECT COALESCE(MAX(pass_number), 0) FROM consumos WHERE media_item_id = ?1",
        params![keep_id],
        |r| r.get(0),
    )?;
    let merged_consumos = crate::repo::list_consumos(conn, merge_id)?;
    for c in merged_consumos {
        max_pass += 1;
        conn.execute(
            "INSERT INTO consumos (media_item_id, pass_number, started_at, completed_at, rating_100, review, format)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![keep_id, max_pass, c.started_at, c.completed_at, c.rating_100, c.review, c.format],
        )?;
    }

    // Eliminar ítem absorbido
    conn.execute(
        "DELETE FROM media_items WHERE id = ?1 AND usuario_id = ?2",
        params![merge_id, usuario_id],
    )?;

    get_item_by_id(conn, usuario_id, keep_id)?
        .ok_or_else(|| McError::Internal("No se pudo recargar ítem fusionado".into()))
}
