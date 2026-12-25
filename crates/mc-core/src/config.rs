use crate::error::{McError, Result};
use directories::ProjectDirs;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ConnectionMode {
    #[default]
    Local,
    RemoteDocker {
        url: String,
    },
    SyncDocker {
        url: String,
        token: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub data_dir: PathBuf,
    pub backups_dir: PathBuf,
    #[serde(default)]
    pub connection_mode: ConnectionMode,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default)]
    pub game_tracker_enabled: bool,
}

fn default_true() -> bool {
    true
}

impl Default for BootstrapConfig {
    fn default() -> Self {
        let base = ProjectDirs::from("com", "MediaCatalog", "MediaCatalog")
            .map(|p| p.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("./data"));
        let backups_dir = base.join("backups");
        Self {
            data_dir: base,
            backups_dir,
            connection_mode: ConnectionMode::Local,
            minimize_to_tray: true,
            autostart: false,
            game_tracker_enabled: false,
        }
    }
}

impl BootstrapConfig {
    pub fn default_path() -> PathBuf {
        if let Ok(p) = env::var("MC_BOOTSTRAP_PATH") {
            if !p.trim().is_empty() {
                return PathBuf::from(p);
            }
        }
        ProjectDirs::from("com", "MediaCatalog", "MediaCatalog")
            .map(|p| p.config_dir().join("bootstrap.toml"))
            .unwrap_or_else(|| PathBuf::from("bootstrap.toml"))
    }

    pub fn load() -> Self {
        Self::load_from(Self::default_path())
    }

    pub fn load_from(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(content) => toml::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| McError::Toml(e.to_string()))?;
        fs::write(path, body)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub db_path: String,
    pub data_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub backup_keep: usize,
    pub timezone: String,
    pub enable_auth: bool,
    pub auth_username: String,
    pub auth_password: String,
    pub secret_key: String,
    pub secure_cookies: bool,
    pub allowed_hosts: Vec<String>,
    pub trusted_origins: Vec<String>,
    pub enable_scheduler: bool,
    pub tmdb_api_key: String,
    pub tmdb_language: String,
    pub rawg_api_key: String,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    pub google_books_api_key: String,
    pub steam_api_key: String,
    pub steam_id: String,
    pub retroachievements_user: String,
    pub retroachievements_key: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub trakt_client_id: String,
    pub trakt_client_secret: String,
    pub trakt_access_token: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            db_path: "./data/media.db".to_string(),
            data_dir: PathBuf::from("./data"),
            backups_dir: PathBuf::from("./data/backups"),
            backup_keep: 14,
            timezone: "Europe/Madrid".to_string(),
            enable_auth: false,
            auth_username: "admin".to_string(),
            auth_password: String::new(),
            secret_key: String::new(),
            secure_cookies: false,
            allowed_hosts: vec![],
            trusted_origins: vec![],
            enable_scheduler: true,
            tmdb_api_key: String::new(),
            tmdb_language: "es-ES".to_string(),
            rawg_api_key: String::new(),
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            google_books_api_key: String::new(),
            steam_api_key: String::new(),
            steam_id: String::new(),
            retroachievements_user: String::new(),
            retroachievements_key: String::new(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            trakt_client_id: String::new(),
            trakt_client_secret: String::new(),
            trakt_access_token: String::new(),
        }
    }
}

fn env_str(key: &str, default: &str) -> String {
    env::var(key)
        .unwrap_or_else(|_| default.to_string())
        .trim()
        .to_string()
}

fn env_bool(key: &str, default: bool) -> bool {
    match env::var(key) {
        Ok(v) => matches!(
            v.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "si" | "on"
        ),
        Err(_) => default,
    }
}

