use crate::auth::{row_to_usuario, USUARIO_SELECT};
use crate::error::{McError, Result};
use crate::migrations::normalize_external_pair;
use crate::models::{
    AnnualGoal, BookFormat, BookQuote, Consumo, Episode, EpisodeData, EpisodeStats, ExternalId,
    Genero, HouseRecommendation, Lista, MediaItem, MediaStatus, MediaType, Priority,
    ProviderDetails, ReadingSession, SeasonMeta, Tag, UndoAction, Usuario,
};
use chrono::{NaiveDate, Utc};
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;
use uuid::Uuid;

pub const ITEM_SELECT_COLS: &str = r#"
    m.id, m.usuario_id, m.media_type, m.title, m.original_title, m.language, m.title_locked,
    m.external_id, m.external_source, m.cover_url, m.cover_local, m.cover_checked_at,
    m.year, m.creator, m.overview, m."cast", m.status, m.priority,
    m.rating, m.rating_100, m.public_rating, m.is_favorite, m.notes, m.review, m.has_spoilers,
    m.progress_current, m.progress_total, m.progress_unit,
    m.runtime_minutes, m.page_count, m.hltb_hours, m.hltb_main, m.hltb_extra, m.hltb_100,
    m.playtime_hours, m.storefront, m.achievements_unlocked, m.achievements_total, m.exe_process_name,
    m.book_format, m.audiobook_minutes, m.isbn, m.publisher, m.pace, m.moods,
    m.volumes_current, m.volumes_total, m.is_single_episode, m.parent_podcast_title,
    m.airing_status, m.include_specials, m.plataforma, m.saga, m.saga_order,
    m.tmdb_collection_id, m.release_date, m.release_notified, m.started_at, m.completed_at,
    m.created_at, m.updated_at
"#;

pub fn row_to_item(r: &Row<'_>) -> rusqlite::Result<MediaItem> {
    let mt_s: String = r.get(2)?;
    let st_s: String = r.get(16)?;
    let pr_s: String = r.get(17)?;
    let bf_s: Option<String> = r.get(39)?;
    Ok(MediaItem {
        id: r.get(0)?,
        usuario_id: r.get(1)?,
        media_type: MediaType::from_str(&mt_s).unwrap_or(MediaType::Pelicula),
        title: r.get(3)?,
        original_title: r.get(4)?,
        language: r.get(5)?,
        title_locked: r.get::<_, i64>(6).unwrap_or(0) != 0,
        external_id: r.get(7)?,
        external_source: r.get(8)?,
        cover_url: r.get(9)?,
        cover_local: r.get(10)?,
        cover_checked_at: r.get(11)?,
        year: r.get(12)?,
        creator: r.get(13)?,
        overview: r.get::<_, Option<String>>(14)?.unwrap_or_default(),
        cast: r.get(15)?,
        status: MediaStatus::from_str(&st_s).unwrap_or(MediaStatus::Pendiente),
        priority: Priority::from_str(&pr_s).unwrap_or(Priority::Media),
        rating: r.get(18)?,
        rating_100: r.get(19)?,
        public_rating: r.get(20)?,
        is_favorite: r.get::<_, i64>(21).unwrap_or(0) != 0,
        notes: r.get::<_, Option<String>>(22)?.unwrap_or_default(),
        review: r.get::<_, Option<String>>(23)?.unwrap_or_default(),
        has_spoilers: r.get::<_, i64>(24).unwrap_or(0) != 0,
        progress_current: r.get(25)?,
        progress_total: r.get(26)?,
        progress_unit: r.get(27)?,
        runtime_minutes: r.get(28)?,
        page_count: r.get(29)?,
        hltb_hours: r.get(30)?,
        hltb_main: r.get(31)?,
        hltb_extra: r.get(32)?,
        hltb_100: r.get(33)?,
        playtime_hours: r.get(34)?,
        storefront: r.get(35)?,
        achievements_unlocked: r.get(36)?,
        achievements_total: r.get(37)?,
        exe_process_name: r.get(38)?,
        book_format: bf_s.as_deref().and_then(|s| BookFormat::from_str(s).ok()),
        audiobook_minutes: r.get(40)?,
        isbn: r.get(41)?,
        publisher: r.get(42)?,
        pace: r.get(43)?,
        moods: r.get(44)?,
        volumes_current: r.get(45)?,
        volumes_total: r.get(46)?,
        is_single_episode: r.get::<_, i64>(47).unwrap_or(0) != 0,
        parent_podcast_title: r.get(48)?,
        airing_status: r.get(49)?,
        include_specials: r.get::<_, i64>(50).unwrap_or(0) != 0,
        plataforma: r.get(51)?,
        saga: r.get(52)?,
        saga_order: r.get(53)?,
        tmdb_collection_id: r.get(54)?,
        release_date: r.get(55)?,
        release_notified: r.get::<_, i64>(56).unwrap_or(0) != 0,
        started_at: r.get(57)?,
        completed_at: r.get(58)?,
        created_at: r.get::<_, Option<String>>(59)?.unwrap_or_default(),
        updated_at: r.get::<_, Option<String>>(60)?.unwrap_or_default(),
        generos: vec![],
        tags: vec![],
        external_ids: vec![],
        episode_stats: None,
    })
}

// ---------- Usuarios ----------

pub fn list_usuarios(conn: &Connection) -> Result<Vec<Usuario>> {
    let mut stmt = conn.prepare(&format!("{USUARIO_SELECT} ORDER BY id ASC"))?;
    let rows = stmt.query_map([], row_to_usuario)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn get_usuario(conn: &Connection, id: i64) -> Result<Option<Usuario>> {
    let u = conn
        .query_row(
            &format!("{USUARIO_SELECT} WHERE id = ?1"),
            params![id],
            row_to_usuario,
        )
        .optional()?;
    Ok(u)
}

pub fn create_usuario(
    conn: &Connection,
    nombre: &str,
    password_hash: Option<&str>,
) -> Result<Usuario> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err(McError::Validation(
            "El nombre de usuario no puede estar vacío".into(),
        ));
    }
    let token = Uuid::new_v4().simple().to_string();
    conn.execute(
        "INSERT INTO usuarios (nombre, password_hash, webhook_token, created_at)
         VALUES (?1, ?2, ?3, datetime('now'))",
        params![nombre, password_hash, token],
    )?;
    let id = conn.last_insert_rowid();
    get_usuario(conn, id)?.ok_or_else(|| McError::Internal("No se pudo leer usuario creado".into()))
}

