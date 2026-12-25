use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use mc_core::auth::{auto_single_user, client_ip, sign_session, verify_session};
use mc_core::models::Usuario;
use mc_core::repo::get_usuario;
use std::net::IpAddr;
use subtle::ConstantTimeEq;

use crate::AppState;

pub const SESSION_COOKIE_NAME: &str = "media_catalog_sesion";

pub const CSP_POLICY: &str = "default-src 'self'; img-src 'self' data: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

#[derive(Clone)]
pub struct CurrentUser(pub Option<Usuario>);

/// Extrae el valor de una cookie por nombre.
pub fn get_cookie(req: &Request, name: &str) -> Option<String> {
    let raw = req.headers().get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let (k, v) = part.trim().split_once('=')?;
        if k.trim() == name {
            return Some(v.trim().to_string());
        }
    }
    None
}

pub fn build_session_cookie(token: &str, secure: bool) -> String {
    let mut c = format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        90 * 24 * 3600
    );
    if secure {
        c.push_str("; Secure");
    }
    c
}

pub fn clear_session_cookie(secure: bool) -> String {
    let mut c = format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    if secure {
        c.push_str("; Secure");
    }
    c
}

fn is_valid_host_header(
    raw_host: &str,
    allowed_hosts: &[String],
    trusted_origins: &[String],
) -> bool {
    let host = raw_host.trim();
    if host.is_empty() {
        return false;
    }
    if allowed_hosts.iter().any(|h| h == "*") {
        return true;
    }
    // Strip port safely (handling IPv6 brackets)
    let hostname = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    }
    .to_lowercase();

    if hostname.is_empty() {
        return false;
    }
    if hostname == "localhost" || hostname == "testserver" || hostname.parse::<IpAddr>().is_ok() {
        return true;
    }
    if hostname.ends_with(".local")
        || hostname.ends_with(".lan")
        || hostname.ends_with(".home.arpa")
        || hostname.ends_with(".ts.net")
    {
        return true;
    }
    // Simple single-label hostname (Docker/LAN service names)
    if !hostname.contains('.')
        && hostname
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return true;
    }
    if allowed_hosts
        .iter()
        .any(|h| h.to_lowercase() == hostname || h.to_lowercase() == host.to_lowercase())
    {
        return true;
    }
    for origin in trusted_origins {
        if let Some(o_host) = extract_origin_host(origin) {
            if o_host.eq_ignore_ascii_case(&hostname) || o_host.eq_ignore_ascii_case(host) {
                return true;
            }
        }
    }
    false
}

fn extract_origin_host(url_s: &str) -> Option<String> {
    let s = url_s.trim();
    let without_scheme = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))?;
    let host_port = without_scheme.split('/').next()?;
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next()?
    } else {
        host_port.split(':').next()?
    };
    Some(host.to_lowercase())
}

/// Middleware `HostPermitido`.
pub async fn host_allowed_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if req.uri().path() == "/salud" {
        return next.run(req).await;
    }
    let cfg = state.settings_snapshot();
    if let Some(host_val) = req.headers().get(header::HOST) {
        let Ok(host_str) = host_val.to_str() else {
            return (StatusCode::BAD_REQUEST, "Cabecera Host inválida").into_response();
        };
        if !is_valid_host_header(host_str, &cfg.allowed_hosts, &cfg.trusted_origins) {
            return (StatusCode::BAD_REQUEST, "Host no permitido").into_response();
        }
    }
    next.run(req).await
}

/// Middleware `SecurityHeaders` + CSP estricta sin `unsafe-inline` en `script-src`.
pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("geolocation=(), microphone=(), camera=()"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_POLICY),
    );
    let is_html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.starts_with("text/html"))
        .unwrap_or(false);
    if is_html && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