fn env_list(key: &str) -> Vec<String> {
    env::var(key)
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

impl AppSettings {
    /// Carga `.env` (si existe) y variables de entorno compatibles con v1.1.
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();
        let db_path = env_str("DB_PATH", "./data/media.db");
        let data_dir = Path::new(&db_path)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("./data"));
        let backups_dir = env::var("BACKUPS_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("backups"));

        Self {
            db_path,
            data_dir,
            backups_dir,
            backup_keep: env::var("BACKUP_KEEP")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(14),
            timezone: env_str("TIMEZONE", "Europe/Madrid"),
            enable_auth: env_bool("ENABLE_AUTH", false),
            auth_username: env_str("AUTH_USERNAME", "admin"),
            auth_password: env_str("AUTH_PASSWORD", ""),
            secret_key: env_str("SECRET_KEY", ""),
            secure_cookies: env_bool("SECURE_COOKIES", false),
            allowed_hosts: env_list("ALLOWED_HOSTS"),
            trusted_origins: env_list("TRUSTED_ORIGINS"),
            enable_scheduler: env_bool("ENABLE_SCHEDULER", true),
            tmdb_api_key: env_str("TMDB_API_KEY", ""),
            tmdb_language: env_str("TMDB_LANGUAGE", "es-ES"),
            rawg_api_key: env_str("RAWG_API_KEY", ""),
            igdb_client_id: env_str("IGDB_CLIENT_ID", ""),
            igdb_client_secret: env_str("IGDB_CLIENT_SECRET", ""),
            google_books_api_key: env_str("GOOGLE_BOOKS_API_KEY", ""),
            steam_api_key: env_str("STEAM_API_KEY", ""),
            steam_id: env_str("STEAM_ID", ""),
            retroachievements_user: env_str("RETROACHIEVEMENTS_USER", ""),
            retroachievements_key: env_str("RETROACHIEVEMENTS_KEY", ""),
            telegram_bot_token: env_str("TELEGRAM_BOT_TOKEN", ""),
            telegram_chat_id: env_str("TELEGRAM_CHAT_ID", ""),
            trakt_client_id: env_str("TRAKT_CLIENT_ID", ""),
            trakt_client_secret: env_str("TRAKT_CLIENT_SECRET", ""),
            trakt_access_token: env_str("TRAKT_ACCESS_TOKEN", ""),
        }
    }

    /// Combina los valores guardados en `settings_kv` (prevalecen sobre `.env`).
    pub fn apply_kv_overrides(&mut self, conn: &Connection) -> Result<()> {
        let kvs = list_settings_kv(conn)?;
        for (k, v) in kvs {
            if v.trim().is_empty() {
                continue;
            }
            match k.as_str() {
                "TMDB_API_KEY" => self.tmdb_api_key = v,
                "TMDB_LANGUAGE" => self.tmdb_language = v,
                "RAWG_API_KEY" => self.rawg_api_key = v,
                "IGDB_CLIENT_ID" => self.igdb_client_id = v,
                "IGDB_CLIENT_SECRET" => self.igdb_client_secret = v,
                "GOOGLE_BOOKS_API_KEY" => self.google_books_api_key = v,
                "STEAM_API_KEY" => self.steam_api_key = v,
                "STEAM_ID" => self.steam_id = v,
                "RETROACHIEVEMENTS_USER" => self.retroachievements_user = v,
                "RETROACHIEVEMENTS_KEY" => self.retroachievements_key = v,
                "TELEGRAM_BOT_TOKEN" => self.telegram_bot_token = v,
                "TELEGRAM_CHAT_ID" => self.telegram_chat_id = v,
                "TRAKT_CLIENT_ID" => self.trakt_client_id = v,
                "TRAKT_CLIENT_SECRET" => self.trakt_client_secret = v,
                "TRAKT_ACCESS_TOKEN" => self.trakt_access_token = v,
                "TIMEZONE" => self.timezone = v,
                _ => {}
            }
        }
        Ok(())
    }
}

pub fn get_setting_kv(conn: &Connection, key: &str) -> Result<Option<String>> {
    let val = conn
        .query_row(
            "SELECT value FROM settings_kv WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(val)
}

pub fn set_setting_kv(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings_kv (key, value, updated_at) VALUES (?1, ?2, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = datetime('now')",
        params![key, value],
    )?;
    Ok(())
}

pub fn delete_setting_kv(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM settings_kv WHERE key = ?1", params![key])?;
    Ok(())
}

pub fn list_settings_kv(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = match conn.prepare("SELECT key, value FROM settings_kv") {
        Ok(s) => s,
        Err(_) => return Ok(HashMap::new()),
    };
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut map = HashMap::new();
    for r in rows {
        let (k, v) = r?;
        map.insert(k, v);
    }
    Ok(map)
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderAssistantEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub needs_key: bool,
    pub env_keys: &'static [&'static str],
    pub media_types: &'static [&'static str],
    pub key_url: Option<&'static str>,
    pub steps: &'static [&'static str],
}

