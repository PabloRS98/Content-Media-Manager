use crate::error::{McError, Result};
use crate::models::{MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use serde_json::Value;

pub async fn search(query: &str, api_key: &str, limit: usize) -> Result<Vec<ProviderSearchResult>> {
    let client = default_http_client()?;
    let max_res = limit.clamp(1, 40).to_string();
    let mut params = vec![("q", query.to_string()), ("maxResults", max_res)];
    if !api_key.trim().is_empty() {
        params.push(("key", api_key.trim().to_string()));
    }
    let resp = client
        .get("https://www.googleapis.com/books/v1/volumes")
        .query(&params)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(McError::Provider {
            provider: "google_books".into(),
            message: format!("HTTP {}", resp.status()),
        });
    }
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "google_books".into(),
        message: e.to_string(),
    })?;
    Ok(parse_search_json(&json))
}

pub fn parse_search_json(json: &Value) -> Vec<ProviderSearchResult> {
    let mut out = Vec::new();
    if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
        for item in items {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let Some(vi) = item.get("volumeInfo") else {
                continue;
            };
            let title = vi
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || title.is_empty() {
                continue;
            }
            let creator = vi
                .get("authors")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty());
            let year = vi
                .get("publishedDate")
                .and_then(|v| v.as_str())
                .and_then(super::parse_partial_year);
            let cover_url = vi
                .get("imageLinks")
                .and_then(|il| il.get("thumbnail").or_else(|| il.get("smallThumbnail")))
                .and_then(|v| v.as_str())
                .map(|s| s.replace("http://", "https://"));
            let overview = vi
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            out.push(ProviderSearchResult {
                source: "google_books".to_string(),
                external_id: id.to_string(),
                media_type: Some(MediaType::Libro),
                title,
                original_title: None,
                year,
                creator,
                overview,
                cover_url,
                public_rating: vi
                    .get("averageRating")
                    .and_then(|v| v.as_f64())
                    .map(|r| r * 2.0),
                extra_url: vi
                    .get("infoLink")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                extra_json: None,
            });
        }
    }
    out
}

pub fn parse_details_json(json: &Value) -> Option<ProviderDetails> {
    let id = json.get("id")?.as_str()?;
    let vi = json.get("volumeInfo")?;
    let isbn = vi
        .get("industryIdentifiers")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|x| x.get("type").and_then(|t| t.as_str()) == Some("ISBN_13"))
                .or_else(|| arr.first())
        })
        .and_then(|x| x.get("identifier"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cover_url = vi
        .get("imageLinks")
        .and_then(|il| il.get("large").or_else(|| il.get("thumbnail")))
        .and_then(|v| v.as_str())
        .map(|s| s.replace("http://", "https://"));
    let generos = vi
        .get("categories")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Some(ProviderDetails {
        source: "google_books".to_string(),
        external_id: id.to_string(),
        media_type: Some(MediaType::Libro),
        title: vi.get("title").and_then(|v| v.as_str()).map(String::from),
        language: vi
            .get("language")
            .and_then(|v| v.as_str())
            .map(String::from),
        year: vi
            .get("publishedDate")
            .and_then(|v| v.as_str())
            .and_then(super::parse_partial_year),
        creator: vi
            .get("authors")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty()),
        overview: vi
            .get("description")
            .and_then(|v| v.as_str())
            .map(String::from),
        cover_url,
        generos,
        page_count: vi.get("pageCount").and_then(|v| v.as_i64()),
        isbn,
        publisher: vi
            .get("publisher")
            .and_then(|v| v.as_str())
            .map(String::from),
        public_rating: vi
            .get("averageRating")
            .and_then(|v| v.as_f64())
            .map(|r| r * 2.0),
        ..Default::default()
    })
}

pub async fn fetch_details(volume_id: &str, api_key: &str) -> Result<Option<ProviderDetails>> {
    let client = default_http_client()?;
    let mut req = client.get(format!(
        "https://www.googleapis.com/books/v1/volumes/{volume_id}"
    ));
    if !api_key.trim().is_empty() {
        req = req.query(&[("key", api_key.trim())]);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "google_books".into(),
        message: e.to_string(),
    })?;
    Ok(parse_details_json(&json))
}
