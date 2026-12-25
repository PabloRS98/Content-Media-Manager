use crate::error::{McError, Result};
use crate::models::{MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use serde_json::Value;

pub async fn rawg_test_connection(api_key: &str) -> Result<()> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta RAWG_API_KEY".into()));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://api.rawg.io/api/games")
        .query(&[("key", api_key.trim()), ("page_size", "1")])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "rawg".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

pub async fn rawg_search(
    query: &str,
    api_key: &str,
    limit: usize,
) -> Result<Vec<ProviderSearchResult>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta RAWG_API_KEY".into()));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://api.rawg.io/api/games")
        .query(&[
            ("key", api_key.trim()),
            ("search", query),
            ("page_size", &limit.clamp(1, 20).to_string()),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "rawg".into(),
        message: e.to_string(),
    })?;
    let mut out = Vec::new();
    if let Some(arr) = j.get("results").and_then(|v| v.as_array()) {
        for g in arr {
            let Some(id) = g.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let title = g
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue;
            }
            let year = g
                .get("released")
                .and_then(|v| v.as_str())
                .and_then(super::parse_partial_year);
            out.push(ProviderSearchResult {
                source: "rawg".to_string(),
                external_id: id.to_string(),
                media_type: Some(MediaType::Videojuego),
                title,
                original_title: None,
                year,
                creator: None,
                overview: String::new(),
                cover_url: g
                    .get("background_image")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                public_rating: g.get("rating").and_then(|v| v.as_f64()).map(|r| r * 2.0),
                extra_url: None,
                extra_json: None,
            });
        }
    }
    Ok(out)
}

pub async fn rawg_fetch_details(game_id: &str, api_key: &str) -> Result<Option<ProviderDetails>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta RAWG_API_KEY".into()));
    }
    let client = default_http_client()?;
    let resp = client
        .get(format!("https://api.rawg.io/api/games/{game_id}"))
        .query(&[("key", api_key.trim())])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let g: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "rawg".into(),
        message: e.to_string(),
    })?;
    let creator = g
        .get("developers")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|d| d.get("name").and_then(|x| x.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    let generos = g
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let playtime = g
        .get("playtime")
        .and_then(|v| v.as_f64())
        .filter(|p| *p > 0.0);
    Ok(Some(ProviderDetails {
        source: "rawg".to_string(),
        external_id: game_id.to_string(),
        media_type: Some(MediaType::Videojuego),
        title: g.get("name").and_then(|v| v.as_str()).map(String::from),
        year: g
            .get("released")
            .and_then(|v| v.as_str())
            .and_then(super::parse_partial_year),
        creator,
        overview: g
            .get("description_raw")
            .and_then(|v| v.as_str())
            .map(String::from),
        cover_url: g
            .get("background_image")
            .and_then(|v| v.as_str())
            .map(String::from),
        generos,
        hltb_main: playtime,
        public_rating: g.get("rating").and_then(|v| v.as_f64()).map(|r| r * 2.0),
        release_date: g.get("released").and_then(|v| v.as_str()).map(String::from),
        ..Default::default()
    }))
}

async fn igdb_token(client_id: &str, client_secret: &str) -> Result<String> {
    if client_id.trim().is_empty() || client_secret.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan IGDB_CLIENT_ID / IGDB_CLIENT_SECRET".into(),
        ));
    }
    let client = default_http_client()?;
    let resp = client
        .post("https://id.twitch.tv/oauth2/token")
        .query(&[
            ("client_id", client_id.trim()),
            ("client_secret", client_secret.trim()),
            ("grant_type", "client_credentials"),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "igdb".into(),
        message: e.to_string(),
    })?;
    j.get("access_token")
        .and_then(|v| v.as_str())
        .map(String::from)
        .ok_or_else(|| McError::Provider {
            provider: "igdb".into(),
            message: "No se obtuvo token de Twitch".into(),
        })
}

pub async fn igdb_test_connection(client_id: &str, client_secret: &str) -> Result<()> {
    let _ = igdb_token(client_id, client_secret).await?;
    Ok(())
}

pub async fn igdb_search(
    query: &str,
    client_id: &str,
    client_secret: &str,
    limit: usize,
) -> Result<Vec<ProviderSearchResult>> {
    let token = igdb_token(client_id, client_secret).await?;
    let escaped = query.replace('"', "");
    let body = format!(
        "search \"{escaped}\"; fields id,name,first_release_date,summary,rating,cover.image_id; limit {};",
        limit.clamp(1, 20)
    );
    let client = default_http_client()?;
    let resp = client
        .post("https://api.igdb.com/v4/games")
        .header("Client-ID", client_id.trim())
        .bearer_auth(token)
        .body(body)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let arr: Vec<Value> = resp.json().await.map_err(|e| McError::Provider {
        provider: "igdb".into(),
        message: e.to_string(),
    })?;
    let mut out = Vec::new();
    for g in arr {
        let Some(id) = g.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let title = g
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let cover_url = g
            .get("cover")
            .and_then(|c| c.get("image_id"))
            .and_then(|v| v.as_str())
            .map(|cid| format!("https://images.igdb.com/igdb/image/upload/t_cover_big/{cid}.jpg"));
        let year = g
            .get("first_release_date")
            .and_then(|v| v.as_i64())
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .and_then(|dt| dt.format("%Y").to_string().parse::<i64>().ok());
        out.push(ProviderSearchResult {
            source: "igdb".to_string(),
            external_id: id.to_string(),
            media_type: Some(MediaType::Videojuego),
            title,
            original_title: None,
            year,
            creator: None,
            overview: g
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            cover_url,
            public_rating: g.get("rating").and_then(|v| v.as_f64()).map(|r| r / 10.0),
            extra_url: None,
            extra_json: None,
        });
    }
    Ok(out)
}
