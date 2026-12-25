use crate::net::default_http_client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HltbTimes {
    pub main_hours: Option<f64>,
    pub extra_hours: Option<f64>,
    pub completionist_hours: Option<f64>,
    pub game_name: Option<String>,
}

struct CachedToken {
    token: String,
    fetched_at: Instant,
}

fn token_cache() -> &'static Mutex<Option<CachedToken>> {
    static CACHE: OnceLock<Mutex<Option<CachedToken>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn parse_hltb_hours(seconds_val: Option<&Value>) -> Option<f64> {
    let secs = seconds_val?.as_f64()?;
    if secs <= 0.0 || !secs.is_finite() {
        return None;
    }
    Some((secs / 3600.0 * 10.0).round() / 10.0)
}

pub fn parse_hltb_search_response(json: &Value) -> Option<HltbTimes> {
    let first = json.get("data")?.as_array()?.first()?;
    Some(HltbTimes {
        main_hours: parse_hltb_hours(first.get("comp_main")),
        extra_hours: parse_hltb_hours(first.get("comp_plus")),
        completionist_hours: parse_hltb_hours(first.get("comp_100")),
        game_name: first
            .get("game_name")
            .and_then(|v| v.as_str())
            .map(String::from),
    })
}

async fn get_finder_token(client: &reqwest::Client) -> Option<String> {
    if let Ok(guard) = token_cache().lock() {
        if let Some(c) = guard.as_ref() {
            if c.fetched_at.elapsed() < Duration::from_secs(1800) {
                return Some(c.token.clone());
            }
        }
    }
    let resp = client
        .get("https://howlongtobeat.com/api/finder/init")
        .header("Referer", "https://howlongtobeat.com/")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().await.ok()?;
    let tok = json.get("token")?.as_str()?.to_string();
    if let Ok(mut guard) = token_cache().lock() {
        *guard = Some(CachedToken {
            token: tok.clone(),
            fetched_at: Instant::now(),
        });
    }
    Some(tok)
}

/// Consulta HowLongToBeat usando el flujo `/api/finder/init` con caché de token y
/// fallback limpio (`Ok(None)`) si el servicio no responde o cambia su API.
pub async fn lookup(game_title: &str) -> Option<HltbTimes> {
    let terms: Vec<&str> = game_title.split_whitespace().collect();
    if terms.is_empty() {
        return None;
    }
    let client = default_http_client().ok()?;
    let token = get_finder_token(&client).await?;
    let payload = json!({
        "searchType": "games",
        "searchTerms": terms,
        "searchPage": 1,
        "size": 5,
        "searchOptions": {
            "games": {
                "userId": 0,
                "platform": "",
                "sortCategory": "popular",
                "rangeCategory": "main",
                "rangeTime": { "min": null, "max": null },
                "gameplay": { "perspective": "", "flow": "", "genre": "", "difficulty": "" },
                "rangeYear": { "min": "", "max": "" },
                "modifier": ""
            },
            "users": { "sortCategory": "postcount" },
            "lists": { "sortCategory": "follows" },
            "filter": "",
            "sort": 0,
            "randomizer": 0
        },
        "useCache": true
    });
    let resp = client
        .post("https://howlongtobeat.com/api/finder")
        .header("Referer", "https://howlongtobeat.com/")
        .header("x-auth-token", token)
        .json(&payload)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().await.ok()?;
    parse_hltb_search_response(&json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hltb_times_and_handles_empty() {
        let sample = json!({
            "data": [{
                "game_name": "Hollow Knight",
                "comp_main": 97200,
                "comp_plus": 151200,
                "comp_100": 234000
            }]
        });
        let t = parse_hltb_search_response(&sample).unwrap();
        assert_eq!(t.main_hours, Some(27.0));
        assert_eq!(t.extra_hours, Some(42.0));
        assert_eq!(t.completionist_hours, Some(65.0));
        assert!(parse_hltb_search_response(&json!({"data": []})).is_none());
    }
}
