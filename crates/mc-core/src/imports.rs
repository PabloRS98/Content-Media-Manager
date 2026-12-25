use crate::error::{McError, Result};
use crate::models::{BookFormat, ImportReport, MediaStatus, MediaType, Priority};
use crate::numeros::{parse_f64_in_range, parse_positive_i64};
use crate::providers::itunes_rss::parse_opml;
use crate::repo::{
    add_book_quote, add_consumo, add_external_id, add_item_to_lista, add_reading_session,
    create_item, create_lista, upsert_annual_goal, upsert_episodes, NewMediaItem,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::str::FromStr;

fn find_existing_item(
    conn: &Connection,
    usuario_id: i64,
    media_type: MediaType,
    title: &str,
    year: Option<i64>,
) -> Result<Option<i64>> {
    if let Some(y) = year {
        let found: Option<i64> = conn
            .query_row(
                "SELECT id FROM media_items WHERE usuario_id = ?1 AND media_type = ?2 AND LOWER(title) = LOWER(?3) AND year = ?4 LIMIT 1",
                params![usuario_id, media_type.as_str(), title.trim(), y],
                |r| r.get(0),
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM media_items WHERE usuario_id = ?1 AND media_type = ?2 AND LOWER(title) = LOWER(?3) LIMIT 1",
            params![usuario_id, media_type.as_str(), title.trim()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found)
}

fn split_list_field(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// Restauración 1-clic desde JSON v1 o v2 (resuelve listas por clave inequívoca `titulo + media_type`).
pub fn import_json_backup(
    conn: &Connection,
    usuario_id: i64,
    payload: &Value,
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "json_backup".to_string(),
        ..Default::default()
    };
    let items_arr = payload
        .get("items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| McError::ImportExport("JSON inválido: falta clave 'items'".into()))?;

    let mut old_id_to_new: HashMap<i64, i64> = HashMap::new();
    let mut key_to_new: HashMap<(String, String), i64> = HashMap::new();

    for it in items_arr {
        let title = it
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            report.skipped += 1;
            continue;
        }
        let mt = it
            .get("media_type")
            .and_then(|v| v.as_str())
            .and_then(|s| MediaType::from_str(s).ok())
            .unwrap_or(MediaType::Pelicula);
        let year = it.get("year").and_then(|v| v.as_i64());
        let old_id = it.get("id").and_then(|v| v.as_i64());

        if let Some(existing_id) = find_existing_item(conn, usuario_id, mt, title, year)? {
            if let Some(oid) = old_id {
                old_id_to_new.insert(oid, existing_id);
            }
            key_to_new.insert((title.to_lowercase(), mt.as_str().to_string()), existing_id);
            report.skipped += 1;
            continue;
        }

        let rating_100 = it
            .get("rating_100")
            .and_then(|v| v.as_i64())
            .or_else(|| it.get("rating").and_then(|v| v.as_i64()).map(|r| r * 10));
        let generos: Vec<String> = it
            .get("generos")
            .or_else(|| it.get("genres"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let tags: Vec<String> = it
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let new_item = NewMediaItem {
            media_type: Some(mt),
            title: title.to_string(),
            original_title: it
                .get("original_title")
                .and_then(|v| v.as_str())
                .map(String::from),
            language: it
                .get("language")
                .and_then(|v| v.as_str())
                .map(String::from),
            external_source: it
                .get("external_source")
                .and_then(|v| v.as_str())
                .map(String::from),
            external_id: it
                .get("external_id")
                .and_then(|v| v.as_str())
                .map(String::from),
            cover_url: it
                .get("cover_url")
                .and_then(|v| v.as_str())
                .map(String::from),
            year,
            creator: it.get("creator").and_then(|v| v.as_str()).map(String::from),
            overview: it
                .get("overview")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            cast: it.get("cast").and_then(|v| v.as_str()).map(String::from),
            status: it
                .get("status")
                .and_then(|v| v.as_str())
                .and_then(|s| MediaStatus::from_str(s).ok()),
            priority: it
                .get("priority")
                .and_then(|v| v.as_str())
                .and_then(|s| Priority::from_str(s).ok()),
            rating_100,
            public_rating: it.get("public_rating").and_then(|v| v.as_f64()),
            is_favorite: it
                .get("is_favorite")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            notes: it
                .get("notes")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            review: it
                .get("review")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            has_spoilers: it
                .get("has_spoilers")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            progress_current: it.get("progress_current").and_then(|v| v.as_f64()),
            progress_total: it.get("progress_total").and_then(|v| v.as_f64()),
            progress_unit: it
                .get("progress_unit")
                .and_then(|v| v.as_str())
                .map(String::from),
            runtime_minutes: it.get("runtime_minutes").and_then(|v| v.as_i64()),
            page_count: it.get("page_count").and_then(|v| v.as_i64()),
            hltb_main: it
                .get("hltb_main")
                .or_else(|| it.get("hltb_hours"))
                .and_then(|v| v.as_f64()),
            hltb_extra: it.get("hltb_extra").and_then(|v| v.as_f64()),
            hltb_100: it.get("hltb_100").and_then(|v| v.as_f64()),
            playtime_hours: it.get("playtime_hours").and_then(|v| v.as_f64()),
            storefront: it
                .get("storefront")
                .and_then(|v| v.as_str())
                .map(String::from),
            book_format: it
                .get("book_format")
                .and_then(|v| v.as_str())
                .and_then(|s| BookFormat::from_str(s).ok()),
            audiobook_minutes: it.get("audiobook_minutes").and_then(|v| v.as_i64()),
            isbn: it.get("isbn").and_then(|v| v.as_str()).map(String::from),
            publisher: it
                .get("publisher")
                .and_then(|v| v.as_str())
                .map(String::from),
            volumes_current: it.get("volumes_current").and_then(|v| v.as_i64()),
            volumes_total: it.get("volumes_total").and_then(|v| v.as_i64()),
            airing_status: it
                .get("airing_status")
                .and_then(|v| v.as_str())
                .map(String::from),
            plataforma: it
                .get("plataforma")
                .and_then(|v| v.as_str())
                .map(String::from),
            saga: it.get("saga").and_then(|v| v.as_str()).map(String::from),
            saga_order: it.get("saga_order").and_then(|v| v.as_i64()),
            tmdb_collection_id: it.get("tmdb_collection_id").and_then(|v| v.as_i64()),
            release_date: it
                .get("release_date")
                .and_then(|v| v.as_str())
                .map(String::from),
            started_at: it
                .get("started_at")
                .and_then(|v| v.as_str())
                .map(String::from),
            completed_at: it
                .get("completed_at")
                .and_then(|v| v.as_str())
                .map(String::from),
            generos,
            tags,
        };
        let created = create_item(conn, usuario_id, &new_item)?;
        if let Some(oid) = old_id {
            old_id_to_new.insert(oid, created.id);
        }
        key_to_new.insert((title.to_lowercase(), mt.as_str().to_string()), created.id);
        if let Some(ext_ids) = it.get("external_ids").and_then(|v| v.as_array()) {
            for eid in ext_ids {
                if let (Some(s), Some(e)) = (
                    eid.get("source").and_then(|v| v.as_str()),
                    eid.get("external_id").and_then(|v| v.as_str()),
                ) {
                    let _ = add_external_id(
                        conn,
                        created.id,
                        s,
                        e,
                        eid.get("url").and_then(|v| v.as_str()),
                    );
                }
            }
        }
        report.created += 1;
    }

    // Episodios
    if let Some(eps) = payload.get("episodes").and_then(|v| v.as_array()) {
        let mut by_item: HashMap<i64, Vec<crate::models::EpisodeData>> = HashMap::new();
        for e in eps {
            let Some(old_iid) = e.get("item_id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let Some(&new_iid) = old_id_to_new.get(&old_iid) else {
                continue;
            };
            by_item
                .entry(new_iid)
                .or_default()
                .push(crate::models::EpisodeData {
                    season_number: e.get("season_number").and_then(|v| v.as_i64()).unwrap_or(1),
                    episode_number: e
                        .get("episode_number")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(1),
                    name: e.get("name").and_then(|v| v.as_str()).map(String::from),
                    overview: e
                        .get("overview")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    air_date: e.get("air_date").and_then(|v| v.as_str()).map(String::from),
                    runtime_minutes: e.get("runtime_minutes").and_then(|v| v.as_i64()),
                    audio_url: e
                        .get("audio_url")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                });
        }
        for (new_iid, list) in by_item {
            let _ = upsert_episodes(conn, new_iid, &list);
        }
    }

    // Consumos
    if let Some(cons) = payload.get("consumos").and_then(|v| v.as_array()) {
        for c in cons {
            let Some(old_iid) = c.get("media_item_id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let Some(&new_iid) = old_id_to_new.get(&old_iid) else {
                continue;
            };
            let _ = add_consumo(
                conn,
                new_iid,
                c.get("started_at").and_then(|v| v.as_str()),
                c.get("completed_at").and_then(|v| v.as_str()),
                c.get("rating_100").and_then(|v| v.as_i64()),
                c.get("review").and_then(|v| v.as_str()).unwrap_or(""),
                c.get("format").and_then(|v| v.as_str()),
            );
        }
    }

    // Citas
    if let Some(qs) = payload.get("book_quotes").and_then(|v| v.as_array()) {
        for q in qs {
            let Some(old_iid) = q.get("media_item_id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let Some(&new_iid) = old_id_to_new.get(&old_iid) else {
                continue;
            };
            let _ = add_book_quote(
                conn,
                new_iid,
                q.get("page").and_then(|v| v.as_i64()),
                q.get("chapter").and_then(|v| v.as_str()),
                q.get("quote_text").and_then(|v| v.as_str()).unwrap_or(""),
                q.get("note").and_then(|v| v.as_str()).unwrap_or(""),
            );
        }
    }

    // Sesiones de lectura
    if let Some(ss) = payload.get("reading_sessions").and_then(|v| v.as_array()) {
        for s in ss {
            let Some(old_iid) = s.get("media_item_id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let Some(&new_iid) = old_id_to_new.get(&old_iid) else {
                continue;
            };
            let Some(d) = s.get("session_date").and_then(|v| v.as_str()) else {
                continue;
            };
            let _ = add_reading_session(
                conn,
                new_iid,
                d,
                s.get("pages_read").and_then(|v| v.as_i64()),
                s.get("minutes").and_then(|v| v.as_i64()),
                s.get("note").and_then(|v| v.as_str()).unwrap_or(""),
            );
        }
    }

    // Listas (resueltas por título + tipo para no romper IDs)
    if let Some(listas) = payload.get("listas").and_then(|v| v.as_array()) {
        for l in listas {
            let name = l.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            let existing_lid: Option<i64> = conn
                .query_row(
                    "SELECT id FROM listas WHERE usuario_id = ?1 AND name = ?2",
                    params![usuario_id, name],
                    |r| r.get(0),
                )
                .optional()?;
            let lid = match existing_lid {
                Some(id) => id,
                None => {
                    create_lista(
                        conn,
                        usuario_id,
                        name,
                        l.get("description").and_then(|v| v.as_str()).unwrap_or(""),
                        l.get("is_ranked")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        l.get("is_shared_house")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        l.get("smart_filter_json").and_then(|v| v.as_str()),
                    )?
                    .id
                }
            };
            if let Some(entries) = l.get("entries").and_then(|v| v.as_array()) {
                for e in entries {
                    let t = e
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_lowercase();
                    let mt = e
                        .get("media_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if let Some(&new_iid) = key_to_new.get(&(t, mt)) {
                        let _ = add_item_to_lista(
                            conn,
                            lid,
                            new_iid,
                            e.get("entry_note").and_then(|v| v.as_str()).unwrap_or(""),
                        );
                    }
                }
            }
        }
    }

    // Objetivos anuales
    if let Some(goals) = payload.get("annual_goals").and_then(|v| v.as_array()) {
        for g in goals {
            if let (Some(y), Some(mt), Some(tc)) = (
                g.get("year").and_then(|v| v.as_i64()),
                g.get("media_type").and_then(|v| v.as_str()),
                g.get("target_count").and_then(|v| v.as_i64()),
            ) {
                let _ = upsert_annual_goal(conn, usuario_id, y, mt, tc);
            }
        }
    }

    Ok(report)
}

/// Importador completo de `.zip` de Letterboxd (`watched`, `ratings`, `diary` con rewatches,
/// `reviews`, `watchlist`, `lists/*.csv`).
pub fn import_letterboxd_zip(
    conn: &Connection,
    usuario_id: i64,
    zip_bytes: &[u8],
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "letterboxd_zip".to_string(),
        ..Default::default()
    };
    let reader = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| McError::ImportExport(format!("ZIP Letterboxd inválido: {e}")))?;

    let mut files: HashMap<String, String> = HashMap::new();
    for i in 0..archive.len() {
        let Ok(mut f) = archive.by_index(i) else {
            continue;
        };
        let name = f.name().to_lowercase();
        if !name.ends_with(".csv") {
            continue;
        }
        let mut content = String::new();
        if f.read_to_string(&mut content).is_ok() {
            files.insert(name, content);
        }
    }

    let upsert_movie = |conn: &Connection,
                        report: &mut ImportReport,
                        title: &str,
                        year: Option<i64>,
                        status: MediaStatus,
                        rating_100: Option<i64>,
                        watched_date: Option<&str>,
                        review: Option<&str>,
                        is_rewatch: bool|
     -> Result<i64> {
        let existing = find_existing_item(conn, usuario_id, MediaType::Pelicula, title, year)?;
        let item_id = if let Some(id) = existing {
            if let Some(r) = rating_100 {
                let r10 = (r as f64 / 10.0).round() as i64;
                conn.execute(
                    "UPDATE media_items SET rating_100 = COALESCE(?1, rating_100), rating = COALESCE(?2, rating), status = CASE WHEN status = 'pendiente' THEN ?3 ELSE status END, updated_at = datetime('now') WHERE id = ?4",
                    params![r, r10, status.as_str(), id],
                )?;
            }
            if let Some(rev) = review.filter(|s| !s.trim().is_empty()) {
                conn.execute(
                    "UPDATE media_items SET review = CASE WHEN TRIM(review) = '' THEN ?1 ELSE review END WHERE id = ?2",
                    params![rev, id],
                )?;
            }
            report.updated += 1;
            id
        } else {
            let item = create_item(
                conn,
                usuario_id,
                &NewMediaItem {
                    media_type: Some(MediaType::Pelicula),
                    title: title.to_string(),
                    year,
                    status: Some(status),
                    rating_100,
                    completed_at: watched_date.map(String::from),
                    review: review.unwrap_or("").to_string(),
                    ..Default::default()
                },
            )?;
            report.created += 1;
            item.id
        };

        if is_rewatch || watched_date.is_some() {
            let _ = add_consumo(
                conn,
                item_id,
                None,
                watched_date,
                rating_100,
                review.unwrap_or(""),
                None,
            );
        }
        Ok(item_id)
    };

    for (key, status) in [
        ("watched.csv", MediaStatus::Completado),
        ("watchlist.csv", MediaStatus::Wishlist),
    ] {
        if let Some(csv_text) = files.get(key) {
            let mut rdr = csv::Reader::from_reader(csv_text.as_bytes());
            let headers = rdr.headers().ok().cloned().unwrap_or_default();
            for rec in rdr.records().flatten() {
                let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
                let Some(title) = row.get("Name").copied().filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                let year = row.get("Year").and_then(|s| parse_positive_i64(s));
                let _ = upsert_movie(
                    conn,
                    &mut report,
                    title,
                    year,
                    status,
                    None,
                    None,
                    None,
                    false,
                )?;
            }
        }
    }

    if let Some(csv_text) = files.get("ratings.csv") {
        let mut rdr = csv::Reader::from_reader(csv_text.as_bytes());
        let headers = rdr.headers().ok().cloned().unwrap_or_default();
        for rec in rdr.records().flatten() {
            let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
            let Some(title) = row.get("Name").copied().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let year = row.get("Year").and_then(|s| parse_positive_i64(s));
            let rating_100 = row
                .get("Rating")
                .and_then(|s| parse_f64_in_range(s, 0.5, 5.0))
                .map(|v| (v * 20.0).round() as i64);
            let _ = upsert_movie(
                conn,
                &mut report,
                title,
                year,
                MediaStatus::Completado,
                rating_100,
                None,
                None,
                false,
            )?;
        }
    }

    if let Some(csv_text) = files.get("diary.csv") {
        let mut rdr = csv::Reader::from_reader(csv_text.as_bytes());
        let headers = rdr.headers().ok().cloned().unwrap_or_default();
        for rec in rdr.records().flatten() {
            let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
            let Some(title) = row.get("Name").copied().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let year = row.get("Year").and_then(|s| parse_positive_i64(s));
            let rating_100 = row
                .get("Rating")
                .and_then(|s| parse_f64_in_range(s, 0.5, 5.0))
                .map(|v| (v * 20.0).round() as i64);
            let wdate = row
                .get("Watched Date")
                .copied()
                .filter(|s| !s.trim().is_empty());
            let is_rewatch = row
                .get("Rewatch")
                .map(|s| s.eq_ignore_ascii_case("yes"))
                .unwrap_or(false);
            let _ = upsert_movie(
                conn,
                &mut report,
                title,
                year,
                MediaStatus::Completado,
                rating_100,
                wdate,
                None,
                is_rewatch,
            )?;
        }
    }

    if let Some(csv_text) = files.get("reviews.csv") {
        let mut rdr = csv::Reader::from_reader(csv_text.as_bytes());
        let headers = rdr.headers().ok().cloned().unwrap_or_default();
        for rec in rdr.records().flatten() {
            let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
            let Some(title) = row.get("Name").copied().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let year = row.get("Year").and_then(|s| parse_positive_i64(s));
            let rating_100 = row
                .get("Rating")
                .and_then(|s| parse_f64_in_range(s, 0.5, 5.0))
                .map(|v| (v * 20.0).round() as i64);
            let rev = row.get("Review").copied();
            let wdate = row
                .get("Watched Date")
                .copied()
                .filter(|s| !s.trim().is_empty());
            let _ = upsert_movie(
                conn,
                &mut report,
                title,
                year,
                MediaStatus::Completado,
                rating_100,
                wdate,
                rev,
                false,
            )?;
        }
    }

    // Listas custom `lists/*.csv`
    for (fname, csv_text) in &files {
        if !fname.starts_with("lists/") {
            continue;
        }
        let list_name = fname
            .trim_start_matches("lists/")
            .trim_end_matches(".csv")
            .replace('-', " ");
        let lid = create_lista(
            conn,
            usuario_id,
            &list_name,
            "Importada de Letterboxd",
            false,
            false,
            None,
        )
        .map(|l| l.id)
        .or_else(|_| {
            conn.query_row(
                "SELECT id FROM listas WHERE usuario_id = ?1 AND name = ?2",
                params![usuario_id, list_name],
                |r| r.get(0),
            )
            .map_err(McError::from)
        })?;
        // En Letterboxd las listas tienen un bloque de cabecera antes de "Position,Name,Year,URL,Description"
        let body = csv_text
            .find("Position,Name,Year")
            .map(|idx| &csv_text[idx..])
            .unwrap_or(csv_text.as_str());
        let mut rdr = csv::Reader::from_reader(body.as_bytes());
        let headers = rdr.headers().ok().cloned().unwrap_or_default();
        for rec in rdr.records().flatten() {
            let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
            let Some(title) = row.get("Name").copied().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let year = row.get("Year").and_then(|s| parse_positive_i64(s));
            let iid = upsert_movie(
                conn,
                &mut report,
                title,
                year,
                MediaStatus::Pendiente,
                None,
                None,
                None,
                false,
            )?;
            let note = row.get("Description").copied().unwrap_or("");
            let _ = add_item_to_lista(conn, lid, iid, note);
        }
    }

    Ok(report)
}

/// Importador Goodreads / StoryGraph CSV.
pub fn import_goodreads_csv(
    conn: &Connection,
    usuario_id: i64,
    csv_bytes: &[u8],
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "goodreads_csv".to_string(),
        ..Default::default()
    };
    let mut rdr = csv::Reader::from_reader(csv_bytes);
    let headers = rdr.headers().ok().cloned().unwrap_or_default();
    for rec in rdr.records().flatten() {
        let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
        let Some(title) = row.get("Title").copied().filter(|s| !s.trim().is_empty()) else {
            report.skipped += 1;
            continue;
        };
        let year = row
            .get("Original Publication Year")
            .or_else(|| row.get("Year Published"))
            .and_then(|s| parse_positive_i64(s));
        if find_existing_item(conn, usuario_id, MediaType::Libro, title, year)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let shelf = row
            .get("Exclusive Shelf")
            .or_else(|| row.get("Read Status"))
            .copied()
            .unwrap_or("")
            .to_lowercase();
        let status = match shelf.as_str() {
            "read" => MediaStatus::Completado,
            "currently-reading" | "currently reading" => MediaStatus::EnProgreso,
            "to-read" | "to read" => MediaStatus::Pendiente,
            _ => MediaStatus::Pendiente,
        };
        let rating_100 = row
            .get("My Rating")
            .or_else(|| row.get("Star Rating"))
            .and_then(|s| parse_f64_in_range(s, 0.5, 5.0))
            .map(|v| (v * 20.0).round() as i64);
        let isbn = row
            .get("ISBN13")
            .or_else(|| row.get("ISBN"))
            .map(|s| s.trim_matches(['=', '"', ' ']).to_string())
            .filter(|s| !s.is_empty());
        let book_format = row.get("Binding").or_else(|| row.get("Format")).map(|s| {
            let l = s.to_lowercase();
            if l.contains("audio") {
                BookFormat::Audiolibro
            } else if l.contains("kindle") || l.contains("ebook") {
                BookFormat::Ebook
            } else {
                BookFormat::Fisico
            }
        });
        let tags = row
            .get("Bookshelves")
            .or_else(|| row.get("Tags"))
            .map(|s| split_list_field(s))
            .unwrap_or_default();
        let review = row
            .get("My Review")
            .or_else(|| row.get("Review"))
            .copied()
            .unwrap_or("");
        let item = create_item(
            conn,
            usuario_id,
            &NewMediaItem {
                media_type: Some(MediaType::Libro),
                title: title.to_string(),
                year,
                creator: row
                    .get("Author")
                    .or_else(|| row.get("Authors"))
                    .map(|s| s.to_string()),
                status: Some(status),
                rating_100,
                review: review.to_string(),
                page_count: row
                    .get("Number of Pages")
                    .and_then(|s| parse_positive_i64(s)),
                isbn,
                publisher: row
                    .get("Publisher")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                book_format,
                completed_at: row
                    .get("Date Read")
                    .or_else(|| row.get("Last Date Read"))
                    .copied()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.replace('/', "-")),
                external_source: Some("goodreads".to_string()),
                external_id: row
                    .get("Book Id")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                tags,
                ..Default::default()
            },
        )?;
        let read_count = row
            .get("Read Count")
            .and_then(|s| parse_positive_i64(s))
            .unwrap_or(0);
        for _ in 1..read_count {
            let _ = add_consumo(conn, item.id, None, None, rating_100, "", None);
        }
        report.created += 1;
    }
    Ok(report)
}

/// Importador IMDb CSV (ratings / watchlist).
pub fn import_imdb_csv(
    conn: &Connection,
    usuario_id: i64,
    csv_bytes: &[u8],
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "imdb_csv".to_string(),
        ..Default::default()
    };
    let mut rdr = csv::Reader::from_reader(csv_bytes);
    let headers = rdr.headers().ok().cloned().unwrap_or_default();
    for rec in rdr.records().flatten() {
        let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
        let Some(title) = row.get("Title").copied().filter(|s| !s.trim().is_empty()) else {
            report.skipped += 1;
            continue;
        };
        let ttype = row.get("Title Type").copied().unwrap_or("").to_lowercase();
        let mt = if ttype.contains("tv") || ttype.contains("series") {
            MediaType::Serie
        } else {
            MediaType::Pelicula
        };
        let year = row.get("Year").and_then(|s| parse_positive_i64(s));
        if find_existing_item(conn, usuario_id, mt, title, year)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let rating_100 = row
            .get("Your Rating")
            .and_then(|s| parse_f64_in_range(s, 1.0, 10.0))
            .map(|v| (v * 10.0).round() as i64);
        let status = if rating_100.is_some() {
            MediaStatus::Completado
        } else {
            MediaStatus::Pendiente
        };
        create_item(
            conn,
            usuario_id,
            &NewMediaItem {
                media_type: Some(mt),
                title: title.to_string(),
                year,
                creator: row
                    .get("Directors")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                status: Some(status),
                rating_100,
                public_rating: row
                    .get("IMDb Rating")
                    .and_then(|s| parse_f64_in_range(s, 0.0, 10.0)),
                runtime_minutes: row
                    .get("Runtime (mins)")
                    .and_then(|s| parse_positive_i64(s)),
                generos: row
                    .get("Genres")
                    .map(|s| split_list_field(s))
                    .unwrap_or_default(),
                external_source: Some("imdb".to_string()),
                external_id: row
                    .get("Const")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                ..Default::default()
            },
        )?;
        report.created += 1;
    }
    Ok(report)
}

