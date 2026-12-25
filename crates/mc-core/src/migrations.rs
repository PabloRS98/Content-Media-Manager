use crate::error::{McError, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    let exists: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
            params![table],
            |r| r.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
    let mut cols = HashSet::new();
    for r in rows {
        cols.insert(r?);
    }
    Ok(cols)
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    col: &str,
    ddl_type: &str,
) -> Result<bool> {
    let cols = table_columns(conn, table)?;
    if cols.contains(col) {
        return Ok(false);
    }
    conn.execute_batch(&format!(
        "ALTER TABLE \"{table}\" ADD COLUMN \"{col}\" {ddl_type};"
    ))?;
    Ok(true)
}

pub fn check_integrity(conn: &Connection) -> Result<String> {
    let res: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(res)
}

/// Hace un backup online consistente con `rusqlite::backup::Backup`, verifica
/// integridad, aplica permisos 0600 en Unix y renombra atómicamente desde `.tmp`.
pub fn backup_connection_to(conn: &Connection, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = dest.with_extension("db.tmp");
    if tmp_path.exists() {
        let _ = fs::remove_file(&tmp_path);
    }
    {
        let mut dst_conn = Connection::open(&tmp_path)?;
        {
            let backup = rusqlite::backup::Backup::new(conn, &mut dst_conn)?;
            backup.run_to_completion(64, Duration::from_millis(10), None)?;
        }
        let ic = check_integrity(&dst_conn)?;
        if ic != "ok" {
            let _ = fs::remove_file(&tmp_path);
            return Err(McError::Internal(format!(
                "Backup integrity_check falló: {ic}"
            )));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    fs::rename(&tmp_path, dest)?;
    Ok(())
}

/// Backup diario rotativo manteniendo los últimos `keep` archivos `media-YYYY-MM-DD.db`.
pub fn backup_database(
    conn: &Connection,
    backups_dir: &Path,
    keep: usize,
) -> Result<std::path::PathBuf> {
    fs::create_dir_all(backups_dir)?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let dest = backups_dir.join(format!("media-{today}.db"));
    backup_connection_to(conn, &dest)?;

    if keep > 0 {
        let mut entries: Vec<std::path::PathBuf> = fs::read_dir(backups_dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("media-") && n.ends_with(".db") && !n.contains("pre-v2"))
                    .unwrap_or(false)
            })
            .collect();
        entries.sort();
        while entries.len() > keep {
            let oldest = entries.remove(0);
            let _ = fs::remove_file(oldest);
        }
    }
    Ok(dest)
}

