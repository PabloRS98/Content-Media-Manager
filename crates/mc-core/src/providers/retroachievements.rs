use crate::error::{McError, Result};
use crate::net::default_http_client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaGameProgress {
    pub game_id: String,
    pub title: String,
    pub console: String,
    pub unlocked: i64,
    pub total: i64,
}

pub async fn test_connection(user: &str, api_key: &str) -> Result<()> {
    if user.trim().is_empty() || api_key.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan RETROACHIEVEMENTS_USER o RETROACHIEVEMENTS_KEY".into(),
        ));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://retroachievements.org/API/API_GetUserSummary.php")
        .query(&[("u", user.trim()), ("y", api_key.trim()), ("g", "1")])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "retroachievements".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

pub async fn fetch_recent_games(user: &str, api_key: &str) -> Result<Vec<RaGameProgress>> {
    if user.trim().is_empty() || api_key.trim().is_empty() {
        return Err(McError::Validation(
            "Faltan RETROACHIEVEMENTS_USER o RETROACHIEVEMENTS_KEY".into(),
        ));
    }
    let client = default_http_client()?;
    let resp = client
        .get("https://retroachievements.org/API/API_GetUserRecentlyPlayedGames.php")
        .query(&[("u", user.trim()), ("y", api_key.trim()), ("c", "20")])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let arr: Vec<Value> = resp.json().await.map_err(|e| McError::Provider {
        provider: "retroachievements".into(),
        message: e.to_string(),
    })?;
    let out = arr
        .into_iter()
        .map(|g| RaGameProgress {
            game_id: g
                .get("GameID")
                .and_then(|v| v.as_i64())
                .map(|n| n.to_string())
                .unwrap_or_default(),
            title: g
                .get("Title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            console: g
                .get("ConsoleName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            unlocked: g.get("NumAchieved").and_then(|v| v.as_i64()).unwrap_or(0),
            total: g
                .get("NumPossibleAchievements")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        })
        .collect();
    Ok(out)
}