/// Middleware `CSRFProtection` estricto (fail-closed) en métodos mutables.
/// Excluye `/webhooks/*`, `/sync/*` y `/api/sync/*` autenticados por token.
pub async fn csrf_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if path.starts_with("/webhooks/")
        || path.starts_with("/sync/")
        || path.starts_with("/api/sync/")
    {
        return next.run(req).await;
    }

    let cfg = state.settings_snapshot();
    // 1. Sec-Fetch-Site check
    if let Some(sfs) = req
        .headers()
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
    {
        let sfs_low = sfs.trim().to_lowercase();
        if sfs_low == "same-origin" || sfs_low == "none" {
            return next.run(req).await;
        }
        return (StatusCode::FORBIDDEN, "CSRF bloqueado (cross-site)").into_response();
    }

    // 2. Origin or Referer matching Host or TRUSTED_ORIGINS
    let req_host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| {
            if let Some(rest) = h.strip_prefix('[') {
                rest.split(']').next().unwrap_or(h).to_lowercase()
            } else {
                h.split(':').next().unwrap_or(h).to_lowercase()
            }
        });

    let origin_or_referer = req
        .headers()
        .get(header::ORIGIN)
        .or_else(|| req.headers().get(header::REFERER))
        .and_then(|v| v.to_str().ok());

    if let Some(src_url) = origin_or_referer {
        if let Some(src_host) = extract_origin_host(src_url) {
            if req_host.as_deref() == Some(src_host.as_str()) {
                return next.run(req).await;
            }
            for trusted in &cfg.trusted_origins {
                if let Some(th) = extract_origin_host(trusted) {
                    if th == src_host {
                        return next.run(req).await;
                    }
                }
            }
        }
        return (StatusCode::FORBIDDEN, "CSRF bloqueado (origen inválido)").into_response();
    }

    // Fail-closed: no Sec-Fetch-Site, no Origin, no Referer
    (
        StatusCode::FORBIDDEN,
        "CSRF bloqueado (faltan cabeceras de origen)",
    )
        .into_response()
}

/// Middleware opcional HTTP Basic Auth (`ENABLE_AUTH=true`) con `RateLimiter`.
pub async fn basic_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let cfg = state.settings_snapshot();
    if !cfg.enable_auth {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if path == "/salud"
        || path.starts_with("/webhooks/")
        || path.starts_with("/ical/")
        || path.starts_with("/api/sync/")
    {
        return next.run(req).await;
    }

    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let xff = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok());
    let ip = client_ip(&peer, xff, !cfg.trusted_origins.is_empty());

    if let Some(wait) = state.rate_limiter.is_blocked(&ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            format!("Demasiados intentos. Espera {} s.", wait.as_secs()),
        )
            .into_response();
    }

    if let Some(auth_hdr) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(encoded) = auth_hdr.strip_prefix("Basic ") {
            if let Ok(decoded) = B64.decode(encoded.trim()) {
                if let Ok(creds) = String::from_utf8(decoded) {
                    if let Some((user, pass)) = creds.split_once(':') {
                        let u_ok = bool::from(user.as_bytes().ct_eq(cfg.auth_username.as_bytes()));
                        let p_ok = bool::from(pass.as_bytes().ct_eq(cfg.auth_password.as_bytes()));
                        if u_ok && p_ok {
                            state.rate_limiter.record_success(&ip);
                            return next.run(req).await;
                        }
                    }
                }
            }
        }
    }

    state.rate_limiter.record_failure(&ip);
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Basic realm=\"Media Catalog\"")],
        "Autenticación requerida",
    )
        .into_response()
}

/// Resuelve el usuario activo desde la cookie firmada o `auto_single_user` («Fricción Cero»).
pub async fn session_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let secret = state.session_secret.clone();
    let cfg = state.settings_snapshot();
    let mut active_user: Option<Usuario> = None;
    let mut set_auto_cookie: Option<String> = None;

    if let Some(tok) = get_cookie(&req, SESSION_COOKIE_NAME) {
        if let Some(claims) = verify_session(&tok, &secret) {
            if let Ok(Some(u)) = state.db.with_conn(|c| get_usuario(c, claims.uid)) {
                if u.sesion_version == claims.ver {
                    active_user = Some(u);
                }
            }
        }
    }

    if active_user.is_none() {
        if let Ok(Some(u)) = state.db.with_conn(auto_single_user) {
            if let Ok(tok) = sign_session(u.id, u.sesion_version, &secret) {
                set_auto_cookie = Some(build_session_cookie(&tok, cfg.secure_cookies));
            }
            active_user = Some(u);
        }
    }

    req.extensions_mut().insert(CurrentUser(active_user));
    let mut resp = next.run(req).await;
    if let Some(cookie) = set_auto_cookie {
        if let Ok(hv) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().append(header::SET_COOKIE, hv);
        }
    }
    resp
}

pub fn require_user_or_redirect(user: &Option<Usuario>) -> Result<&Usuario, Response> {
    match user {
        Some(u) => Ok(u),
        None => Err(Redirect::to("/cuentas").into_response()),
    }
}
