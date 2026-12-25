use crate::error::{McError, Result};
use crate::models::{MediaType, ProviderDetails, ProviderSearchResult};
use crate::net::default_http_client;
use serde_json::Value;

pub async fn search(query: &str, limit: usize) -> Result<Vec<ProviderSearchResult>> {
    let client = default_http_client()?;
    let resp = client
        .get("https://openlibrary.org/search.json")
        .query(&[("q", query), ("limit", &limit.to_string())])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "openlibrary".into(),
        message: e.to_string(),
    })?;

    let mut out = Vec::new();
    if let Some(docs) = json.get("docs").and_then(|v| v.as_array()) {
        for d in docs.iter().take(limit) {
            let key = d
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_start_matches("/works/");
            if key.is_empty() {
                continue;
            }
            let title = d
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue;
            }
            let creator = d
                .get("author_name")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .take(3)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty());
            let cover_url = d
                .get("cover_i")
                .and_then(|v| v.as_i64())
                .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"));
            out.push(ProviderSearchResult {
                source: "openlibrary".to_string(),
                external_id: key.to_string(),
                media_type: Some(MediaType::Libro),
                title,
                original_title: None,
                year: d.get("first_publish_year").and_then(|v| v.as_i64()),
                creator,
                overview: String::new(),
                cover_url,
                public_rating: d.get("ratings_average").and_then(|v| v.as_f64()),
                extra_url: Some(format!("https://openlibrary.org/works/{key}")),
                extra_json: None,
            });
        }
    }
    Ok(out)
}

pub async fn fetch_by_isbn(isbn: &str) -> Result<Option<ProviderDetails>> {
    let client = default_http_client()?;
    let url = format!("https://openlibrary.org/isbn/{isbn}.json");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "openlibrary".into(),
        message: e.to_string(),
    })?;
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cover_url = json
        .get("covers")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_i64())
        .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"));
    let publisher = json
        .get("publishers")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let year = json
        .get("publish_date")
        .and_then(|v| v.as_str())
        .and_then(super::parse_partial_year);
    Ok(Some(ProviderDetails {
        source: "openlibrary".to_string(),
        external_id: isbn.to_string(),
        media_type: Some(MediaType::Libro),
        title,
        year,
        page_count: json.get("number_of_pages").and_then(|v| v.as_i64()),
        isbn: Some(isbn.to_string()),
        publisher,
        cover_url,
        ..Default::default()
    }))
}