/// Importador Trakt CSV.
pub fn import_trakt_csv(
    conn: &Connection,
    usuario_id: i64,
    csv_bytes: &[u8],
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "trakt_csv".to_string(),
        ..Default::default()
    };
    let mut rdr = csv::Reader::from_reader(csv_bytes);
    let headers = rdr.headers().ok().cloned().unwrap_or_default();
    for rec in rdr.records().flatten() {
        let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
        let Some(title) = row
            .get("title")
            .or_else(|| row.get("Title"))
            .copied()
            .filter(|s| !s.trim().is_empty())
        else {
            report.skipped += 1;
            continue;
        };
        let t = row.get("type").copied().unwrap_or("movie").to_lowercase();
        let mt = if t.contains("show") || t.contains("episode") {
            MediaType::Serie
        } else {
            MediaType::Pelicula
        };
        let year = row
            .get("year")
            .or_else(|| row.get("Year"))
            .and_then(|s| parse_positive_i64(s));
        if find_existing_item(conn, usuario_id, mt, title, year)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let rating_100 = row
            .get("rating")
            .and_then(|s| parse_f64_in_range(s, 1.0, 10.0))
            .map(|v| (v * 10.0).round() as i64);
        create_item(
            conn,
            usuario_id,
            &NewMediaItem {
                media_type: Some(mt),
                title: title.to_string(),
                year,
                status: Some(MediaStatus::Completado),
                rating_100,
                external_source: row.get("imdb").map(|_| "imdb".to_string()),
                external_id: row
                    .get("imdb")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                ..Default::default()
            },
        )?;
        report.created += 1;
    }
    Ok(report)
}

