use crate::error::{McError, Result};
use crate::models::{MediaType, ProviderSearchResult};
use crate::net::default_http_client;
use serde_json::Value;

pub fn vertical_cover_url(app_id: &str) -> String {
    format!("https://cdn.akamai.steamstatic.com/steam/apps/{app_id}/library_600x900.jpg")
}

pub fn parse_storesearch_json(json: &Value) -> Vec<ProviderSearchResult> {
    let mut out = Vec::new();
    let Some(items) = json.get("items").and_then(|v| v.as_array()) else {
        return out;
    };
    for it in items {
        let Some(id) = it.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let title = it
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        let id_str = id.to_string();
        out.push(ProviderSearchResult {
            source: "steam".to_string(),
            external_id: id_str.clone(),
            media_type: Some(MediaType::Videojuego),
            title,
            original_title: None,
            year: None,
            creator: None,
            overview: String::new(),
            cover_url: Some(vertical_cover_url(&id_str)),
            public_rating: None,
            extra_url: Some(format!("https://store.steampowered.com/app/{id_str}/")),
            extra_json: None,
        });
    }
    out
}

pub async fn search(query: &str) -> Result<Vec<ProviderSearchResult>> {
    let client = default_http_client()?;
    let resp = client
        .get("https://store.steampowered.com/api/storesearch/")
        .query(&[("term", query), ("l", "spanish"), ("cc", "ES")])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "steam_store".into(),
        message: e.to_string(),
    })?;
    Ok(parse_storesearch_json(&json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steam_storesearch_with_vertical_cover() {
        let sample = serde_json::json!({
            "total": 1,
            "items": [{"id": 1245620, "name": "ELDEN RING"}]
        });
        let res = parse_storesearch_json(&sample);
        assert_eq!(res.len(), 1);
        assert_eq!(
            res[0].cover_url.as_deref(),
            Some("https://cdn.akamai.steamstatic.com/steam/apps/1245620/library_600x900.jpg")
        );
    }
}
