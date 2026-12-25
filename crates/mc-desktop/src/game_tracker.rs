use mc_core::db::Database;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedGame {
    pub item_id: i64,
    pub title: String,
    pub exe_process_name: String,
}

/// Normaliza un nombre de ejecutable para comparar sin sensibilidad a mayúsculas
/// ni sufijo `.exe` (Windows).
pub fn normalize_exe_name(name: &str) -> String {
    let trimmed = name.trim().to_ascii_lowercase();
    trimmed.strip_suffix(".exe").unwrap_or(&trimmed).to_string()
}

/// Devuelve los `item_id` (sin duplicados y en orden estable) cuyos ejecutables
/// coinciden con alguno de los procesos activos.
pub fn matching_game_ids(tracked: &[TrackedGame], running_processes: &[String]) -> Vec<i64> {
    if tracked.is_empty() || running_processes.is_empty() {
        return Vec::new();
    }
    let running: HashSet<String> = running_processes
        .iter()
        .map(|p| normalize_exe_name(p))
        .filter(|p| !p.is_empty())
        .collect();

    let mut seen = HashSet::new();
    let mut matched = Vec::new();
    for g in tracked {
        let key = normalize_exe_name(&g.exe_process_name);
        if !key.is_empty() && running.contains(&key) && seen.insert(g.item_id) {
            matched.push(g.item_id);
        }
    }
    matched
}

pub fn list_tracked_games(conn: &Connection) -> rusqlite::Result<Vec<TrackedGame>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, exe_process_name
         FROM media_items
         WHERE exe_process_name IS NOT NULL
           AND TRIM(exe_process_name) != ''
           AND LOWER(media_type) IN ('videojuego', 'game')",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(TrackedGame {
            item_id: row.get(0)?,
            title: row.get(1)?,
            exe_process_name: row.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Suma `minutes` al campo `playtime_hours` de un videojuego y devuelve el nuevo total en horas.
pub fn add_playtime_minutes(
    conn: &Connection,
    item_id: i64,
    minutes: f64,
) -> rusqlite::Result<f64> {
    if minutes <= 0.0 {
        return conn.query_row(
            "SELECT COALESCE(playtime_hours, 0.0) FROM media_items WHERE id = ?1",
            params![item_id],
            |r| r.get(0),
        );
    }
    let delta_hours = minutes / 60.0;
    conn.execute(
        "UPDATE media_items
         SET playtime_hours = ROUND(COALESCE(playtime_hours, 0.0) + ?1, 4),
             updated_at = datetime('now')
         WHERE id = ?2",
        params![delta_hours, item_id],
    )?;
    conn.query_row(
        "SELECT COALESCE(playtime_hours, 0.0) FROM media_items WHERE id = ?1",
        params![item_id],
        |r| r.get(0),
    )
}

pub fn current_process_names(sys: &mut System) -> Vec<String> {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .map(|p| p.name().to_string_lossy().to_string())
        .collect()
}

pub fn poll_once(db: &Database, sys: &mut System, elapsed_minutes: f64) -> Vec<(i64, f64)> {
    let tracked = match db.with_conn(|c| list_tracked_games(c).map_err(Into::into)) {
        Ok(list) => list,
        Err(e) => {
            warn!("game_tracker: error consultando juegos monitorizados: {e}");
            return Vec::new();
        }
    };
    if tracked.is_empty() {
        return Vec::new();
    }

    let running = current_process_names(sys);
    let matched = matching_game_ids(&tracked, &running);
    let mut updated = Vec::new();

    for item_id in matched {
        match db
            .with_conn(|c| add_playtime_minutes(c, item_id, elapsed_minutes).map_err(Into::into))
        {
            Ok(total_hours) => {
                debug!("game_tracker: +{elapsed_minutes:.2} min en item {item_id} (total {total_hours:.2} h)");
                updated.push((item_id, total_hours));
            }
            Err(e) => {
                warn!("game_tracker: error sumando tiempo a item {item_id}: {e}");
            }
        }
    }
    updated
}

pub fn spawn_game_tracker(
    db: Database,
    interval: Duration,
    enabled: Arc<AtomicBool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        // Primer tick inmediato se descarta para no sumar tiempo antes de medir un intervalo real
        ticker.tick().await;
        let mut sys = System::new();
        let minutes = interval.as_secs_f64() / 60.0;

        loop {
            ticker.tick().await;
            if !enabled.load(Ordering::Relaxed) {
                continue;
            }
            let _ = poll_once(&db, &mut sys, minutes);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn normalize_and_match_handles_exe_and_case_without_duplicates() {
        assert_eq!(normalize_exe_name("Cyberpunk2077.EXE"), "cyberpunk2077");
        assert_eq!(normalize_exe_name("  eldenring.exe  "), "eldenring");
        assert_eq!(normalize_exe_name("HollowKnight"), "hollowknight");

        let tracked = vec![
            TrackedGame {
                item_id: 1,
                title: "Cyberpunk 2077".into(),
                exe_process_name: "Cyberpunk2077.exe".into(),
            },
            TrackedGame {
                item_id: 1,
                title: "Cyberpunk 2077 dup".into(),
                exe_process_name: "cyberpunk2077".into(),
            },
            TrackedGame {
                item_id: 2,
                title: "Hades".into(),
                exe_process_name: "Hades.exe".into(),
            },
        ];

        let running = vec![
            "CYBERPUNK2077".to_string(),
            "cyberpunk2077.exe".to_string(),
            "firefox".to_string(),
        ];
        assert_eq!(matching_game_ids(&tracked, &running), vec![1]);
    }

    #[test]
    fn add_playtime_minutes_accumulates_in_sqlite() {
        let dir = tempdir().unwrap();
        let db = Database::open(
            dir.path().join("media.db"),
            Some(&dir.path().join("backups")),
        )
        .unwrap();

        let item_id = db
            .with_conn(|c| {
                c.execute("INSERT INTO usuarios (nombre) VALUES ('Pablo')", [])?;
                let uid = c.last_insert_rowid();
                c.execute(
                    "INSERT INTO media_items (usuario_id, media_type, title, status, playtime_hours, exe_process_name)
                     VALUES (?1, 'videojuego', 'Hollow Knight', 'en_curso', 10.0, 'hollow_knight.exe')",
                    params![uid],
                )?;
                Ok(c.last_insert_rowid())
            })
            .unwrap();

        let tracked = db
            .with_conn(|c| list_tracked_games(c).map_err(Into::into))
            .unwrap();
        assert_eq!(tracked.len(), 1);
        assert_eq!(tracked[0].item_id, item_id);

        let after_30 = db
            .with_conn(|c| add_playtime_minutes(c, item_id, 30.0).map_err(Into::into))
            .unwrap();
        assert!((after_30 - 10.5).abs() < 1e-4);

        let after_15 = db
            .with_conn(|c| add_playtime_minutes(c, item_id, 15.0).map_err(Into::into))
            .unwrap();
        assert!((after_15 - 10.75).abs() < 1e-4);
    }
}
