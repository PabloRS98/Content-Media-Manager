use crate::error::{McError, Result};
use crate::models::{MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;

const ANILIST_ENDPOINT: &str = "https://graphql.anilist.co";

fn strip_html(input: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
        .replace_all(input, "")
        .trim()
        .to_string()
}

pub fn parse_media_search(json: &Value, media_type: MediaType) -> Vec<ProviderSearchResult> {
    let mut out = Vec::new();
    let Some(items) = json
        .get("data")
        .and_then(|d| d.get("Page"))
        .and_then(|p| p.get("media"))
        .and_then(|m| m.as_array())
    else {
        return out;
    };
    for m in items {
        let Some(id) = m.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let t_obj = m.get("title");
        let title_en = t_obj
            .and_then(|t| t.get("english"))
            .and_then(|v| v.as_str());
        let title_romaji = t_obj.and_then(|t| t.get("romaji")).and_then(|v| v.as_str());
        let title_native = t_obj.and_then(|t| t.get("native")).and_then(|v| v.as_str());
        let title = title_en
            .or(title_romaji)
            .or(title_native)
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        let overview = m
            .get("description")
            .and_then(|v| v.as_str())
            .map(strip_html)
            .unwrap_or_default();
        let cover_url = m
            .get("coverImage")
            .and_then(|c| c.get("extraLarge").or_else(|| c.get("large")))
            .and_then(|v| v.as_str())
            .map(String::from);
        let public_rating = m
            .get("averageScore")
            .and_then(|v| v.as_f64())
            .map(|s| s / 10.0);
        out.push(ProviderSearchResult {
            source: "anilist".to_string(),
            external_id: id.to_string(),
            media_type: Some(media_type),
            title,
            original_title: title_native.or(title_romaji).map(String::from),
            year: m.get("seasonYear").and_then(|v| v.as_i64()).or_else(|| {
                m.get("startDate")
                    .and_then(|d| d.get("year"))
                    .and_then(|v| v.as_i64())
            }),
            creator: None,
            overview,
            cover_url,
            public_rating,
            extra_url: m.get("siteUrl").and_then(|v| v.as_str()).map(String::from),
            extra_json: Some(json!({
                "romaji": title_romaji,
                "english": title_en,
                "native": title_native,
                "episodes": m.get("episodes"),
                "chapters": m.get("chapters"),
                "volumes": m.get("volumes"),
            })),
        });
    }
    out
}

pub fn parse_media_details(json: &Value, media_type: MediaType) -> Option<ProviderDetails> {
    let m = json.get("data")?.get("Media")?;
    let id = m.get("id")?.as_i64()?;
    let t_obj = m.get("title");
    let title = t_obj
        .and_then(|t| {
            t.get("english")
                .or_else(|| t.get("romaji"))
                .or_else(|| t.get("native"))
        })
        .and_then(|v| v.as_str())
        .map(String::from);
    let original_title = t_obj
        .and_then(|t| t.get("native").or_else(|| t.get("romaji")))
        .and_then(|v| v.as_str())
        .map(String::from);
    let airing_status = m.get("status").and_then(|v| v.as_str()).map(|s| match s {
        "RELEASING" => "airing".to_string(),
        "FINISHED" => "ended".to_string(),
        "NOT_YET_RELEASED" => "upcoming".to_string(),
        "CANCELLED" => "cancelled".to_string(),
        other => other.to_lowercase(),
    });
    let generos = m
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let (progress_total, progress_unit, volumes_total) = if media_type == MediaType::Manga {
        (
            m.get("chapters").and_then(|v| v.as_f64()),
            Some("capítulos".to_string()),
            m.get("volumes").and_then(|v| v.as_i64()),
        )
    } else {
        (
            m.get("episodes").and_then(|v| v.as_f64()),
            Some("episodios".to_string()),
            None,
        )
    };
    let saga = m
        .get("relations")
        .and_then(|r| r.get("edges"))
        .and_then(|v| v.as_array())
        .and_then(|edges| {
            edges.iter().find_map(|e| {
                let rel = e.get("relationType").and_then(|v| v.as_str()).unwrap_or("");
                if rel == "PARENT" || rel == "PREQUEL" {
                    e.get("node")
                        .and_then(|n| n.get("title"))
                        .and_then(|t| t.get("english").or_else(|| t.get("romaji")))
                        .and_then(|v| v.as_str())
                        .map(String::from)
                } else {
                    None
                }
            })
        });
    Some(ProviderDetails {
        source: "anilist".to_string(),
        external_id: id.to_string(),
        media_type: Some(media_type),
        title,
        original_title,
        year: m.get("seasonYear").and_then(|v| v.as_i64()).or_else(|| {
            m.get("startDate")
                .and_then(|d| d.get("year"))
                .and_then(|v| v.as_i64())
        }),
        overview: m
            .get("description")
            .and_then(|v| v.as_str())
            .map(strip_html),
        cover_url: m
            .get("coverImage")
            .and_then(|c| c.get("extraLarge").or_else(|| c.get("large")))
            .and_then(|v| v.as_str())
            .map(String::from),
        generos,
        runtime_minutes: m.get("duration").and_then(|v| v.as_i64()),
        volumes_total,
        progress_total,
        progress_unit,
        public_rating: m
            .get("averageScore")
            .and_then(|v| v.as_f64())
            .map(|s| s / 10.0),
        airing_status,
        saga,
        ..Default::default()
    })
}

pub async fn search(
    query: &str,
    media_type: MediaType,
    limit: usize,
) -> Result<Vec<ProviderSearchResult>> {
    let gql_type = if media_type == MediaType::Manga {
        "MANGA"
    } else {
        "ANIME"
    };
    let body = json!({
        "query": r#"
        query ($search: String, $type: MediaType, $perPage: Int) {
          Page(perPage: $perPage) {
            media(search: $search, type: $type) {
              id
              siteUrl
              title { romaji english native }
              description
              seasonYear
              startDate { year }
              episodes
              chapters
              volumes
              averageScore
              coverImage { large extraLarge }
            }
          }
        }"#,
        "variables": { "search": query, "type": gql_type, "perPage": limit.clamp(1, 25) }
    });
    let client = default_http_client()?;
    let resp = client
        .post(ANILIST_ENDPOINT)
        .json(&body)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "anilist".into(),
        message: e.to_string(),
    })?;
    Ok(parse_media_search(&json, media_type))
}