pub fn get_usuario_by_webhook_token(conn: &Connection, token: &str) -> Result<Option<Usuario>> {
    let u = conn
        .query_row(
            &format!("{USUARIO_SELECT} WHERE webhook_token = ?1"),
            params![token.trim()],
            row_to_usuario,
        )
        .optional()?;
    Ok(u)
}

// ---------- Media Items CRUD ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewMediaItem {
    pub media_type: Option<MediaType>,
    pub title: String,
    pub original_title: Option<String>,
    pub language: Option<String>,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
    pub cover_url: Option<String>,
    pub year: Option<i64>,
    pub creator: Option<String>,
    pub overview: String,
    pub cast: Option<String>,
    pub status: Option<MediaStatus>,
    pub priority: Option<Priority>,
    pub rating_100: Option<i64>,
    pub public_rating: Option<f64>,
    pub is_favorite: bool,
    pub notes: String,
    pub review: String,
    pub has_spoilers: bool,
    pub progress_current: Option<f64>,
    pub progress_total: Option<f64>,
    pub progress_unit: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub page_count: Option<i64>,
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_100: Option<f64>,
    pub playtime_hours: Option<f64>,
    pub storefront: Option<String>,
    pub book_format: Option<BookFormat>,
    pub audiobook_minutes: Option<i64>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub volumes_current: Option<i64>,
    pub volumes_total: Option<i64>,
    pub airing_status: Option<String>,
    pub plataforma: Option<String>,
    pub saga: Option<String>,
    pub saga_order: Option<i64>,
    pub tmdb_collection_id: Option<i64>,
    pub release_date: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub generos: Vec<String>,
    pub tags: Vec<String>,
}

pub fn create_item(conn: &Connection, usuario_id: i64, input: &NewMediaItem) -> Result<MediaItem> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err(McError::Validation("El título no puede estar vacío".into()));
    }
    let mt = input.media_type.unwrap_or(MediaType::Pelicula);
    let st = input.status.unwrap_or(MediaStatus::Pendiente);
    let pr = input.priority.unwrap_or(Priority::Media);
    let rating_100 = input.rating_100.map(|r| r.clamp(0, 100));
    let rating_10 = rating_100.map(|r| (r as f64 / 10.0).round() as i64);

    let (norm_src, norm_ext) = match (&input.external_source, &input.external_id) {
        (Some(s), Some(e)) if !s.trim().is_empty() && !e.trim().is_empty() => {
            let (ns, ne) = normalize_external_pair(s, e);
            (Some(ns), Some(ne))
        }
        _ => (None, None),
    };

    conn.execute(
        r#"INSERT INTO media_items (
            usuario_id, media_type, title, original_title, language,
            external_source, external_id, cover_url, year, creator, overview, "cast",
            status, priority, rating, rating_100, public_rating, is_favorite,
            notes, review, has_spoilers,
            progress_current, progress_total, progress_unit,
            runtime_minutes, page_count, hltb_main, hltb_extra, hltb_100,
            playtime_hours, storefront, book_format, audiobook_minutes,
            isbn, publisher, volumes_current, volumes_total,
            airing_status, plataforma, saga, saga_order, tmdb_collection_id,
            release_date, started_at, completed_at, created_at, updated_at
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5,
            ?6, ?7, ?8, ?9, ?10, ?11, ?12,
            ?13, ?14, ?15, ?16, ?17, ?18,
            ?19, ?20, ?21,
            ?22, ?23, ?24,
            ?25, ?26, ?27, ?28, ?29,
            ?30, ?31, ?32, ?33,
            ?34, ?35, ?36, ?37,
            ?38, ?39, ?40, ?41, ?42,
            ?43, ?44, ?45, datetime('now'), datetime('now')
        )"#,
        params![
            usuario_id,
            mt.as_str(),
            title,
            input.original_title,
            input.language,
            norm_src,
            norm_ext,
            input.cover_url,
            input.year,
            input.creator,
            input.overview,
            input.cast,
            st.as_str(),
            pr.as_str(),
            rating_10,
            rating_100,
            input.public_rating,
            if input.is_favorite { 1 } else { 0 },
            input.notes,
            input.review,
            if input.has_spoilers { 1 } else { 0 },
            input.progress_current,
            input.progress_total,
            input.progress_unit,
            input.runtime_minutes,
            input.page_count,
            input.hltb_main,
            input.hltb_extra,
            input.hltb_100,
            input.playtime_hours,
            input.storefront,
            input.book_format.map(|b| b.as_str().to_string()),
            input.audiobook_minutes,
            input.isbn,
            input.publisher,
            input.volumes_current,
            input.volumes_total,
            input.airing_status,
            input.plataforma,
            input.saga,
            input.saga_order,
            input.tmdb_collection_id,
            input.release_date,
            input.started_at,
            input.completed_at,
        ],
    )?;
    let id = conn.last_insert_rowid();

    if let (Some(src), Some(ext)) = (norm_src, norm_ext) {
        add_external_id(conn, id, &src, &ext, None)?;
    }
    set_item_generos(conn, id, &input.generos)?;
    set_item_tags(conn, id, &input.tags)?;

    get_item_by_id(conn, usuario_id, id)?
        .ok_or_else(|| McError::Internal("No se pudo recuperar el ítem recién creado".into()))
}

pub fn get_item_by_id(conn: &Connection, usuario_id: i64, id: i64) -> Result<Option<MediaItem>> {
    let mut item: Option<MediaItem> = conn
        .query_row(
            &format!("SELECT {ITEM_SELECT_COLS} FROM media_items m WHERE m.id = ?1 AND m.usuario_id = ?2"),
            params![id, usuario_id],
            row_to_item,
        )
        .optional()?;
    if let Some(ref mut it) = item {
        hydrate_item(conn, it)?;
    }
    Ok(item)
}

