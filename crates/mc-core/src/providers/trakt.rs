use crate::error::{McError, Result};
use crate::net::default_http_client;
use serde_json::Value;

pub async fn test_connection(client_id: &str, access_token: &str) -> Result<()> {
    if client_id.trim().is_empty() || access_token.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan TRAKT_CLIENT_ID o TRAKT_ACCESS_TOKEN".into(),
        ));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://api.trakt.tv/users/settings")
        .header("trakt-api-version", "2")
        .header("trakt-api-key", client_id.trim())
        .bearer_auth(access_token.trim())
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "trakt".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

pub async fn fetch_watched_movies(client_id: &str, access_token: &str) -> Result<Vec<Value>> {
    let client = default_http_client()?;
    let resp = client
        .get("https://api.trakt.tv/sync/watched/movies")
        .header("trakt-api-version", "2")
        .header("trakt-api-key", client_id.trim())
        .bearer_auth(access_token.trim())
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    resp.json::<Vec<Value>>()
        .await
        .map_err(|e| McError::Provider {
            provider: "trakt".into(),
            message: e.to_string(),
        })
}