fn create_base_v1_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS app_meta (
            clave VARCHAR(50) NOT NULL PRIMARY KEY,
            valor VARCHAR(255)
        );

        CREATE TABLE IF NOT EXISTS usuarios (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            nombre VARCHAR(60) NOT NULL UNIQUE,
            password_hash VARCHAR(255),
            sesion_version INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS generos (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            nombre VARCHAR(80) NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS tags (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            name VARCHAR(50) NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS media_items (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_type VARCHAR(20) NOT NULL,
            title VARCHAR(255) NOT NULL,
            external_id VARCHAR(60),
            external_source VARCHAR(30),
            cover_url VARCHAR(500),
            year INTEGER,
            creator VARCHAR(255),
            overview TEXT NOT NULL DEFAULT '',
            "cast" TEXT,
            status VARCHAR(20) NOT NULL DEFAULT 'pendiente',
            priority VARCHAR(10) NOT NULL DEFAULT 'media',
            rating INTEGER,
            notes TEXT NOT NULL DEFAULT '',
            progress_current FLOAT,
            progress_total FLOAT,
            progress_unit VARCHAR(30),
            runtime_minutes INTEGER,
            page_count INTEGER,
            hltb_hours FLOAT,
            completed_at DATE,
            saga VARCHAR(120),
            tmdb_collection_id INTEGER,
            release_date DATE,
            release_notified BOOLEAN NOT NULL DEFAULT 0,
            created_at DATETIME NOT NULL DEFAULT (datetime('now')),
            updated_at DATETIME NOT NULL DEFAULT (datetime('now')),
            usuario_id INTEGER NOT NULL DEFAULT 1 REFERENCES usuarios(id) ON DELETE CASCADE,
            plataforma VARCHAR(60),
            started_at DATE,
            cover_checked_at DATETIME
        );

        CREATE TABLE IF NOT EXISTS episodes (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            season_number INTEGER NOT NULL,
            episode_number INTEGER NOT NULL,
            name VARCHAR(255),
            overview TEXT NOT NULL DEFAULT '',
            air_date DATE,
            runtime_minutes INTEGER,
            watched BOOLEAN NOT NULL DEFAULT 0,
            watched_at DATE,
            notified BOOLEAN NOT NULL DEFAULT 0,
            UNIQUE(item_id, season_number, episode_number)
        );

        CREATE TABLE IF NOT EXISTS listas (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            name VARCHAR(100) NOT NULL,
            created_at DATETIME NOT NULL DEFAULT (datetime('now')),
            filtro_estado VARCHAR(20),
            usuario_id INTEGER NOT NULL DEFAULT 1 REFERENCES usuarios(id) ON DELETE CASCADE,
            UNIQUE(usuario_id, name)
        );

        CREATE TABLE IF NOT EXISTS list_items (
            list_id INTEGER NOT NULL REFERENCES listas(id) ON DELETE CASCADE,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            PRIMARY KEY (list_id, media_item_id)
        );

        CREATE TABLE IF NOT EXISTS media_item_generos (
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            genero_id INTEGER NOT NULL REFERENCES generos(id) ON DELETE CASCADE,
            PRIMARY KEY (media_item_id, genero_id)
        );

        CREATE TABLE IF NOT EXISTS media_item_tags (
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            PRIMARY KEY (media_item_id, tag_id)
        );
        "#,
    )?;
    Ok(())
}

fn create_v2_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS schema_v2_migrations (
            version VARCHAR(64) NOT NULL PRIMARY KEY,
            applied_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS external_ids (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            source VARCHAR(30) NOT NULL,
            external_id VARCHAR(120) NOT NULL,
            url VARCHAR(500),
            UNIQUE(media_item_id, source, external_id)
        );
        CREATE INDEX IF NOT EXISTS ix_external_ids_lookup ON external_ids(source, external_id);
        CREATE INDEX IF NOT EXISTS ix_external_ids_item ON external_ids(media_item_id);

        CREATE TABLE IF NOT EXISTS consumos (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            pass_number INTEGER NOT NULL DEFAULT 1,
            started_at DATE,
            completed_at DATE,
            rating_100 INTEGER,
            review TEXT NOT NULL DEFAULT '',
            format VARCHAR(30),
            UNIQUE(media_item_id, pass_number)
        );
        CREATE INDEX IF NOT EXISTS ix_consumos_item ON consumos(media_item_id);

        CREATE TABLE IF NOT EXISTS season_meta (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            season_number INTEGER NOT NULL,
            rating_100 INTEGER,
            review TEXT NOT NULL DEFAULT '',
            poster_url VARCHAR(500),
            completed_at DATE,
            UNIQUE(media_item_id, season_number)
        );
        CREATE INDEX IF NOT EXISTS ix_season_meta_item ON season_meta(media_item_id);

        CREATE TABLE IF NOT EXISTS book_quotes (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            page INTEGER,
            chapter VARCHAR(120),
            quote_text TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            created_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS ix_book_quotes_item ON book_quotes(media_item_id);

        CREATE TABLE IF NOT EXISTS reading_sessions (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            media_item_id INTEGER NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
            session_date DATE NOT NULL,
            pages_read INTEGER,
            minutes INTEGER,
            note TEXT NOT NULL DEFAULT '',
            created_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS ix_reading_sessions_item ON reading_sessions(media_item_id);
        CREATE INDEX IF NOT EXISTS ix_reading_sessions_date ON reading_sessions(session_date);

        CREATE TABLE IF NOT EXISTS annual_goals (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
            year INTEGER NOT NULL,
            media_type VARCHAR(20) NOT NULL,
            target_count INTEGER NOT NULL,
            UNIQUE(usuario_id, year, media_type)
        );

        CREATE TABLE IF NOT EXISTS list_members (
            list_id INTEGER NOT NULL REFERENCES listas(id) ON DELETE CASCADE,
            usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
            role VARCHAR(20) NOT NULL DEFAULT 'editor',
            PRIMARY KEY (list_id, usuario_id)
        );

        CREATE TABLE IF NOT EXISTS house_recommendations (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            from_usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
            to_usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
            media_item_id INTEGER REFERENCES media_items(id) ON DELETE SET NULL,
            title VARCHAR(255) NOT NULL,
            media_type VARCHAR(20) NOT NULL,
            external_source VARCHAR(30),
            external_id VARCHAR(120),
            message TEXT NOT NULL DEFAULT '',
            status VARCHAR(20) NOT NULL DEFAULT 'pendiente',
            created_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS ix_house_rec_to ON house_recommendations(to_usuario_id, status);

        CREATE TABLE IF NOT EXISTS settings_kv (
            key VARCHAR(100) NOT NULL PRIMARY KEY,
            value TEXT NOT NULL DEFAULT '',
            updated_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS undo_actions (
            id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
            usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
            action_type VARCHAR(50) NOT NULL,
            label VARCHAR(255) NOT NULL,
            payload_json TEXT NOT NULL,
            created_at DATETIME NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS ix_undo_actions_user ON undo_actions(usuario_id, id DESC);

        CREATE INDEX IF NOT EXISTS ix_episodes_item_id ON episodes(item_id);
        CREATE INDEX IF NOT EXISTS ix_episodes_air_date ON episodes(air_date);
        CREATE INDEX IF NOT EXISTS ix_media_items_usuario_tipo_estado ON media_items(usuario_id, media_type, status);
        CREATE INDEX IF NOT EXISTS ix_media_items_updated_at ON media_items(updated_at);
        CREATE INDEX IF NOT EXISTS ix_media_items_completed_at ON media_items(completed_at);
        CREATE INDEX IF NOT EXISTS ix_media_items_started_at ON media_items(started_at);
        CREATE INDEX IF NOT EXISTS ix_media_items_external_id ON media_items(external_id);
        CREATE INDEX IF NOT EXISTS ix_media_item_generos_genero_id ON media_item_generos(genero_id);
        CREATE INDEX IF NOT EXISTS ix_media_item_tags_tag_id ON media_item_tags(tag_id);
        CREATE INDEX IF NOT EXISTS ix_list_items_media_item_id ON list_items(media_item_id);
        "#,
    )?;
    Ok(())
}

fn add_v2_columns(conn: &Connection) -> Result<()> {
    // usuarios
    add_column_if_missing(
        conn,
        "usuarios",
        "sesion_version",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(
        conn,
        "usuarios",
        "idioma_preferido",
        "VARCHAR(10) NOT NULL DEFAULT 'es'",
    )?;
    add_column_if_missing(
        conn,
        "usuarios",
        "escala_nota",
        "VARCHAR(20) NOT NULL DEFAULT 'stars_5'",
    )?;
    add_column_if_missing(
        conn,
        "usuarios",
        "tema",
        "VARCHAR(30) NOT NULL DEFAULT 'vintage-dark'",
    )?;
    add_column_if_missing(
        conn,
        "usuarios",
        "compartir_actividad_casa",
        "BOOLEAN NOT NULL DEFAULT 1",
    )?;
    add_column_if_missing(
        conn,
        "usuarios",
        "anti_spoiler_episodios",
        "BOOLEAN NOT NULL DEFAULT 1",
    )?;
    add_column_if_missing(conn, "usuarios", "webhook_token", "VARCHAR(64)")?;
    add_column_if_missing(conn, "usuarios", "telegram_chat_id", "VARCHAR(64)")?;
    add_column_if_missing(conn, "usuarios", "enabled_media_types", "TEXT")?;
    add_column_if_missing(
        conn,
        "usuarios",
        "onboarding_done",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "usuarios", "category_colors", "TEXT")?;

    // media_items (incluyendo columnas que podrían faltar en v1.0.0)
    add_column_if_missing(
        conn,
        "media_items",
        "usuario_id",
        "INTEGER NOT NULL DEFAULT 1",
    )?;
    add_column_if_missing(conn, "media_items", "started_at", "DATE")?;
    add_column_if_missing(conn, "media_items", "plataforma", "VARCHAR(60)")?;
    add_column_if_missing(conn, "media_items", "saga", "VARCHAR(120)")?;
    add_column_if_missing(conn, "media_items", "tmdb_collection_id", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "release_date", "DATE")?;
    add_column_if_missing(
        conn,
        "media_items",
        "release_notified",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "runtime_minutes", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "page_count", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "hltb_hours", "FLOAT")?;
    add_column_if_missing(conn, "media_items", "cast", "TEXT")?;
    add_column_if_missing(
        conn,
        "media_items",
        "priority",
        "VARCHAR(10) NOT NULL DEFAULT 'media'",
    )?;
    add_column_if_missing(conn, "media_items", "cover_checked_at", "DATETIME")?;

    // columnas nuevas v2
    add_column_if_missing(conn, "media_items", "original_title", "VARCHAR(255)")?;
    add_column_if_missing(conn, "media_items", "language", "VARCHAR(20)")?;
    add_column_if_missing(
        conn,
        "media_items",
        "title_locked",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "rating_100", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "public_rating", "FLOAT")?;
    add_column_if_missing(
        conn,
        "media_items",
        "is_favorite",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "review", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(
        conn,
        "media_items",
        "has_spoilers",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "cover_local", "VARCHAR(255)")?;
    add_column_if_missing(conn, "media_items", "saga_order", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "airing_status", "VARCHAR(30)")?;
    add_column_if_missing(
        conn,
        "media_items",
        "include_specials",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "book_format", "VARCHAR(20)")?;
    add_column_if_missing(conn, "media_items", "audiobook_minutes", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "isbn", "VARCHAR(32)")?;
    add_column_if_missing(conn, "media_items", "publisher", "VARCHAR(120)")?;
    add_column_if_missing(conn, "media_items", "pace", "VARCHAR(30)")?;
    add_column_if_missing(conn, "media_items", "moods", "VARCHAR(255)")?;
    add_column_if_missing(conn, "media_items", "volumes_current", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "volumes_total", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "playtime_hours", "FLOAT")?;
    add_column_if_missing(conn, "media_items", "hltb_main", "FLOAT")?;
    add_column_if_missing(conn, "media_items", "hltb_extra", "FLOAT")?;
    add_column_if_missing(conn, "media_items", "hltb_100", "FLOAT")?;
    add_column_if_missing(conn, "media_items", "storefront", "VARCHAR(40)")?;
    add_column_if_missing(conn, "media_items", "achievements_unlocked", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "achievements_total", "INTEGER")?;
    add_column_if_missing(conn, "media_items", "exe_process_name", "VARCHAR(120)")?;
    add_column_if_missing(
        conn,
        "media_items",
        "is_single_episode",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "media_items", "parent_podcast_title", "VARCHAR(255)")?;

    // episodes
    add_column_if_missing(conn, "episodes", "rating_100", "INTEGER")?;
    add_column_if_missing(conn, "episodes", "notes", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "episodes", "audio_url", "VARCHAR(500)")?;
    add_column_if_missing(conn, "episodes", "notified", "BOOLEAN NOT NULL DEFAULT 0")?;

    // listas
    add_column_if_missing(conn, "listas", "description", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "listas", "is_ranked", "BOOLEAN NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "listas", "smart_filter_json", "TEXT")?;
    add_column_if_missing(
        conn,
        "listas",
        "is_shared_house",
        "BOOLEAN NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(conn, "listas", "filtro_estado", "VARCHAR(20)")?;
    add_column_if_missing(conn, "listas", "usuario_id", "INTEGER NOT NULL DEFAULT 1")?;

    // list_items
    add_column_if_missing(conn, "list_items", "position", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "list_items", "entry_note", "TEXT NOT NULL DEFAULT ''")?;

    Ok(())
}

fn run_backfills(conn: &Connection) -> Result<()> {
    // 1. Generar webhook_token hex de 32 chars para usuarios sin él
    let users_missing_token: Vec<i64> = {
        let mut stmt = conn.prepare(
            "SELECT id FROM usuarios WHERE webhook_token IS NULL OR TRIM(webhook_token) = ''",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for uid in users_missing_token {
        let token = Uuid::new_v4().simple().to_string();
        conn.execute(
            "UPDATE usuarios SET webhook_token = ?1 WHERE id = ?2",
            params![token, uid],
        )?;
    }

    // 2. rating_100 = rating * 10
    conn.execute(
        "UPDATE media_items SET rating_100 = rating * 10 WHERE rating IS NOT NULL AND rating_100 IS NULL",
        [],
    )?;

    // 3. Poblar external_ids desde media_items.(external_source, external_id)
    let items_ext: Vec<(i64, String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, external_source, external_id FROM media_items
             WHERE external_source IS NOT NULL AND TRIM(external_source) != ''
               AND external_id IS NOT NULL AND TRIM(external_id) != ''",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for (item_id, raw_src, raw_ext) in items_ext {
        let (src, ext) = normalize_external_pair(&raw_src, &raw_ext);
        conn.execute(
            "INSERT OR IGNORE INTO external_ids (media_item_id, source, external_id, url)
             VALUES (?1, ?2, ?3, NULL)",
            params![item_id, src, ext],
        )?;
    }

    // 4. Videojuegos: steam -> playtime_hours + storefront='Steam'; otros -> hltb_main
    conn.execute(
        "UPDATE media_items
         SET playtime_hours = COALESCE(playtime_hours, hltb_hours),
             storefront = COALESCE(storefront, 'Steam')
         WHERE media_type = 'videojuego'
           AND LOWER(COALESCE(external_source, '')) = 'steam'
           AND hltb_hours IS NOT NULL",
        [],
    )?;
    conn.execute(
        "UPDATE media_items
         SET hltb_main = COALESCE(hltb_main, hltb_hours)
         WHERE media_type = 'videojuego'
           AND LOWER(COALESCE(external_source, '')) != 'steam'
           AND hltb_hours IS NOT NULL",
        [],
    )?;

    // 5. Insertar pass_number = 1 en consumos para ítems con started_at o completed_at
    conn.execute(
        "INSERT OR IGNORE INTO consumos (media_item_id, pass_number, started_at, completed_at, rating_100, review, format)
         SELECT m.id, 1, m.started_at, m.completed_at, m.rating_100, COALESCE(m.review, ''), m.book_format
         FROM media_items m
         WHERE (m.started_at IS NOT NULL OR m.completed_at IS NOT NULL)
           AND NOT EXISTS (SELECT 1 FROM consumos c WHERE c.media_item_id = m.id)",
        [],
    )?;

    Ok(())
}

pub fn normalize_external_pair(source: &str, external_id: &str) -> (String, String) {
    let mut s = source.trim().to_lowercase();
    let mut e = external_id.trim().to_string();
    if let Some(rest) = e.strip_prefix("imdb:") {
        s = "imdb".to_string();
        e = rest.trim().to_string();
    } else if s == "imdb" && e.to_lowercase().starts_with("imdb:") {
        e = e[5..].trim().to_string();
    }
    (s, e)
}

/// Migra cualquier BD (vacía, v1.0.0 o v1.1.0) al esquema completo v2.0 de forma idempotente.
pub fn migrate(conn: &Connection, backups_dir: Option<&Path>) -> Result<()> {
    let has_media_items = table_exists(conn, "media_items")?;
    let has_v2_table = table_exists(conn, "schema_v2_migrations")?;

    // Backup automático pre-v2 si es una BD existente sin migrar
    if has_media_items && !has_v2_table {
        if let Some(dir) = backups_dir {
            let pre_v2 = dir.join("media-pre-v2.db");
            if !pre_v2.exists() {
                backup_connection_to(conn, &pre_v2)?;
            }
        }
    }

    create_base_v1_tables(conn)?;
    add_v2_columns(conn)?;
    create_v2_tables(conn)?;
    run_backfills(conn)?;

    conn.execute(
        "INSERT OR IGNORE INTO schema_v2_migrations (version) VALUES ('v2.0.0_initial')",
        [],
    )?;

    Ok(())
}