pub fn hydrate_item(conn: &Connection, item: &mut MediaItem) -> Result<()> {
    item.generos = get_item_generos(conn, item.id)?;
    item.tags = get_item_tags(conn, item.id)?;
    item.external_ids = get_external_ids(conn, item.id)?;
    if item.media_type.is_episodic() {
        item.episode_stats = Some(compute_episode_stats(conn, item.id, item.include_specials)?);
    }
    Ok(())
}

pub fn delete_item(conn: &Connection, usuario_id: i64, id: i64) -> Result<bool> {
    let affected = conn.execute(
        "DELETE FROM media_items WHERE id = ?1 AND usuario_id = ?2",
        params![id, usuario_id],
    )?;
    Ok(affected > 0)
}

pub fn update_status_and_rating(
    conn: &Connection,
    usuario_id: i64,
    id: i64,
    status: Option<MediaStatus>,
    rating_100: Option<Option<i64>>,
    is_favorite: Option<bool>,
) -> Result<Option<MediaItem>> {
    if let Some(st) = status {
        conn.execute(
            "UPDATE media_items SET status = ?1, updated_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
            params![st.as_str(), id, usuario_id],
        )?;
        if st == MediaStatus::Completado {
            let today = Utc::now().format("%Y-%m-%d").to_string();
            conn.execute(
                "UPDATE media_items SET completed_at = COALESCE(completed_at, ?1) WHERE id = ?2 AND usuario_id = ?3",
                params![today, id, usuario_id],
            )?;
        }
    }
    if let Some(r_opt) = rating_100 {
        let r100 = r_opt.map(|r| r.clamp(0, 100));
        let r10 = r100.map(|r| (r as f64 / 10.0).round() as i64);
        conn.execute(
            "UPDATE media_items SET rating_100 = ?1, rating = ?2, updated_at = datetime('now') WHERE id = ?3 AND usuario_id = ?4",
            params![r100, r10, id, usuario_id],
        )?;
    }
    if let Some(fav) = is_favorite {
        conn.execute(
            "UPDATE media_items SET is_favorite = ?1, updated_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
            params![if fav { 1 } else { 0 }, id, usuario_id],
        )?;
    }
    get_item_by_id(conn, usuario_id, id)
}

// ---------- Regla sagrada de enriquecimiento ----------

pub fn add_external_id(
    conn: &Connection,
    media_item_id: i64,
    source: &str,
    external_id: &str,
    url: Option<&str>,
) -> Result<()> {
    let (src, ext) = normalize_external_pair(source, external_id);
    if src.is_empty() || ext.is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO external_ids (media_item_id, source, external_id, url)
         VALUES (?1, ?2, ?3, ?4)",
        params![media_item_id, src, ext, url],
    )?;
    Ok(())
}

