use crate::error::{McError, Result};
use futures_util::StreamExt;
use reqwest::header::LOCATION;
use reqwest::redirect::Policy;
use reqwest::Client;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::Duration;
use url::Url;

pub const DEFAULT_USER_AGENT: &str = "MediaCatalog/2.0 (self-hosted)";

/// Devuelve `true` solo si la IP es globalmente enrutable (rechaza loopback, privada,
/// link-local, multicast, CGNAT 100.64.0.0/10, ULA IPv6, unspecified, etc.).
pub fn is_global_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
            let is_test = (o[0] == 192 && o[1] == 0 && o[2] == 2)
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19));
            let is_reserved = o[0] >= 240;
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || v4.is_unspecified()
                || is_cgnat
                || is_test
                || is_reserved)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_global_ip(IpAddr::V4(v4));
            }
            let s0 = v6.segments()[0];
            let is_ula = (s0 & 0xfe00) == 0xfc00;
            let is_link_local = (s0 & 0xffc0) == 0xfe80;
            let is_doc = s0 == 0x2001 && v6.segments()[1] == 0x0db8;
            !(v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                || is_ula
                || is_link_local
                || is_doc)
        }
    }
}

pub fn validate_url_and_resolve(raw_url: &str) -> Result<(Url, SocketAddr)> {
    let url = Url::parse(raw_url.trim())
        .map_err(|e| McError::Validation(format!("URL inválida: {e}")))?;
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(McError::SsrfBlocked(format!(
                "Esquema no permitido: {other}"
            )))
        }
    }
    let host = url
        .host_str()
        .ok_or_else(|| McError::SsrfBlocked("URL sin host".to_string()))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| McError::SsrfBlocked("Puerto desconocido".to_string()))?;

    // Bloquear literal IP directamente antes de DNS
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if !is_global_ip(ip) {
            return Err(McError::SsrfBlocked(format!("IP no pública: {ip}")));
        }
        return Ok((url, SocketAddr::new(ip, port)));
    }

    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| McError::Network(format!("No se pudo resolver {host}: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(McError::Network(format!("Sin registros DNS para {host}")));
    }
    for addr in &addrs {
        if !is_global_ip(addr.ip()) {
            return Err(McError::SsrfBlocked(format!(
                "Host {host} resuelve a IP no pública: {}",
                addr.ip()
            )));
        }
    }
    Ok((url, addrs[0]))
}

/// Descarga bytes con protección anti-SSRF sin TOCTOU: resuelve DNS una sola vez,
/// fija la IP en el cliente reqwest, revalida cada salto de redirección (máx. 5) y
/// corta el stream si supera `max_bytes`.
pub async fn safe_fetch_bytes(
    raw_url: &str,
    max_bytes: usize,
    timeout: Duration,
) -> Result<(Vec<u8>, String)> {
    let mut current_url = raw_url.to_string();
    let max_redirects = 5usize;

    for _ in 0..=max_redirects {
        let (url, pinned_addr) = validate_url_and_resolve(&current_url)?;
        let host = url.host_str().unwrap_or_default().to_string();

        let client = Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .redirect(Policy::none())
            .timeout(timeout)
            .resolve(&host, pinned_addr)
            .build()
            .map_err(|e| McError::Network(e.to_string()))?;

        let resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| McError::Network(e.to_string()))?;

        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| McError::Network("Redirección sin cabecera Location".to_string()))?;
            let next_url = url
                .join(loc)
                .map_err(|e| McError::Network(format!("Location inválida: {e}")))?;
            current_url = next_url.to_string();
            continue;
        }

        if !resp.status().is_success() {
            return Err(McError::Network(format!("HTTP {}", resp.status())));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if let Some(len) = resp.content_length() {
            if len as usize > max_bytes {
                return Err(McError::Validation(format!(
                    "Respuesta demasiado grande ({len} bytes > {max_bytes})"
                )));
            }
        }

        let mut buf = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| McError::Network(e.to_string()))?;
            if buf.len() + chunk.len() > max_bytes {
                return Err(McError::Validation(format!(
                    "Respuesta supera el límite de {max_bytes} bytes"
                )));
            }
            buf.extend_from_slice(&chunk);
        }
        return Ok((buf, content_type));
    }

    Err(McError::Network("Demasiadas redirecciones".to_string()))
}

pub async fn safe_fetch_text(
    raw_url: &str,
    max_bytes: usize,
    timeout: Duration,
) -> Result<String> {
    let (bytes, _) = safe_fetch_bytes(raw_url, max_bytes, timeout).await?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

pub fn default_http_client() -> Result<Client> {
    Client::builder()
        .user_agent(DEFAULT_USER_AGENT)
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| McError::Network(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_blocks_private_and_loopback() {
        assert!(!is_global_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_global_ip("10.0.0.5".parse().unwrap()));
        assert!(!is_global_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_global_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_global_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_global_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_global_ip("::1".parse().unwrap()));
        assert!(!is_global_ip("fc00::1".parse().unwrap()));
        assert!(!is_global_ip("fe80::1".parse().unwrap()));
        assert!(is_global_ip("8.8.8.8".parse().unwrap()));
        assert!(is_global_ip("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn validate_url_blocks_bad_schemes_and_localhost() {
        assert!(validate_url_and_resolve("file:///etc/passwd").is_err());
        assert!(validate_url_and_resolve("http://127.0.0.1:8000/secret").is_err());
        assert!(validate_url_and_resolve("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_url_and_resolve("http://[::1]/").is_err());
    }
}