pub async fn fetch_details(id: i64, media_type: MediaType) -> Result<Option<ProviderDetails>> {
    let gql_type = if media_type == MediaType::Manga {
        "MANGA"
    } else {
        "ANIME"
    };
    let body = json!({
        "query": r#"
        query ($id: Int, $type: MediaType) {
          Media(id: $id, type: $type) {
            id
            title { romaji english native }
            description
            seasonYear
            startDate { year }
            status
            episodes
            chapters
            volumes
            duration
            genres
            averageScore
            coverImage { large extraLarge }
            relations {
              edges {
                relationType
                node { title { romaji english } }
              }
            }
          }
        }"#,
        "variables": { "id": id, "type": gql_type }
    });
    let client = default_http_client()?;
    let resp = client
        .post(ANILIST_ENDPOINT)
        .json(&body)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "anilist".into(),
        message: e.to_string(),
    })?;
    Ok(parse_media_details(&json, media_type))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_anilist_anime_and_manga() {
        let sample = json!({
            "data": {
                "Page": {
                    "media": [{
                        "id": 21,
                        "siteUrl": "https://anilist.co/anime/21",
                        "title": { "romaji": "ONE PIECE", "english": "One Piece", "native": "ワンピース" },
                        "description": "<b>Pirates</b> adventure.",
                        "seasonYear": 1999,
                        "episodes": 1100,
                        "averageScore": 87,
                        "coverImage": { "extraLarge": "https://img.anilist.co/21.jpg" }
                    }]
                }
            }
        });
        let res = parse_media_search(&sample, MediaType::Anime);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].title, "One Piece");
        assert_eq!(res[0].original_title.as_deref(), Some("ワンピース"));
        assert_eq!(res[0].public_rating, Some(8.7));
        assert_eq!(res[0].overview, "Pirates adventure.");
    }
}