pub fn get_external_ids(conn: &Connection, media_item_id: i64) -> Result<Vec<ExternalId>> {
    let mut stmt = conn.prepare(
        "SELECT id, media_item_id, source, external_id, url
         FROM external_ids WHERE media_item_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![media_item_id], |r| {
        Ok(ExternalId {
            id: r.get(0)?,
            media_item_id: r.get(1)?,
            source: r.get(2)?,
            external_id: r.get(3)?,
            url: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Enriquece un ítem con datos de un proveedor:
/// - **Nunca borra IDs externos previos** (los añade en `external_ids`).
/// - **Nunca sobrescribe `title`** salvo que `overwrite_title == true` y `title_locked == false`.
pub fn enrich_item(
    conn: &Connection,
    usuario_id: i64,
    item_id: i64,
    details: &ProviderDetails,
    overwrite_title: bool,
) -> Result<MediaItem> {
    let existing = get_item_by_id(conn, usuario_id, item_id)?
        .ok_or_else(|| McError::NotFound(format!("Ítem {item_id}")))?;

    if !details.source.trim().is_empty() && !details.external_id.trim().is_empty() {
        add_external_id(conn, item_id, &details.source, &details.external_id, None)?;
    }
    for (s, e, u) in &details.extra_external_ids {
        add_external_id(conn, item_id, s, e, u.as_deref())?;
    }

    let new_title = if overwrite_title && !existing.title_locked {
        details
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&existing.title)
    } else {
        &existing.title
    };

    conn.execute(
        r#"UPDATE media_items SET
            title = ?1,
            original_title = COALESCE(NULLIF(original_title, ''), ?2),
            language = COALESCE(NULLIF(language, ''), ?3),
            year = COALESCE(year, ?4),
            creator = COALESCE(NULLIF(creator, ''), ?5),
            overview = CASE WHEN TRIM(overview) = '' THEN COALESCE(?6, overview) ELSE overview END,
            "cast" = COALESCE(NULLIF("cast", ''), ?7),
            cover_url = COALESCE(NULLIF(cover_url, ''), ?8),
            runtime_minutes = COALESCE(runtime_minutes, ?9),
            page_count = COALESCE(page_count, ?10),
            isbn = COALESCE(NULLIF(isbn, ''), ?11),
            publisher = COALESCE(NULLIF(publisher, ''), ?12),
            volumes_total = COALESCE(volumes_total, ?13),
            progress_total = COALESCE(progress_total, ?14),
            progress_unit = COALESCE(NULLIF(progress_unit, ''), ?15),
            hltb_main = COALESCE(hltb_main, ?16),
            hltb_extra = COALESCE(hltb_extra, ?17),
            hltb_100 = COALESCE(hltb_100, ?18),
            public_rating = COALESCE(?19, public_rating),
            airing_status = COALESCE(?20, airing_status),
            release_date = COALESCE(release_date, ?21),
            saga = COALESCE(NULLIF(saga, ''), ?22),
            tmdb_collection_id = COALESCE(tmdb_collection_id, ?23),
            updated_at = datetime('now')
         WHERE id = ?24 AND usuario_id = ?25"#,
        params![
            new_title,
            details.original_title,
            details.language,
            details.year,
            details.creator,
            details.overview,
            details.cast,
            details.cover_url,
            details.runtime_minutes,
            details.page_count,
            details.isbn,
            details.publisher,
            details.volumes_total,
            details.progress_total,
            details.progress_unit,
            details.hltb_main,
            details.hltb_extra,
            details.hltb_100,
            details.public_rating,
            details.airing_status,
            details.release_date,
            details.saga,
            details.tmdb_collection_id,
            item_id,
            usuario_id,
        ],
    )?;

    if !details.generos.is_empty() && existing.generos.is_empty() {
        set_item_generos(conn, item_id, &details.generos)?;
    }
    if !details.episodes.is_empty() {
        upsert_episodes(conn, item_id, &details.episodes)?;
    }

    get_item_by_id(conn, usuario_id, item_id)?
        .ok_or_else(|| McError::Internal("Error recargando ítem enriquecido".into()))
}

// ---------- Géneros y Etiquetas ----------

pub fn get_item_generos(conn: &Connection, item_id: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT g.nombre FROM generos g
         JOIN media_item_generos mig ON mig.genero_id = g.id
         WHERE mig.media_item_id = ?1 ORDER BY g.nombre ASC",
    )?;
    let rows = stmt.query_map(params![item_id], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn set_item_generos(conn: &Connection, item_id: i64, generos: &[String]) -> Result<()> {
    conn.execute(
        "DELETE FROM media_item_generos WHERE media_item_id = ?1",
        params![item_id],
    )?;
    for g in generos {
        let name = g.trim();
        if name.is_empty() {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO generos (nombre) VALUES (?1)",
            params![name],
        )?;
        let gid: i64 = conn.query_row(
            "SELECT id FROM generos WHERE nombre = ?1",
            params![name],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO media_item_generos (media_item_id, genero_id) VALUES (?1, ?2)",
            params![item_id, gid],
        )?;
    }
    Ok(())
}

pub fn list_generos(conn: &Connection) -> Result<Vec<Genero>> {
    let mut stmt = conn.prepare("SELECT id, nombre FROM generos ORDER BY nombre ASC")?;
    let rows = stmt.query_map([], |r| {
        Ok(Genero {
            id: r.get(0)?,
            nombre: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn get_item_tags(conn: &Connection, item_id: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT t.name FROM tags t
         JOIN media_item_tags mit ON mit.tag_id = t.id
         WHERE mit.media_item_id = ?1 ORDER BY t.name ASC",
    )?;
    let rows = stmt.query_map(params![item_id], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn set_item_tags(conn: &Connection, item_id: i64, tags: &[String]) -> Result<()> {
    conn.execute(
        "DELETE FROM media_item_tags WHERE media_item_id = ?1",
        params![item_id],
    )?;
    for t in tags {
        let name = t.trim().to_lowercase();
        if name.is_empty() {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO tags (name) VALUES (?1)",
            params![name],
        )?;
        let tid: i64 =
            conn.query_row("SELECT id FROM tags WHERE name = ?1", params![name], |r| {
                r.get(0)
            })?;
        conn.execute(
            "INSERT OR IGNORE INTO media_item_tags (media_item_id, tag_id) VALUES (?1, ?2)",
            params![item_id, tid],
        )?;
    }
    Ok(())
}

pub fn list_tags(conn: &Connection) -> Result<Vec<Tag>> {
    let mut stmt = conn.prepare("SELECT id, name FROM tags ORDER BY name ASC")?;
    let rows = stmt.query_map([], |r| {
        Ok(Tag {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

// ---------- Episodios y estadísticas ----------

pub fn upsert_episodes(conn: &Connection, item_id: i64, episodes: &[EpisodeData]) -> Result<usize> {
    let mut count = 0usize;
    for ep in episodes {
        conn.execute(
            "INSERT INTO episodes (item_id, season_number, episode_number, name, overview, air_date, runtime_minutes, audio_url, watched, notified, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, '')
             ON CONFLICT(item_id, season_number, episode_number) DO UPDATE SET
               name = COALESCE(excluded.name, episodes.name),
               overview = CASE WHEN TRIM(excluded.overview) != '' THEN excluded.overview ELSE episodes.overview END,
               air_date = COALESCE(excluded.air_date, episodes.air_date),
               runtime_minutes = COALESCE(excluded.runtime_minutes, episodes.runtime_minutes),
               audio_url = COALESCE(excluded.audio_url, episodes.audio_url)",
            params![
                item_id,
                ep.season_number,
                ep.episode_number,
                ep.name,
                ep.overview,
                ep.air_date,
                ep.runtime_minutes,
                ep.audio_url,
            ],
        )?;
        count += 1;
    }
    Ok(count)
}

pub fn list_episodes(conn: &Connection, item_id: i64) -> Result<Vec<Episode>> {
    let mut stmt = conn.prepare(
        "SELECT id, item_id, season_number, episode_number, name, overview, air_date,
                runtime_minutes, watched, watched_at, notified, rating_100, notes, audio_url
         FROM episodes WHERE item_id = ?1
         ORDER BY season_number ASC, episode_number ASC",
    )?;
    let rows = stmt.query_map(params![item_id], |r| {
        Ok(Episode {
            id: r.get(0)?,
            item_id: r.get(1)?,
            season_number: r.get(2)?,
            episode_number: r.get(3)?,
            name: r.get(4)?,
            overview: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            air_date: r.get(6)?,
            runtime_minutes: r.get(7)?,
            watched: r.get::<_, i64>(8).unwrap_or(0) != 0,
            watched_at: r.get(9)?,
            notified: r.get::<_, i64>(10).unwrap_or(0) != 0,
            rating_100: r.get(11)?,
            notes: r.get::<_, Option<String>>(12)?.unwrap_or_default(),
            audio_url: r.get(13)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Calcula `episode_stats` excluyendo `season_number == 0` salvo `include_specials == true`.
pub fn compute_episode_stats(
    conn: &Connection,
    item_id: i64,
    include_specials: bool,
) -> Result<EpisodeStats> {
    let today: NaiveDate = Utc::now().date_naive();
    let eps = list_episodes(conn, item_id)?;
    let mut stats = EpisodeStats::default();
    for ep in eps {
        if !include_specials && ep.season_number == 0 {
            continue;
        }
        stats.total += 1;
        let is_aired = ep.is_aired(today);
        if is_aired {
            stats.aired += 1;
        } else {
            stats.upcoming += 1;
        }
        if ep.watched {
            stats.watched += 1;
            if is_aired {
                stats.aired_watched += 1;
            }
        } else {
            if stats.next_episode_id.is_none() {
                stats.next_episode_id = Some(ep.id);
                stats.next_episode_label =
                    Some(format!("T{}E{}", ep.season_number, ep.episode_number));
                stats.next_episode_air_date = ep.air_date.clone();
            }
            if is_aired {
                stats.remaining_minutes += ep.runtime_minutes.unwrap_or(45);
            }
        }
    }
    Ok(stats)
}

/// Marca un episodio como visto/no visto y actualiza automáticamente el estado de la serie:
/// si todos los emitidos están vistos y `airing_status` es `airing`/`renewed` -> `al_dia`.
pub fn toggle_episode_watched(
    conn: &Connection,
    usuario_id: i64,
    episode_id: i64,
    watched: bool,
) -> Result<EpisodeStats> {
    let (item_id, include_specials, airing_status): (i64, bool, Option<String>) = conn.query_row(
        "SELECT e.item_id, m.include_specials, m.airing_status
         FROM episodes e
         JOIN media_items m ON m.id = e.item_id
         WHERE e.id = ?1 AND m.usuario_id = ?2",
        params![episode_id, usuario_id],
        |r| Ok((r.get(0)?, r.get::<_, i64>(1).unwrap_or(0) != 0, r.get(2)?)),
    )?;

    let watched_at = if watched {
        Some(Utc::now().format("%Y-%m-%d").to_string())
    } else {
        None
    };
    conn.execute(
        "UPDATE episodes SET watched = ?1, watched_at = ?2 WHERE id = ?3",
        params![if watched { 1 } else { 0 }, watched_at, episode_id],
    )?;

    let stats = compute_episode_stats(conn, item_id, include_specials)?;
    let still_airing = matches!(
        airing_status
            .as_deref()
            .map(|s| s.to_lowercase())
            .as_deref(),
        Some("airing") | Some("renewed") | Some("returning series") | Some("releasing")
    );
    let new_status = if stats.aired > 0 && stats.aired_watched >= stats.aired {
        if still_airing || stats.upcoming > 0 {
            Some(MediaStatus::AlDia)
        } else {
            Some(MediaStatus::Completado)
        }
    } else if stats.watched > 0 {
        Some(MediaStatus::EnProgreso)
    } else {
        None
    };
    if let Some(st) = new_status {
        conn.execute(
            "UPDATE media_items SET status = ?1, updated_at = datetime('now') WHERE id = ?2 AND usuario_id = ?3",
            params![st.as_str(), item_id, usuario_id],
        )?;
    }
    Ok(stats)
}

// ---------- Consumos, SeasonMeta, Citas, Sesiones, Objetivos ----------

pub fn add_consumo(
    conn: &Connection,
    media_item_id: i64,
    started_at: Option<&str>,
    completed_at: Option<&str>,
    rating_100: Option<i64>,
    review: &str,
    format: Option<&str>,
) -> Result<Consumo> {
    let next_pass: i64 = conn.query_row(
        "SELECT COALESCE(MAX(pass_number), 0) + 1 FROM consumos WHERE media_item_id = ?1",
        params![media_item_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO consumos (media_item_id, pass_number, started_at, completed_at, rating_100, review, format)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![media_item_id, next_pass, started_at, completed_at, rating_100, review, format],
    )?;
    let id = conn.last_insert_rowid();
    Ok(Consumo {
        id,
        media_item_id,
        pass_number: next_pass,
        started_at: started_at.map(String::from),
        completed_at: completed_at.map(String::from),
        rating_100,
        review: review.to_string(),
        format: format.map(String::from),
    })
}

pub fn list_consumos(conn: &Connection, media_item_id: i64) -> Result<Vec<Consumo>> {
    let mut stmt = conn.prepare(
        "SELECT id, media_item_id, pass_number, started_at, completed_at, rating_100, review, format
         FROM consumos WHERE media_item_id = ?1 ORDER BY pass_number ASC",
    )?;
    let rows = stmt.query_map(params![media_item_id], |r| {
        Ok(Consumo {
            id: r.get(0)?,
            media_item_id: r.get(1)?,
            pass_number: r.get(2)?,
            started_at: r.get(3)?,
            completed_at: r.get(4)?,
            rating_100: r.get(5)?,
            review: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
            format: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn upsert_season_meta(
    conn: &Connection,
    media_item_id: i64,
    season_number: i64,
    rating_100: Option<i64>,
    review: &str,
    poster_url: Option<&str>,
    completed_at: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO season_meta (media_item_id, season_number, rating_100, review, poster_url, completed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(media_item_id, season_number) DO UPDATE SET
           rating_100 = excluded.rating_100,
           review = excluded.review,
           poster_url = COALESCE(excluded.poster_url, season_meta.poster_url),
           completed_at = COALESCE(excluded.completed_at, season_meta.completed_at)",
        params![media_item_id, season_number, rating_100, review, poster_url, completed_at],
    )?;
    Ok(())
}

pub fn list_season_meta(conn: &Connection, media_item_id: i64) -> Result<Vec<SeasonMeta>> {
    let mut stmt = conn.prepare(
        "SELECT id, media_item_id, season_number, rating_100, review, poster_url, completed_at
         FROM season_meta WHERE media_item_id = ?1 ORDER BY season_number ASC",
    )?;
    let rows = stmt.query_map(params![media_item_id], |r| {
        Ok(SeasonMeta {
            id: r.get(0)?,
            media_item_id: r.get(1)?,
            season_number: r.get(2)?,
            rating_100: r.get(3)?,
            review: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            poster_url: r.get(5)?,
            completed_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn add_book_quote(
    conn: &Connection,
    media_item_id: i64,
    page: Option<i64>,
    chapter: Option<&str>,
    quote_text: &str,
    note: &str,
) -> Result<BookQuote> {
    conn.execute(
        "INSERT INTO book_quotes (media_item_id, page, chapter, quote_text, note, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))",
        params![media_item_id, page, chapter, quote_text, note],
    )?;
    let id = conn.last_insert_rowid();
    Ok(BookQuote {
        id,
        media_item_id,
        page,
        chapter: chapter.map(String::from),
        quote_text: quote_text.to_string(),
        note: note.to_string(),
        created_at: Utc::now().to_rfc3339(),
    })
}

pub fn list_book_quotes(conn: &Connection, media_item_id: i64) -> Result<Vec<BookQuote>> {
    let mut stmt = conn.prepare(
        "SELECT id, media_item_id, page, chapter, quote_text, note, created_at
         FROM book_quotes WHERE media_item_id = ?1 ORDER BY COALESCE(page, 0) ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![media_item_id], |r| {
        Ok(BookQuote {
            id: r.get(0)?,
            media_item_id: r.get(1)?,
            page: r.get(2)?,
            chapter: r.get(3)?,
            quote_text: r.get(4)?,
            note: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            created_at: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn add_reading_session(
    conn: &Connection,
    media_item_id: i64,
    session_date: &str,
    pages_read: Option<i64>,
    minutes: Option<i64>,
    note: &str,
) -> Result<ReadingSession> {
    conn.execute(
        "INSERT INTO reading_sessions (media_item_id, session_date, pages_read, minutes, note, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))",
        params![media_item_id, session_date, pages_read, minutes, note],
    )?;
    let id = conn.last_insert_rowid();
    Ok(ReadingSession {
        id,
        media_item_id,
        session_date: session_date.to_string(),
        pages_read,
        minutes,
        note: note.to_string(),
        created_at: Utc::now().to_rfc3339(),
    })
}

pub fn upsert_annual_goal(
    conn: &Connection,
    usuario_id: i64,
    year: i64,
    media_type: &str,
    target_count: i64,
) -> Result<AnnualGoal> {
    conn.execute(
        "INSERT INTO annual_goals (usuario_id, year, media_type, target_count)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(usuario_id, year, media_type) DO UPDATE SET target_count = excluded.target_count",
        params![usuario_id, year, media_type, target_count.max(0)],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM annual_goals WHERE usuario_id = ?1 AND year = ?2 AND media_type = ?3",
        params![usuario_id, year, media_type],
        |r| r.get(0),
    )?;
    Ok(AnnualGoal {
        id,
        usuario_id,
        year,
        media_type: media_type.to_string(),
        target_count: target_count.max(0),
    })
}

pub fn list_annual_goals(conn: &Connection, usuario_id: i64, year: i64) -> Result<Vec<AnnualGoal>> {
    let mut stmt = conn.prepare(
        "SELECT id, usuario_id, year, media_type, target_count
         FROM annual_goals WHERE usuario_id = ?1 AND year = ?2 ORDER BY media_type ASC",
    )?;
    let rows = stmt.query_map(params![usuario_id, year], |r| {
        Ok(AnnualGoal {
            id: r.get(0)?,
            usuario_id: r.get(1)?,
            year: r.get(2)?,
            media_type: r.get(3)?,
            target_count: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

// ---------- Listas y casa ----------

pub fn create_lista(
    conn: &Connection,
    usuario_id: i64,
    name: &str,
    description: &str,
    is_ranked: bool,
    is_shared_house: bool,
    smart_filter_json: Option<&str>,
) -> Result<Lista> {
    conn.execute(
        "INSERT INTO listas (usuario_id, name, description, is_ranked, is_shared_house, smart_filter_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))",
        params![
            usuario_id,
            name.trim(),
            description,
            if is_ranked { 1 } else { 0 },
            if is_shared_house { 1 } else { 0 },
            smart_filter_json
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(Lista {
        id,
        usuario_id,
        name: name.trim().to_string(),
        description: description.to_string(),
        filtro_estado: None,
        is_ranked,
        smart_filter_json: smart_filter_json.map(String::from),
        is_shared_house,
        created_at: Utc::now().to_rfc3339(),
        item_count: 0,
    })
}

pub fn list_listas(conn: &Connection, usuario_id: i64) -> Result<Vec<Lista>> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.usuario_id, l.name, l.description, l.filtro_estado, l.is_ranked,
                l.smart_filter_json, l.is_shared_house, l.created_at,
                (SELECT COUNT(*) FROM list_items li WHERE li.list_id = l.id) AS item_count
         FROM listas l
         WHERE l.usuario_id = ?1
            OR l.is_shared_house = 1
            OR EXISTS (SELECT 1 FROM list_members lm WHERE lm.list_id = l.id AND lm.usuario_id = ?1)
         ORDER BY l.name ASC",
    )?;
    let rows = stmt.query_map(params![usuario_id], |r| {
        Ok(Lista {
            id: r.get(0)?,
            usuario_id: r.get(1)?,
            name: r.get(2)?,
            description: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            filtro_estado: r.get(4)?,
            is_ranked: r.get::<_, i64>(5).unwrap_or(0) != 0,
            smart_filter_json: r.get(6)?,
            is_shared_house: r.get::<_, i64>(7).unwrap_or(0) != 0,
            created_at: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
            item_count: r.get(9).unwrap_or(0),
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn add_item_to_lista(
    conn: &Connection,
    list_id: i64,
    media_item_id: i64,
    entry_note: &str,
) -> Result<()> {
    let next_pos: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM list_items WHERE list_id = ?1",
        params![list_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO list_items (list_id, media_item_id, position, entry_note)
         VALUES (?1, ?2, ?3, ?4)",
        params![list_id, media_item_id, next_pos, entry_note],
    )?;
    Ok(())
}

/// Marca una obra (por título + tipo) como vista/completada para todos los miembros de la casa indicados.
pub fn mark_watched_together(
    conn: &Connection,
    user_ids: &[i64],
    title: &str,
    media_type: MediaType,
) -> Result<usize> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let mut updated = 0usize;
    for uid in user_ids {
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM media_items WHERE usuario_id = ?1 AND media_type = ?2 AND LOWER(title) = LOWER(?3) LIMIT 1",
                params![uid, media_type.as_str(), title.trim()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            conn.execute(
                "UPDATE media_items SET status = 'completado', completed_at = COALESCE(completed_at, ?1), updated_at = datetime('now') WHERE id = ?2",
                params![today, id],
            )?;
            updated += 1;
        }
    }
    Ok(updated)
}

pub fn create_house_recommendation(
    conn: &Connection,
    from_usuario_id: i64,
    to_usuario_id: i64,
    media_item_id: Option<i64>,
    title: &str,
    media_type: MediaType,
    message: &str,
) -> Result<HouseRecommendation> {
    conn.execute(
        "INSERT INTO house_recommendations (from_usuario_id, to_usuario_id, media_item_id, title, media_type, message, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pendiente', datetime('now'))",
        params![from_usuario_id, to_usuario_id, media_item_id, title, media_type.as_str(), message],
    )?;
    let id = conn.last_insert_rowid();
    Ok(HouseRecommendation {
        id,
        from_usuario_id,
        to_usuario_id,
        media_item_id,
        title: title.to_string(),
        media_type,
        external_source: None,
        external_id: None,
        message: message.to_string(),
        status: "pendiente".to_string(),
        created_at: Utc::now().to_rfc3339(),
    })
}

// ---------- Undo actions ----------

pub fn push_undo_action(
    conn: &Connection,
    usuario_id: i64,
    action_type: &str,
    label: &str,
    payload: &serde_json::Value,
) -> Result<i64> {
    let payload_json = serde_json::to_string(payload)?;
    conn.execute(
        "INSERT INTO undo_actions (usuario_id, action_type, label, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, datetime('now'))",
        params![usuario_id, action_type, label, payload_json],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn pop_undo_action(
    conn: &Connection,
    usuario_id: i64,
    action_id: Option<i64>,
) -> Result<Option<UndoAction>> {
    let row = match action_id {
        Some(id) => conn
            .query_row(
                "SELECT id, usuario_id, action_type, label, payload_json, created_at
                 FROM undo_actions WHERE id = ?1 AND usuario_id = ?2",
                params![id, usuario_id],
                |r| {
                    Ok(UndoAction {
                        id: r.get(0)?,
                        usuario_id: r.get(1)?,
                        action_type: r.get(2)?,
                        label: r.get(3)?,
                        payload_json: r.get(4)?,
                        created_at: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    })
                },
            )
            .optional()?,
        None => conn
            .query_row(
                "SELECT id, usuario_id, action_type, label, payload_json, created_at
                 FROM undo_actions WHERE usuario_id = ?1 ORDER BY id DESC LIMIT 1",
                params![usuario_id],
                |r| {
                    Ok(UndoAction {
                        id: r.get(0)?,
                        usuario_id: r.get(1)?,
                        action_type: r.get(2)?,
                        label: r.get(3)?,
                        payload_json: r.get(4)?,
                        created_at: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    })
                },
            )
            .optional()?,
    };
    if let Some(ref act) = row {
        conn.execute("DELETE FROM undo_actions WHERE id = ?1", params![act.id])?;
    }
    Ok(row)
}

// ---------- Búsqueda y filtros avanzados ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogQuery {
    pub q: Option<String>,
    pub media_types: Vec<MediaType>,
    pub include_statuses: Vec<MediaStatus>,
    pub exclude_statuses: Vec<MediaStatus>,
    pub generos: Vec<String>,
    pub tags: Vec<String>,
    pub plataforma: Option<String>,
    pub year_from: Option<i64>,
    pub year_to: Option<i64>,
    pub min_rating_100: Option<i64>,
    pub favorites_only: bool,
    pub priority: Option<Priority>,
    pub max_duration_minutes: Option<i64>,
    pub language: Option<String>,
    pub sort_by: Option<String>,
    pub sort_desc: bool,
    pub page: usize,
    pub per_page: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogPage {
    pub items: Vec<MediaItem>,
    pub total: i64,
    pub page: usize,
    pub per_page: usize,
}

pub fn query_catalog(conn: &Connection, usuario_id: i64, cq: &CatalogQuery) -> Result<CatalogPage> {
    let mut clauses = vec!["m.usuario_id = ?".to_string()];
    let mut vals: Vec<SqlValue> = vec![SqlValue::Integer(usuario_id)];

    if let Some(q) = cq.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let like = format!("%{q}%");
        clauses.push("(m.title LIKE ? OR COALESCE(m.original_title,'') LIKE ? OR COALESCE(m.creator,'') LIKE ? OR COALESCE(m.saga,'') LIKE ?)".to_string());
        for _ in 0..4 {
            vals.push(SqlValue::Text(like.clone()));
        }
    }
    if !cq.media_types.is_empty() {
        let qs = vec!["?"; cq.media_types.len()].join(",");
        clauses.push(format!("m.media_type IN ({qs})"));
        for mt in &cq.media_types {
            vals.push(SqlValue::Text(mt.as_str().to_string()));
        }
    }
    if !cq.include_statuses.is_empty() {
        let qs = vec!["?"; cq.include_statuses.len()].join(",");
        clauses.push(format!("m.status IN ({qs})"));
        for st in &cq.include_statuses {
            vals.push(SqlValue::Text(st.as_str().to_string()));
        }
    }
    if !cq.exclude_statuses.is_empty() {
        let qs = vec!["?"; cq.exclude_statuses.len()].join(",");
        clauses.push(format!("m.status NOT IN ({qs})"));
        for st in &cq.exclude_statuses {
            vals.push(SqlValue::Text(st.as_str().to_string()));
        }
    }
    for g in &cq.generos {
        clauses.push("EXISTS (SELECT 1 FROM media_item_generos mig JOIN generos ge ON ge.id = mig.genero_id WHERE mig.media_item_id = m.id AND LOWER(ge.nombre) = LOWER(?))".to_string());
        vals.push(SqlValue::Text(g.clone()));
    }
    for t in &cq.tags {
        clauses.push("EXISTS (SELECT 1 FROM media_item_tags mit JOIN tags tg ON tg.id = mit.tag_id WHERE mit.media_item_id = m.id AND LOWER(tg.name) = LOWER(?))".to_string());
        vals.push(SqlValue::Text(t.clone()));
    }
    if let Some(pl) = cq.plataforma.as_deref().filter(|s| !s.trim().is_empty()) {
        clauses.push("(LOWER(COALESCE(m.plataforma,'')) = LOWER(?) OR LOWER(COALESCE(m.storefront,'')) = LOWER(?))".to_string());
        vals.push(SqlValue::Text(pl.to_string()));
        vals.push(SqlValue::Text(pl.to_string()));
    }
    if let Some(yf) = cq.year_from {
        clauses.push("m.year >= ?".to_string());
        vals.push(SqlValue::Integer(yf));
    }
    if let Some(yt) = cq.year_to {
        clauses.push("m.year <= ?".to_string());
        vals.push(SqlValue::Integer(yt));
    }
    if let Some(mr) = cq.min_rating_100 {
        clauses.push("COALESCE(m.rating_100, 0) >= ?".to_string());
        vals.push(SqlValue::Integer(mr));
    }
    if cq.favorites_only {
        clauses.push("m.is_favorite = 1".to_string());
    }
    if let Some(pr) = cq.priority {
        clauses.push("m.priority = ?".to_string());
        vals.push(SqlValue::Text(pr.as_str().to_string()));
    }
    if let Some(max_d) = cq.max_duration_minutes {
        clauses.push("COALESCE(m.runtime_minutes, m.audiobook_minutes, CAST(COALESCE(m.hltb_main,0)*60 AS INTEGER)) <= ?".to_string());
        vals.push(SqlValue::Integer(max_d));
    }
    if let Some(lang) = cq.language.as_deref().filter(|s| !s.trim().is_empty()) {
        clauses.push("LOWER(COALESCE(m.language,'')) = LOWER(?)".to_string());
        vals.push(SqlValue::Text(lang.to_string()));
    }

    let where_sql = clauses.join(" AND ");
    let count_sql = format!("SELECT COUNT(*) FROM media_items m WHERE {where_sql}");
    let total: i64 = conn.query_row(&count_sql, rusqlite::params_from_iter(vals.iter()), |r| {
        r.get(0)
    })?;

    let order_col = match cq.sort_by.as_deref() {
        Some("title") => "LOWER(m.title)",
        Some("year") => "COALESCE(m.year, 0)",
        Some("rating") | Some("rating_100") => "COALESCE(m.rating_100, -1)",
        Some("public_rating") => "COALESCE(m.public_rating, -1)",
        Some("completed_at") => "COALESCE(m.completed_at, '')",
        Some("created_at") => "m.created_at",
        Some("duration") => "COALESCE(m.runtime_minutes, m.page_count, 0)",
        _ => "m.updated_at",
    };
    let dir = if cq.sort_desc { "DESC" } else { "ASC" };
    let per_page = cq.per_page.clamp(1, 200);
    let page = cq.page.max(1);
    let offset = (page - 1) * per_page;

    let sql = format!(
        "SELECT {ITEM_SELECT_COLS} FROM media_items m WHERE {where_sql} ORDER BY {order_col} {dir}, m.id DESC LIMIT {per_page} OFFSET {offset}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(vals.iter()), row_to_item)?;
    let mut items = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    for it in &mut items {
        let _ = hydrate_item(conn, it);
    }
    Ok(CatalogPage {
        items,
        total,
        page,
        per_page,
    })
}

pub fn sagas_summary(conn: &Connection, usuario_id: i64) -> Result<Vec<(String, i64, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT saga, COUNT(*) AS total,
                SUM(CASE WHEN status = 'completado' THEN 1 ELSE 0 END) AS done
         FROM media_items
         WHERE usuario_id = ?1 AND saga IS NOT NULL AND TRIM(saga) != ''
         GROUP BY saga
         ORDER BY total DESC, saga ASC",
    )?;
    let rows = stmt.query_map(params![usuario_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn person_profile(conn: &Connection, usuario_id: i64, name: &str) -> Result<Vec<MediaItem>> {
    let like = format!("%{}%", name.trim());
    let mut stmt = conn.prepare(&format!(
        "SELECT {ITEM_SELECT_COLS} FROM media_items m
         WHERE m.usuario_id = ?1 AND (LOWER(COALESCE(m.creator,'')) LIKE LOWER(?2) OR LOWER(COALESCE(m.\"cast\",'')) LIKE LOWER(?2))
         ORDER BY COALESCE(m.year, 0) DESC, LOWER(m.title) ASC"
    ))?;
    let rows = stmt.query_map(params![usuario_id, like], row_to_item)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn count_by_status(conn: &Connection, usuario_id: i64) -> Result<HashMap<String, i64>> {
    count_by_status_for_types(conn, usuario_id, MediaType::ALL)
}

pub fn count_by_status_for_types(
    conn: &Connection,
    usuario_id: i64,
    media_types: &[MediaType],
) -> Result<HashMap<String, i64>> {
    let mut map = HashMap::new();
    if media_types.is_empty() || media_types.len() == MediaType::ALL.len() {
        let mut stmt = conn.prepare(
            "SELECT status, COUNT(*) FROM media_items WHERE usuario_id = ?1 GROUP BY status",
        )?;
        let rows = stmt.query_map(params![usuario_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        return Ok(map);
    }
    let placeholders: Vec<String> = (0..media_types.len())
        .map(|i| format!("?{}", i + 2))
        .collect();
    let sql = format!(
        "SELECT status, COUNT(*) FROM media_items WHERE usuario_id = ?1 AND media_type IN ({}) GROUP BY status",
        placeholders.join(",")
    );
    let mut bind_vals: Vec<SqlValue> = Vec::with_capacity(1 + media_types.len());
    bind_vals.push(SqlValue::Integer(usuario_id));
    for mt in media_types {
        bind_vals.push(SqlValue::Text(mt.as_str().to_string()));
    }
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(bind_vals), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    for r in rows {
        let (k, v) = r?;
        map.insert(k, v);
    }
    Ok(map)
}

pub fn count_by_media_type(conn: &Connection, usuario_id: i64) -> Result<HashMap<String, i64>> {
    let mut stmt = conn.prepare(
        "SELECT media_type, COUNT(*) FROM media_items WHERE usuario_id = ?1 GROUP BY media_type",
    )?;
    let rows = stmt.query_map(params![usuario_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut map = HashMap::new();
    for r in rows {
        let (k, v) = r?;
        map.insert(k, v);
    }
    Ok(map)
}
