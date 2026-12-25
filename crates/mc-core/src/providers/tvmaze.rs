use crate::error::{McError, Result};
use crate::models::{EpisodeData, MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

fn strip_html(input: &str) -> String {
    static RE_TAG: OnceLock<Regex> = OnceLock::new();
    let re = RE_TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    re.replace_all(input, "").trim().to_string()
}

pub fn parse_search_json(json: &Value) -> Vec<ProviderSearchResult> {
    let mut out = Vec::new();
    let Some(arr) = json.as_array() else {
        return out;
    };
    for entry in arr {
        let Some(show) = entry.get("show") else {
            continue;
        };
        let Some(id) = show.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let title = show
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        let year = show
            .get("premiered")
            .and_then(|v| v.as_str())
            .and_then(super::parse_partial_year);
        let overview = show
            .get("summary")
            .and_then(|v| v.as_str())
            .map(strip_html)
            .unwrap_or_default();
        let cover_url = show
            .get("image")
            .and_then(|i| i.get("original").or_else(|| i.get("medium")))
            .and_then(|v| v.as_str())
            .map(String::from);
        let public_rating = show
            .get("rating")
            .and_then(|r| r.get("average"))
            .and_then(|v| v.as_f64());
        out.push(ProviderSearchResult {
            source: "tvmaze".to_string(),
            external_id: id.to_string(),
            media_type: Some(MediaType::Serie),
            title,
            original_title: None,
            year,
            creator: None,
            overview,
            cover_url,
            public_rating,
            extra_url: show.get("url").and_then(|v| v.as_str()).map(String::from),
            extra_json: None,
        });
    }
    out
}

pub fn parse_show_with_episodes_json(json: &Value) -> Option<ProviderDetails> {
    let id = json.get("id")?.as_i64()?;
    let mut extra_ids = Vec::new();
    if let Some(imdb) = json
        .get("externals")
        .and_then(|e| e.get("imdb"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        extra_ids.push((
            "imdb".to_string(),
            imdb.to_string(),
            Some(format!("https://www.imdb.com/title/{imdb}/")),
        ));
    }
    if let Some(tvdb) = json
        .get("externals")
        .and_then(|e| e.get("thetvdb"))
        .and_then(|v| v.as_i64())
    {
        extra_ids.push(("tvdb".to_string(), tvdb.to_string(), None));
    }

    let airing_status =
        json.get("status")
            .and_then(|v| v.as_str())
            .map(|s| match s.to_lowercase().as_str() {
                "running" => "airing".to_string(),
                "ended" => "ended".to_string(),
                "to be determined" | "in development" => "renewed".to_string(),
                other => other.to_string(),
            });

    let mut episodes = Vec::new();
    if let Some(eps) = json
        .get("_embedded")
        .and_then(|e| e.get("episodes"))
        .and_then(|v| v.as_array())
    {
        for ep in eps {
            let season = ep.get("season").and_then(|v| v.as_i64()).unwrap_or(1);
            let number = ep.get("number").and_then(|v| v.as_i64()).unwrap_or(0);
            if number <= 0 {
                continue;
            }
            episodes.push(EpisodeData {
                season_number: season,
                episode_number: number,
                name: ep.get("name").and_then(|v| v.as_str()).map(String::from),
                overview: ep
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(strip_html)
                    .unwrap_or_default(),
                air_date: ep
                    .get("airdate")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from),
                runtime_minutes: ep.get("runtime").and_then(|v| v.as_i64()),
                audio_url: None,
            });
        }
    }

    let generos = json
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    Some(ProviderDetails {
        source: "tvmaze".to_string(),
        external_id: id.to_string(),
        media_type: Some(MediaType::Serie),
        title: json.get("name").and_then(|v| v.as_str()).map(String::from),
        language: json
            .get("language")
            .and_then(|v| v.as_str())
            .map(String::from),
        year: json
            .get("premiered")
            .and_then(|v| v.as_str())
            .and_then(super::parse_partial_year),
        overview: json.get("summary").and_then(|v| v.as_str()).map(strip_html),
        cover_url: json
            .get("image")
            .and_then(|i| i.get("original").or_else(|| i.get("medium")))
            .and_then(|v| v.as_str())
            .map(String::from),
        generos,
        runtime_minutes: json.get("averageRuntime").and_then(|v| v.as_i64()),
        public_rating: json
            .get("rating")
            .and_then(|r| r.get("average"))
            .and_then(|v| v.as_f64()),
        airing_status,
        extra_external_ids: extra_ids,
        episodes,
        ..Default::default()
    })
}

pub async fn search(query: &str) -> Result<Vec<ProviderSearchResult>> {
    let client = default_http_client()?;
    let resp = client
        .get("https://api.tvmaze.com/search/shows")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tvmaze".into(),
        message: e.to_string(),
    })?;
    Ok(parse_search_json(&json))
}

pub async fn fetch_details(show_id: &str) -> Result<Option<ProviderDetails>> {
    let client = default_http_client()?;
    let resp = client
        .get(format!("https://api.tvmaze.com/shows/{show_id}"))
        .query(&[("embed", "episodes")])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tvmaze".into(),
        message: e.to_string(),
    })?;
    Ok(parse_show_with_episodes_json(&json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tvmaze_show_and_episodes() {
        let sample = serde_json::json!({
            "id": 169,
            "name": "Breaking Bad",
            "status": "Ended",
            "premiered": "2008-01-20",
            "genres": ["Drama", "Crime"],
            "summary": "<p>A chemistry teacher.</p>",
            "rating": {"average": 9.2},
            "externals": {"imdb": "tt0903747", "thetvdb": 81189},
            "_embedded": {
                "episodes": [
                    {"season": 1, "number": 1, "name": "Pilot", "airdate": "2008-01-20", "runtime": 58, "summary": "<p>Intro</p>"},
                    {"season": 1, "number": 2, "name": "Cat's in the Bag...", "airdate": "2008-01-27", "runtime": 48, "summary": ""}
                ]
            }
        });
        let det = parse_show_with_episodes_json(&sample).unwrap();
        assert_eq!(det.title.as_deref(), Some("Breaking Bad"));
        assert_eq!(det.airing_status.as_deref(), Some("ended"));
        assert_eq!(det.episodes.len(), 2);
        assert_eq!(det.overview.as_deref(), Some("A chemistry teacher."));
        assert_eq!(det.extra_external_ids.len(), 2);
    }
}
