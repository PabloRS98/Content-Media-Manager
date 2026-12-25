use crate::db::{read_meta, write_meta};
use crate::error::{McError, Result};
use crate::models::{EscalaNota, MediaType, Usuario};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use rusqlite::{Connection, OptionalExtension};
use scrypt::{scrypt, Params};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

pub const CLAVE_SECRETO: &str = "clave_de_sesion";
const SCRYPT_LOG_N: u8 = 14; // N = 16384
const SCRYPT_R: u32 = 8;
const SCRYPT_P: u32 = 1;
const SCRYPT_DKLEN: usize = 64;
const SESSION_TTL_SECS: i64 = 90 * 24 * 3600;

/// Genera un hash `scrypt$<sal_hex>$<hash_hex>` 100% compatible con Python `hashlib.scrypt`.
pub fn hash_password(password: &str) -> Result<String> {
    if password.chars().count() < 8 {
        return Err(McError::Validation(
            "La contraseña debe tener al menos 8 caracteres".to_string(),
        ));
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let params = Params::new(SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P, SCRYPT_DKLEN)
        .map_err(|e| McError::Internal(format!("scrypt params inválidos: {e}")))?;
    let mut dk = [0u8; SCRYPT_DKLEN];
    scrypt(password.as_bytes(), &salt, &params, &mut dk)
        .map_err(|e| McError::Internal(format!("scrypt error: {e}")))?;
    Ok(format!("scrypt${}${}", hex::encode(salt), hex::encode(dk)))
}

/// Verifica una contraseña contra un hash `scrypt$<sal_hex>$<hash_hex>` en tiempo constante.
pub fn verify_password(password: &str, stored_hash: Option<&str>) -> bool {
    let Some(stored) = stored_hash else {
        return false;
    };
    let mut parts = stored.split('$');
    let (Some(alg), Some(salt_hex), Some(expected_hex), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if alg != "scrypt" {
        return false;
    }
    let Ok(salt) = hex::decode(salt_hex) else {
        return false;
    };
    let Ok(expected) = hex::decode(expected_hex) else {
        return false;
    };
    if expected.is_empty() {
        return false;
    }
    let Ok(params) = Params::new(SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P, expected.len()) else {
        return false;
    };
    let mut derived = vec![0u8; expected.len()];
    if scrypt(password.as_bytes(), &salt, &params, &mut derived).is_err() {
        return false;
    }
    bool::from(derived.ct_eq(&expected))
}

/// Lee `clave_de_sesion` de `app_meta` o genera y persiste una nueva.
pub fn session_secret(conn: &Connection, env_override: &str) -> Result<String> {
    if !env_override.trim().is_empty() {
        return Ok(env_override.trim().to_string());
    }
    if let Some(existing) = read_meta(conn, CLAVE_SECRETO)? {
        if !existing.trim().is_empty() {
            return Ok(existing);
        }
    }
    let mut bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut bytes);
    let generated = URL_SAFE_NO_PAD.encode(bytes);
    write_meta(conn, CLAVE_SECRETO, &generated)?;
    Ok(generated)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    pub uid: i64,
    pub ver: i64,
    pub exp: i64,
}

pub fn sign_session(usuario_id: i64, sesion_version: i64, secret: &str) -> Result<String> {
    let claims = SessionClaims {
        uid: usuario_id,
        ver: sesion_version,
        exp: Utc::now().timestamp() + SESSION_TTL_SECS,
    };
    let payload = serde_json::to_vec(&claims)?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(&payload);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|e| McError::Internal(format!("HMAC key inválida: {e}")))?;
    mac.update(payload_b64.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{sig_b64}"))
}

pub fn verify_session(token: &str, secret: &str) -> Option<SessionClaims> {
    let (payload_b64, sig_b64) = token.split_once('.')?;
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(payload_b64.as_bytes());
    mac.verify_slice(&sig_bytes).ok()?;
    let payload = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let claims: SessionClaims = serde_json::from_slice(&payload).ok()?;
    if claims.exp < Utc::now().timestamp() {
        return None;
    }
    Some(claims)
}

pub fn row_to_usuario(row: &rusqlite::Row<'_>) -> rusqlite::Result<Usuario> {
    let pw: Option<String> = row.get(2)?;
    let escala_s: String = row.get(5).unwrap_or_else(|_| "stars_5".to_string());
    let enabled_raw: Option<String> = row.get(12).ok().flatten();
    let onboarding_done = row.get::<_, i64>(13).unwrap_or(0) != 0;
    let colors_raw: Option<String> = row.get(14).ok().flatten();
    Ok(Usuario {
        id: row.get(0)?,
        nombre: row.get(1)?,
        has_password: pw.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
        password_hash: pw,
        sesion_version: row.get(3).unwrap_or(0),
        idioma_preferido: row.get(4).unwrap_or_else(|_| "es".to_string()),
        escala_nota: EscalaNota::from_str(&escala_s).unwrap_or(EscalaNota::Stars5),
        tema: row.get(6).unwrap_or_else(|_| "vintage-dark".to_string()),
        compartir_actividad_casa: row.get::<_, i64>(7).unwrap_or(1) != 0,
        anti_spoiler_episodios: row.get::<_, i64>(8).unwrap_or(1) != 0,
        webhook_token: row.get(9).ok().flatten(),
        telegram_chat_id: row.get(10).ok().flatten(),
        enabled_media_types: MediaType::parse_enabled_list(enabled_raw.as_deref()),
        onboarding_done,
        category_colors: MediaType::parse_category_colors(colors_raw.as_deref()),
        created_at: row.get(11).unwrap_or_default(),
    })
}

pub const USUARIO_SELECT: &str = "SELECT id, nombre, password_hash, sesion_version, idioma_preferido, escala_nota, tema, compartir_actividad_casa, anti_spoiler_episodios, webhook_token, telegram_chat_id, created_at, enabled_media_types, onboarding_done, category_colors FROM usuarios";

/// Devuelve el único usuario si hay exactamente 1 y no tiene contraseña.
pub fn auto_single_user(conn: &Connection) -> Result<Option<Usuario>> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM usuarios", [], |r| r.get(0))?;
    if count != 1 {
        return Ok(None);
    }
    let user: Option<Usuario> = conn
        .query_row(&format!("{USUARIO_SELECT} LIMIT 1"), [], row_to_usuario)
        .optional()?;
    match user {
        Some(u) if !u.has_password => Ok(Some(u)),
        _ => Ok(None),
    }
}

