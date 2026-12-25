use crate::error::{McError, Result};
use crate::models::{EpisodeData, MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use serde_json::Value;

const TMDB_BASE: &str = "https://api.themoviedb.org/3";
const TMDB_IMG: &str = "https://image.tmdb.org/t/p/w780";

fn auth_request(client: &reqwest::Client, url: &str, api_key: &str) -> reqwest::RequestBuilder {
    let key = api_key.trim();
    if key.starts_with("eyJ") {
        client.get(url).bearer_auth(key)
    } else {
        client.get(url).query(&[("api_key", key)])
    }
}

pub async fn test_connection(api_key: &str) -> Result<()> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta TMDB_API_KEY".into()));
    }
    let client = default_http_client()?;
    let resp = auth_request(&client, &format!("{TMDB_BASE}/configuration"), api_key)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(McError::Provider {
            provider: "tmdb".into(),
            message: format!("HTTP {}", resp.status()),
        })
    }
}

pub async fn search(
    query: &str,
    media_type: MediaType,
    api_key: &str,
    language: &str,
) -> Result<Vec<ProviderSearchResult>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta TMDB_API_KEY".into()));
    }
    let endpoint = match media_type {
        MediaType::Pelicula => "search/movie",
        MediaType::Serie | MediaType::Anime => "search/tv",
        _ => "search/multi",
    };
    let lang = if language.trim().is_empty() {
        "es-ES"
    } else {
        language.trim()
    };
    let client = default_http_client()?;
    let resp = auth_request(&client, &format!("{TMDB_BASE}/{endpoint}"), api_key)
        .query(&[("query", query), ("language", lang)])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tmdb".into(),
        message: e.to_string(),
    })?;

    let mut out = Vec::new();
    if let Some(results) = json.get("results").and_then(|v| v.as_array()) {
        for r in results {
            let Some(id) = r.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let title = r
                .get("title")
                .or_else(|| r.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue;
            }
            let original_title = r
                .get("original_title")
                .or_else(|| r.get("original_name"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let date_str = r
                .get("release_date")
                .or_else(|| r.get("first_air_date"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let cover_url = r
                .get("poster_path")
                .and_then(|v| v.as_str())
                .map(|p| format!("{TMDB_IMG}{p}"));
            let detected_mt = match r.get("media_type").and_then(|v| v.as_str()) {
                Some("tv") => MediaType::Serie,
                Some("movie") => MediaType::Pelicula,
                _ => media_type,
            };
            out.push(ProviderSearchResult {
                source: "tmdb".to_string(),
                external_id: id.to_string(),
                media_type: Some(detected_mt),
                title,
                original_title,
                year: super::parse_partial_year(date_str),
                creator: None,
                overview: r
                    .get("overview")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                cover_url,
                public_rating: r.get("vote_average").and_then(|v| v.as_f64()),
                extra_url: None,
                extra_json: None,
            });
        }
    }
    Ok(out)
}

pub async fn fetch_movie_details(
    tmdb_id: i64,
    api_key: &str,
    language: &str,
) -> Result<Option<ProviderDetails>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta TMDB_API_KEY".into()));
    }
    let lang = if language.trim().is_empty() {
        "es-ES"
    } else {
        language.trim()
    };
    let client = default_http_client()?;
    let resp = auth_request(&client, &format!("{TMDB_BASE}/movie/{tmdb_id}"), api_key)
        .query(&[
            ("language", lang),
            ("append_to_response", "credits,external_ids"),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tmdb".into(),
        message: e.to_string(),
    })?;

    let director = j
        .get("credits")
        .and_then(|c| c.get("crew"))
        .and_then(|v| v.as_array())
        .and_then(|crew| {
            crew.iter()
                .find(|p| p.get("job").and_then(|x| x.as_str()) == Some("Director"))
                .and_then(|p| p.get("name"))
                .and_then(|x| x.as_str())
                .map(String::from)
        });
    let cast = j
        .get("credits")
        .and_then(|c| c.get("cast"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.get("name").and_then(|x| x.as_str()))
                .take(8)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    let generos = j
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|g| g.get("name").and_then(|x| x.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut extra_ids = Vec::new();
    if let Some(imdb) = j
        .get("external_ids")
        .and_then(|e| e.get("imdb_id"))
        .or_else(|| j.get("imdb_id"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        extra_ids.push((
            "imdb".to_string(),
            imdb.to_string(),
            Some(format!("https://www.imdb.com/title/{imdb}/")),
        ));
    }
    let rel_date = j
        .get("release_date")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);
    let saga = j
        .get("belongs_to_collection")
        .and_then(|c| c.get("name"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let coll_id = j
        .get("belongs_to_collection")
        .and_then(|c| c.get("id"))
        .and_then(|v| v.as_i64());

    Ok(Some(ProviderDetails {
        source: "tmdb".to_string(),
        external_id: tmdb_id.to_string(),
        media_type: Some(MediaType::Pelicula),
        title: j.get("title").and_then(|v| v.as_str()).map(String::from),
        original_title: j
            .get("original_title")
            .and_then(|v| v.as_str())
            .map(String::from),
        language: j
            .get("original_language")
            .and_then(|v| v.as_str())
            .map(String::from),
        year: rel_date.as_deref().and_then(super::parse_partial_year),
        creator: director,
        overview: j.get("overview").and_then(|v| v.as_str()).map(String::from),
        cast,
        cover_url: j
            .get("poster_path")
            .and_then(|v| v.as_str())
            .map(|p| format!("{TMDB_IMG}{p}")),
        generos,
        runtime_minutes: j.get("runtime").and_then(|v| v.as_i64()),
        public_rating: j.get("vote_average").and_then(|v| v.as_f64()),
        release_date: rel_date,
        saga,
        tmdb_collection_id: coll_id,
        extra_external_ids: extra_ids,
        ..Default::default()
    }))
}

pub async fn fetch_tv_details(
    tmdb_id: i64,
    api_key: &str,
    language: &str,
) -> Result<Option<ProviderDetails>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta TMDB_API_KEY".into()));
    }
    let lang = if language.trim().is_empty() {
        "es-ES"
    } else {
        language.trim()
    };
    let client = default_http_client()?;
    let resp = auth_request(&client, &format!("{TMDB_BASE}/tv/{tmdb_id}"), api_key)
        .query(&[
            ("language", lang),
            ("append_to_response", "credits,external_ids"),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tmdb".into(),
        message: e.to_string(),
    })?;

    let airing_status =
        j.get("status")
            .and_then(|v| v.as_str())
            .map(|s| match s.to_lowercase().as_str() {
                "returning series" => "airing".to_string(),
                "ended" => "ended".to_string(),
                "canceled" | "cancelled" => "cancelled".to_string(),
                "in production" | "planned" => "renewed".to_string(),
                other => other.to_string(),
            });
    let mut episodes = Vec::new();
    if let Some(seasons) = j.get("seasons").and_then(|v| v.as_array()) {
        for s in seasons {
            let Some(sn) = s.get("season_number").and_then(|v| v.as_i64()) else {
                continue;
            };
            if sn < 0 {
                continue;
            }
            if let Ok(sr) = auth_request(
                &client,
                &format!("{TMDB_BASE}/tv/{tmdb_id}/season/{sn}"),
                api_key,
            )
            .query(&[("language", lang)])
            .send()
            .await
            {
                if let Ok(sj) = sr.json::<Value>().await {
                    if let Some(eps) = sj.get("episodes").and_then(|v| v.as_array()) {
                        for ep in eps {
                            let Some(en) = ep.get("episode_number").and_then(|v| v.as_i64()) else {
                                continue;
                            };
                            episodes.push(EpisodeData {
                                season_number: sn,
                                episode_number: en,
                                name: ep.get("name").and_then(|v| v.as_str()).map(String::from),
                                overview: ep
                                    .get("overview")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                air_date: ep
                                    .get("air_date")
                                    .and_then(|v| v.as_str())
                                    .filter(|x| !x.is_empty())
                                    .map(String::from),
                                runtime_minutes: ep.get("runtime").and_then(|v| v.as_i64()),
                                audio_url: None,
                            });
                        }
                    }
                }
            }
        }
    }
    let mut extra_ids = Vec::new();
    if let Some(imdb) = j
        .get("external_ids")
        .and_then(|e| e.get("imdb_id"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        extra_ids.push((
            "imdb".to_string(),
            imdb.to_string(),
            Some(format!("https://www.imdb.com/title/{imdb}/")),
        ));
    }
    let generos = j
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|g| g.get("name").and_then(|x| x.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let creator = j
        .get("created_by")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| p.get("name").and_then(|x| x.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());
    let first_air = j
        .get("first_air_date")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);

    Ok(Some(ProviderDetails {
        source: "tmdb".to_string(),
        external_id: tmdb_id.to_string(),
        media_type: Some(MediaType::Serie),
        title: j.get("name").and_then(|v| v.as_str()).map(String::from),
        original_title: j
            .get("original_name")
            .and_then(|v| v.as_str())
            .map(String::from),
        language: j
            .get("original_language")
            .and_then(|v| v.as_str())
            .map(String::from),
        year: first_air.as_deref().and_then(super::parse_partial_year),
        creator,
        overview: j.get("overview").and_then(|v| v.as_str()).map(String::from),
        cover_url: j
            .get("poster_path")
            .and_then(|v| v.as_str())
            .map(|p| format!("{TMDB_IMG}{p}")),
        generos,
        runtime_minutes: j
            .get("episode_run_time")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_i64()),
        public_rating: j.get("vote_average").and_then(|v| v.as_f64()),
        airing_status,
        release_date: first_air,
        extra_external_ids: extra_ids,
        episodes,
        ..Default::default()
    }))
}

/// Galería de pósters alternativos desde `/images`.
pub async fn fetch_posters(
    tmdb_id: i64,
    media_type: MediaType,
    api_key: &str,
) -> Result<Vec<String>> {
    if api_key.trim().is_empty() {
        return Err(McError::Validation("Falta TMDB_API_KEY".into()));
    }
    let kind = if media_type == MediaType::Pelicula {
        "movie"
    } else {
        "tv"
    };
    let client = default_http_client()?;
    let resp = auth_request(
        &client,
        &format!("{TMDB_BASE}/{kind}/{tmdb_id}/images"),
        api_key,
    )
    .send()
    .await
    .map_err(|e| McError::Network(e.to_string()))?;
    let j: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "tmdb".into(),
        message: e.to_string(),
    })?;
    let urls = j
        .get("posters")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.get("file_path").and_then(|x| x.as_str()))
                .take(24)
                .map(|fp| format!("{TMDB_IMG}{fp}"))
                .collect()
        })
        .unwrap_or_default();
    Ok(urls)
}