pub fn provider_assistant_catalog() -> Vec<ProviderAssistantEntry> {
    vec![
        ProviderAssistantEntry {
            id: "openlibrary",
            name: "Open Library",
            needs_key: false,
            env_keys: &[],
            media_types: &["libro"],
            key_url: None,
            steps: &["Funciona automáticamente sin clave."],
        },
        ProviderAssistantEntry {
            id: "tvmaze",
            name: "TVMaze",
            needs_key: false,
            env_keys: &[],
            media_types: &["serie"],
            key_url: None,
            steps: &["Funciona automáticamente sin clave (series y episodios completos)."],
        },
        ProviderAssistantEntry {
            id: "anilist",
            name: "AniList",
            needs_key: false,
            env_keys: &[],
            media_types: &["anime", "manga"],
            key_url: None,
            steps: &["Funciona automáticamente sin clave (GraphQL público)."],
        },
        ProviderAssistantEntry {
            id: "steam_store",
            name: "Steam Store",
            needs_key: false,
            env_keys: &[],
            media_types: &["videojuego"],
            key_url: None,
            steps: &["Búsqueda y carátulas verticales automáticas sin clave."],
        },
        ProviderAssistantEntry {
            id: "itunes",
            name: "iTunes / RSS Podcasts",
            needs_key: false,
            env_keys: &[],
            media_types: &["podcast"],
            key_url: None,
            steps: &["Funciona automáticamente sin clave."],
        },
        ProviderAssistantEntry {
            id: "tmdb",
            name: "TMDB",
            needs_key: true,
            env_keys: &["TMDB_API_KEY"],
            media_types: &["pelicula", "serie"],
            key_url: Some("https://www.themoviedb.org/settings/api"),
            steps: &[
                "Crea una cuenta gratuita en TMDB.",
                "Ve a Configuración > API > Solicitar clave (Developer).",
                "Copia la API Key (v3 auth) o el Read Access Token (v4) y pégala aquí.",
            ],
        },
        ProviderAssistantEntry {
            id: "rawg",
            name: "RAWG",
            needs_key: true,
            env_keys: &["RAWG_API_KEY"],
            media_types: &["videojuego"],
            key_url: Some("https://rawg.io/apidocs"),
            steps: &[
                "Crea una cuenta gratuita en RAWG.",
                "Pulsa 'Get API Key' y copia tu clave.",
            ],
        },
        ProviderAssistantEntry {
            id: "igdb",
            name: "IGDB (Twitch)",
            needs_key: true,
            env_keys: &["IGDB_CLIENT_ID", "IGDB_CLIENT_SECRET"],
            media_types: &["videojuego"],
            key_url: Some("https://dev.twitch.tv/console/apps"),
            steps: &[
                "Registra una app en Twitch Developers.",
                "Copia el Client ID y genera un Client Secret.",
            ],
        },
        ProviderAssistantEntry {
            id: "google_books",
            name: "Google Books",
            needs_key: true,
            env_keys: &["GOOGLE_BOOKS_API_KEY"],
            media_types: &["libro"],
            key_url: Some("https://console.cloud.google.com/apis/library/books.googleapis.com"),
            steps: &[
                "Activa Books API en Google Cloud Console.",
                "Crea una clave de API en Credenciales.",
            ],
        },
        ProviderAssistantEntry {
            id: "steam_user",
            name: "Steam Web API",
            needs_key: true,
            env_keys: &["STEAM_API_KEY", "STEAM_ID"],
            media_types: &["videojuego"],
            key_url: Some("https://steamcommunity.com/dev/apikey"),
            steps: &[
                "Genera tu clave en steamcommunity.com/dev/apikey.",
                "Pega tu SteamID64 (perfil público de juegos).",
            ],
        },
        ProviderAssistantEntry {
            id: "retroachievements",
            name: "RetroAchievements",
            needs_key: true,
            env_keys: &["RETROACHIEVEMENTS_USER", "RETROACHIEVEMENTS_KEY"],
            media_types: &["videojuego"],
            key_url: Some("https://retroachievements.org/settings"),
            steps: &[
                "Ve a Settings > Keys en RetroAchievements.",
                "Copia tu usuario y tu Web API Key.",
            ],
        },
        ProviderAssistantEntry {
            id: "telegram",
            name: "Telegram Bot",
            needs_key: true,
            env_keys: &["TELEGRAM_BOT_TOKEN", "TELEGRAM_CHAT_ID"],
            media_types: &[],
            key_url: Some("https://t.me/BotFather"),
            steps: &[
                "Habla con @BotFather y ejecuta /newbot.",
                "Copia el token del bot y tu chat ID.",
            ],
        },
        ProviderAssistantEntry {
            id: "trakt",
            name: "Trakt",
            needs_key: true,
            env_keys: &[
                "TRAKT_CLIENT_ID",
                "TRAKT_CLIENT_SECRET",
                "TRAKT_ACCESS_TOKEN",
            ],
            media_types: &["pelicula", "serie"],
            key_url: Some("https://trakt.tv/oauth/applications"),
            steps: &[
                "Crea una app en Trakt OAuth Applications.",
                "Copia Client ID, Client Secret y Access Token.",
            ],
        },
    ]
}

/// Intenta detectar qué proveedor corresponde a una clave o URL pegada por el usuario.
pub fn detect_provider_from_key_or_url(input: &str) -> Option<&'static str> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    if lower.contains("themoviedb.org") || s.starts_with("eyJ") {
        return Some("tmdb");
    }
    if lower.contains("rawg.io") {
        return Some("rawg");
    }
    if lower.contains("steamcommunity.com") || lower.contains("steampowered.com") {
        return Some("steam");
    }
    if lower.contains("retroachievements.org") {
        return Some("retroachievements");
    }
    if lower.contains("trakt.tv") {
        return Some("trakt");
    }
    if lower.contains("googleapis.com") || s.starts_with("AIza") {
        return Some("google_books");
    }
    if s.contains(':') && s.len() >= 35 {
        let mut parts = s.splitn(2, ':');
        let bot_id = parts.next().unwrap_or("");
        if !bot_id.is_empty() && bot_id.chars().all(|c| c.is_ascii_digit()) {
            return Some("telegram");
        }
    }
    if s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        if s.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        {
            return Some("steam");
        }
        return Some("tmdb");
    }
    None
}
