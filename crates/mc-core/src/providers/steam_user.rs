use crate::error::{McError, Result};
use crate::net::default_http_client;
use crate::providers::steam_store::vertical_cover_url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamOwnedGame {
    pub app_id: String,
    pub name: String,
    pub playtime_hours: f64,
    pub cover_url: String,
}

pub async fn test_connection(api_key: &str, steam_id: &str) -> Result<()> {
    let _ = fetch_owned_games(api_key, steam_id).await?;
    Ok(())
}

pub async fn fetch_owned_games(api_key: &str, steam_id: &str) -> Result<Vec<SteamOwnedGame>> {
    if api_key.trim().is_empty() || steam_id.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan STEAM_API_KEY o STEAM_ID".into(),
        ));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/")
        .query(&[
            ("key", api_key.trim()),
            ("steamid", steam_id.trim()),
            ("include_appinfo", "1"),
            ("include_played_free_games", "1"),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(McError::Provider {
            provider: "steam".into(),
            message: format!("HTTP {}", resp.status()),
        });
    }
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "steam".into(),
        message: e.to_string(),
    })?;
    let mut out = Vec::new();
    if let Some(games) = j
        .get("response")
        .and_then(|r| r.get("games"))
        .and_then(|v| v.as_array())
    {
        for g in games {
            let Some(app_id) = g.get("appid").and_then(|v| v.as_i64()) else {
                continue;
            };
            let name = g
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mins = g
                .get("playtime_forever")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let id_str = app_id.to_string();
            out.push(SteamOwnedGame {
                cover_url: vertical_cover_url(&id_str),
                app_id: id_str,
                name,
                playtime_hours: (mins / 60.0 * 10.0).round() / 10.0,
            });
        }
    }
    Ok(out)
}

pub async fn fetch_achievements(api_key: &str, steam_id: &str, app_id: &str) -> Option<(i64, i64)> {
    let client = default_http_client().ok()?;
    let resp = client
        .get("https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/")
        .query(&[
            ("key", api_key.trim()),
            ("steamid", steam_id.trim()),
            ("appid", app_id.trim()),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let j: Value = resp.json().await.ok()?;
    let arr = j.get("playerstats")?.get("achievements")?.as_array()?;
    let total = arr.len() as i64;
    let unlocked = arr
        .iter()
        .filter(|a| a.get("achieved").and_then(|v| v.as_i64()) == Some(1))
        .count() as i64;
    Some((unlocked, total))
}