/// Importador Backloggd / GOG / Epic CSV (`Platform -> plataforma`, `Developer -> creator`).
pub fn import_games_csv(
    conn: &Connection,
    usuario_id: i64,
    csv_bytes: &[u8],
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "games_csv".to_string(),
        ..Default::default()
    };
    let mut rdr = csv::Reader::from_reader(csv_bytes);
    let headers = rdr.headers().ok().cloned().unwrap_or_default();
    for rec in rdr.records().flatten() {
        let row: HashMap<&str, &str> = headers.iter().zip(rec.iter()).collect();
        let Some(title) = row
            .get("Title")
            .or_else(|| row.get("Name"))
            .copied()
            .filter(|s| !s.trim().is_empty())
        else {
            report.skipped += 1;
            continue;
        };
        let year = row
            .get("Release Year")
            .or_else(|| row.get("Year"))
            .and_then(|s| parse_positive_i64(s));
        if find_existing_item(conn, usuario_id, MediaType::Videojuego, title, year)?.is_some() {
            report.skipped += 1;
            continue;
        }
        let rating_100 = row
            .get("Rating")
            .and_then(|s| parse_f64_in_range(s, 0.5, 5.0))
            .map(|v| (v * 20.0).round() as i64);
        let status_s = row.get("Status").copied().unwrap_or("").to_lowercase();
        let status = match status_s.as_str() {
            "played" | "completed" => MediaStatus::Completado,
            "playing" => MediaStatus::EnProgreso,
            "wishlist" => MediaStatus::Wishlist,
            "abandoned" | "dropped" => MediaStatus::Abandonado,
            _ => MediaStatus::Pendiente,
        };
        create_item(
            conn,
            usuario_id,
            &NewMediaItem {
                media_type: Some(MediaType::Videojuego),
                title: title.to_string(),
                year,
                creator: row
                    .get("Developer")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                plataforma: row
                    .get("Platform")
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                storefront: row
                    .get("Store")
                    .or_else(|| row.get("Storefront"))
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty()),
                playtime_hours: row
                    .get("Playtime")
                    .and_then(|s| parse_f64_in_range(s, 0.0, 50_000.0)),
                status: Some(status),
                rating_100,
                review: row.get("Review").copied().unwrap_or("").to_string(),
                ..Default::default()
            },
        )?;
        report.created += 1;
    }
    Ok(report)
}

/// Importador OPML de suscripciones de podcast.
pub fn import_opml_podcasts(
    conn: &Connection,
    usuario_id: i64,
    opml_xml: &str,
) -> Result<ImportReport> {
    let mut report = ImportReport {
        source: "opml".to_string(),
        ..Default::default()
    };
    let feeds = parse_opml(opml_xml)?;
    for f in feeds {
        let title = if f.title.trim().is_empty() {
            f.xml_url.clone()
        } else {
            f.title.clone()
        };
        if find_existing_item(conn, usuario_id, MediaType::Podcast, &title, None)?.is_some() {
            report.skipped += 1;
            continue;
        }
        create_item(
            conn,
            usuario_id,
            &NewMediaItem {
                media_type: Some(MediaType::Podcast),
                title,
                external_source: Some("rss".to_string()),
                external_id: Some(f.xml_url),
                status: Some(MediaStatus::EnProgreso),
                ..Default::default()
            },
        )?;
        report.created += 1;
    }
    Ok(report)
}
