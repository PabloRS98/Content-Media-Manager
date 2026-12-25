use crate::error::{McError, Result};
use crate::net::default_http_client;
use serde_json::Value;

/// Codifica un título para la ruta REST de Wikipedia (espacios como `_`, nunca `+`).
fn encode_wiki_title(title: &str) -> String {
    let normalized = title.trim().replace(' ', "_");
    let mut out = String::with_capacity(normalized.len());
    for b in normalized.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

/// Busca únicamente una URL de portada en Wikipedia ES/EN sin renombrar títulos.
pub async fn find_cover(title: &str) -> Result<Option<String>> {
    let client = default_http_client()?;
    let encoded = encode_wiki_title(title);
    for lang in ["es", "en"] {
        let url = format!("https://{lang}.wikipedia.org/api/rest_v1/page/summary/{encoded}");
        let Ok(resp) = client.get(&url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(json) = resp.json::<Value>().await else {
            continue;
        };
        if let Some(src) = json
            .get("originalimage")
            .and_then(|o| o.get("source"))
            .or_else(|| json.get("thumbnail").and_then(|t| t.get("source")))
            .and_then(|v| v.as_str())
        {
            return Ok(Some(src.to_string()));
        }
    }
    Ok(None)
}

pub async fn test_connection() -> Result<()> {
    let client = default_http_client()?;
    let resp = client
        .get("https://es.wikipedia.org/api/rest_v1/page/summary/Wikipedia")
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "wikipedia".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}