/// Obtiene la IP del cliente confiando en `X-Forwarded-For` solo si el peer es privado/loopback
/// y hay proxy configurado.
pub fn client_ip(peer_ip: &str, x_forwarded_for: Option<&str>, has_proxy_config: bool) -> String {
    if has_proxy_config {
        if let Ok(ip) = peer_ip.trim().parse::<IpAddr>() {
            let is_trusted_proxy = match ip {
                IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
                IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
            };
            if is_trusted_proxy {
                if let Some(xff) = x_forwarded_for {
                    if let Some(first) = xff
                        .split(',')
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        return first.to_string();
                    }
                }
            }
        }
    }
    peer_ip.trim().to_string()
}

struct AttemptState {
    failures: u32,
    blocked_until: Option<Instant>,
    last_seen: Instant,
}

/// Limitador de intentos en memoria: 5 fallos libres, backoff exponencial hasta 15 min, tope 10k claves.
pub struct RateLimiter {
    inner: Mutex<HashMap<String, AttemptState>>,
    free_attempts: u32,
    max_keys: usize,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(5, 10_000)
    }
}

impl RateLimiter {
    pub fn new(free_attempts: u32, max_keys: usize) -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
            free_attempts,
            max_keys,
        }
    }

    pub fn is_blocked(&self, key: &str) -> Option<Duration> {
        let mut map = self.inner.lock().ok()?;
        let state = map.get_mut(key)?;
        let now = Instant::now();
        if let Some(until) = state.blocked_until {
            if until > now {
                return Some(until.duration_since(now));
            }
            state.blocked_until = None;
        }
        None
    }

    pub fn record_failure(&self, key: &str) {
        let Ok(mut map) = self.inner.lock() else {
            return;
        };
        let now = Instant::now();
        if map.len() >= self.max_keys && !map.contains_key(key) {
            if let Some(oldest_key) = map
                .iter()
                .min_by_key(|(_, v)| v.last_seen)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest_key);
            }
        }
        let state = map.entry(key.to_string()).or_insert(AttemptState {
            failures: 0,
            blocked_until: None,
            last_seen: now,
        });
        state.failures = state.failures.saturating_add(1);
        state.last_seen = now;
        if state.failures > self.free_attempts {
            let exp = (state.failures - self.free_attempts).min(10);
            let secs = (15u64 << (exp - 1)).min(15 * 60);
            state.blocked_until = Some(now + Duration::from_secs(secs));
        }
    }

    pub fn record_success(&self, key: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_blocks_after_free_attempts() {
        let rl = RateLimiter::new(5, 100);
        for _ in 0..5 {
            rl.record_failure("1.2.3.4");
            assert!(rl.is_blocked("1.2.3.4").is_none());
        }
        rl.record_failure("1.2.3.4");
        assert!(rl.is_blocked("1.2.3.4").is_some());
        rl.record_success("1.2.3.4");
        assert!(rl.is_blocked("1.2.3.4").is_none());
    }

    #[test]
    fn session_roundtrip() {
        let tok = sign_session(42, 3, "super-secret-key").unwrap();
        let claims = verify_session(&tok, "super-secret-key").unwrap();
        assert_eq!(claims.uid, 42);
        assert_eq!(claims.ver, 3);
        assert!(verify_session(&tok, "wrong-key").is_none());
    }

    #[test]
    fn client_ip_respects_proxy_flag() {
        assert_eq!(
            client_ip("127.0.0.1", Some("203.0.113.5, 10.0.0.1"), true),
            "203.0.113.5"
        );
        assert_eq!(
            client_ip("127.0.0.1", Some("203.0.113.5"), false),
            "127.0.0.1"
        );
        assert_eq!(
            client_ip("198.51.100.7", Some("203.0.113.5"), true),
            "198.51.100.7"
        );
    }
}
