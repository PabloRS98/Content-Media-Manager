use crate::error::Result;
use crate::migrations;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    path: Option<PathBuf>,
}

impl Database {
    pub fn open(path: impl AsRef<Path>, backups_dir: Option<&Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        apply_pragmas(&conn)?;
        migrations::migrate(&conn, backups_dir)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: Some(path.to_path_buf()),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        apply_pragmas(&conn)?;
        migrations::migrate(&conn, None)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn with_conn<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|_| crate::error::McError::Internal("Mutex de BD envenenado".to_string()))?;
        f(&guard)
    }

    pub fn with_conn_mut<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&mut Connection) -> Result<T>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| crate::error::McError::Internal("Mutex de BD envenenado".to_string()))?;
        f(&mut guard)
    }

    pub fn integrity_check(&self) -> Result<String> {
        self.with_conn(migrations::check_integrity)
    }

    pub fn backup_daily(&self, backups_dir: &Path, keep: usize) -> Result<PathBuf> {
        self.with_conn(|c| migrations::backup_database(c, backups_dir, keep))
    }
}

pub fn apply_pragmas(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

pub fn read_meta(conn: &Connection, clave: &str) -> Result<Option<String>> {
    let val = conn
        .query_row(
            "SELECT valor FROM app_meta WHERE clave = ?1",
            params![clave],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    Ok(val)
}

pub fn write_meta(conn: &Connection, clave: &str, valor: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO app_meta (clave, valor) VALUES (?1, ?2)
         ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor",
        params![clave, valor],
    )?;
    Ok(())
}
