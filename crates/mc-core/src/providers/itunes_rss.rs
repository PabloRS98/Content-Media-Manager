use crate::error::{McError, Result};
use crate::models::{EpisodeData, MediaType, ProviderSearchResult};
use crate::net::{default_http_client, safe_fetch_text};
use crate::numeros::parse_positive_i64;
use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Cursor;
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedFeed {
    pub title: String,
    pub description: String,
    pub author: Option<String>,
    pub cover_url: Option<String>,
    pub episodes: Vec<EpisodeData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpmlFeed {
    pub title: String,
    pub xml_url: String,
}

fn parse_itunes_duration(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let parts: Vec<i64> = s
            .split(':')
            .filter_map(|p| p.trim().parse::<i64>().ok())
            .collect();
        let secs = match parts.as_slice() {
            [h, m, sec] => h * 3600 + m * 60 + sec,
            [m, sec] => m * 60 + sec,
            _ => return None,
        };
        return Some((secs as f64 / 60.0).ceil() as i64);
    }
    parse_positive_i64(s).map(|secs| (secs as f64 / 60.0).ceil() as i64)
}

fn normalize_pub_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(s) {
        return Some(dt.format("%Y-%m-%d").to_string());
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.format("%Y-%m-%d").to_string());
    }
    if s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        return Some(s[..10].to_string());
    }
    None
}

/// Parsea RSS 2.0 y Atom **sin truncar en 50 episodios**, extrayendo sinopsis y `audio_url`.
pub fn parse_feed_xml(xml: &str) -> Result<ParsedFeed> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut feed = ParsedFeed::default();
    let mut in_item = false;
    let mut current_tag = String::new();

    let mut cur_title = String::new();
    let mut cur_desc = String::new();
    let mut cur_pub: Option<String> = None;
    let mut cur_dur: Option<i64> = None;
    let mut cur_audio: Option<String> = None;
    let mut cur_season: i64 = 1;
    let mut cur_ep_num: Option<i64> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if name == "item" || name == "entry" {
                    in_item = true;
                    cur_title.clear();
                    cur_desc.clear();
                    cur_pub = None;
                    cur_dur = None;
                    cur_audio = None;
                    cur_season = 1;
                    cur_ep_num = None;
                } else if in_item && (name == "enclosure" || name == "link") {
                    let mut href = None;
                    let mut is_audio = name == "enclosure";
                    for attr in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(attr.key.as_ref()).to_lowercase();
                        let v = attr.unescape_value().unwrap_or_default().to_string();
                        if k == "url" || k == "href" {
                            href = Some(v);
                        } else if (k == "type" && v.to_lowercase().contains("audio"))
                            || (k == "rel" && v.eq_ignore_ascii_case("enclosure"))
                        {
                            is_audio = true;
                        }
                    }
                    if is_audio && cur_audio.is_none() {
                        cur_audio = href;
                    }
                } else if !in_item && name == "itunes:image" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"href" {
                            feed.cover_url =
                                Some(attr.unescape_value().unwrap_or_default().to_string());
                        }
                    }
                }
                current_tag = name;
            }
            Ok(Event::Empty(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if in_item && (name == "enclosure" || name == "link") {
                    let mut href = None;
                    let mut is_audio = name == "enclosure";
                    for attr in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(attr.key.as_ref()).to_lowercase();
                        let v = attr.unescape_value().unwrap_or_default().to_string();
                        if k == "url" || k == "href" {
                            href = Some(v);
                        } else if (k == "type" && v.to_lowercase().contains("audio"))
                            || (k == "rel" && v.eq_ignore_ascii_case("enclosure"))
                        {
                            is_audio = true;
                        }
                    }
                    if is_audio && cur_audio.is_none() {
                        cur_audio = href;
                    }
                } else if !in_item && name == "itunes:image" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"href" {
                            feed.cover_url =
                                Some(attr.unescape_value().unwrap_or_default().to_string());
                        }
                    }
                }
            }
            Ok(Event::Text(ref t)) => {
                let txt = t.unescape().unwrap_or_default().to_string();
                if txt.is_empty() {
                    continue;
                }
                if in_item {
                    match current_tag.as_str() {
                        "title" => cur_title.push_str(&txt),
                        "description" | "itunes:summary" | "summary" | "content"
                        | "content:encoded"
                            if cur_desc.is_empty() || txt.len() > cur_desc.len() =>
                        {
                            cur_desc = txt;
                        }
                        "pubdate" | "published" | "updated" => {
                            if cur_pub.is_none() {
                                cur_pub = normalize_pub_date(&txt);
                            }
                        }
                        "itunes:duration" => cur_dur = parse_itunes_duration(&txt),
                        "itunes:season" => {
                            if let Ok(s) = txt.trim().parse::<i64>() {
                                cur_season = s.max(1);
                            }
                        }
                        "itunes:episode" => {
                            cur_ep_num = txt.trim().parse::<i64>().ok().filter(|n| *n > 0);
                        }
                        _ => {}
                    }
                } else {
                    match current_tag.as_str() {
                        "title" if feed.title.is_empty() => feed.title = txt,
                        "description" | "subtitle" if feed.description.is_empty() => {
                            feed.description = txt
                        }
                        "itunes:author" | "author" | "name" if feed.author.is_none() => {
                            feed.author = Some(txt)
                        }
                        "url"
                            if feed.cover_url.is_none()
                                && (txt.starts_with("http://") || txt.starts_with("https://")) =>
                        {
                            feed.cover_url = Some(txt);
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(ref c)) => {
                let txt = String::from_utf8_lossy(c.as_ref()).to_string();
                if in_item {
                    match current_tag.as_str() {
                        "title" => cur_title.push_str(&txt),
                        "description" | "itunes:summary" | "summary" | "content"
                        | "content:encoded"
                            if cur_desc.is_empty() || txt.len() > cur_desc.len() =>
                        {
                            cur_desc = txt;
                        }
                        _ => {}
                    }
                } else if current_tag == "description" && feed.description.is_empty() {
                    feed.description = txt;
                }
            }
            Ok(Event::End(ref e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if name == "item" || name == "entry" {
                    in_item = false;
                    let ep_num = cur_ep_num.unwrap_or((feed.episodes.len() + 1) as i64);
                    feed.episodes.push(EpisodeData {
                        season_number: cur_season,
                        episode_number: ep_num,
                        name: Some(cur_title.trim().to_string()).filter(|s| !s.is_empty()),
                        overview: cur_desc.trim().to_string(),
                        air_date: cur_pub.take(),
                        runtime_minutes: cur_dur.take(),
                        audio_url: cur_audio.take(),
                    });
                }
                current_tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(McError::ImportExport(format!("Error XML feed: {e}"))),
            _ => {}
        }
        buf.clear();
    }

    Ok(feed)
}

pub async fn fetch_and_parse_feed(url: &str) -> Result<ParsedFeed> {
    let xml = safe_fetch_text(url, 15 * 1024 * 1024, Duration::from_secs(20)).await?;
    parse_feed_xml(&xml)
}

pub fn parse_opml(xml: &str) -> Result<Vec<OpmlFeed>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut out = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                if e.name().as_ref().eq_ignore_ascii_case(b"outline") {
                    let mut title = String::new();
                    let mut text = String::new();
                    let mut xml_url = String::new();
                    for attr in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(attr.key.as_ref()).to_lowercase();
                        let v = attr.unescape_value().unwrap_or_default().to_string();
                        match k.as_str() {
                            "title" => title = v,
                            "text" => text = v,
                            "xmlurl" => xml_url = v,
                            _ => {}
                        }
                    }
                    if !xml_url.trim().is_empty() {
                        out.push(OpmlFeed {
                            title: if !title.is_empty() { title } else { text },
                            xml_url,
                        });
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(McError::ImportExport(format!("Error OPML: {e}"))),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

pub fn generate_opml(feeds: &[OpmlFeed]) -> Result<String> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    let mut opml = BytesStart::new("opml");
    opml.push_attribute(("version", "2.0"));
    writer
        .write_event(Event::Start(opml))
        .map_err(|e| McError::Internal(e.to_string()))?;

    writer
        .write_event(Event::Start(BytesStart::new("head")))
        .map_err(|e| McError::Internal(e.to_string()))?;
    writer
        .write_event(Event::Start(BytesStart::new("title")))
        .map_err(|e| McError::Internal(e.to_string()))?;
    writer
        .write_event(Event::Text(quick_xml::events::BytesText::new(
            "Media Catalog Podcasts",
        )))
        .map_err(|e| McError::Internal(e.to_string()))?;
    writer
        .write_event(Event::End(BytesEnd::new("title")))
        .map_err(|e| McError::Internal(e.to_string()))?;
    writer
        .write_event(Event::End(BytesEnd::new("head")))
        .map_err(|e| McError::Internal(e.to_string()))?;

    writer
        .write_event(Event::Start(BytesStart::new("body")))
        .map_err(|e| McError::Internal(e.to_string()))?;
    for f in feeds {
        let mut outline = BytesStart::new("outline");
        outline.push_attribute(("type", "rss"));
        outline.push_attribute(("text", f.title.as_str()));
        outline.push_attribute(("title", f.title.as_str()));
        outline.push_attribute(("xmlUrl", f.xml_url.as_str()));
        writer
            .write_event(Event::Empty(outline))
            .map_err(|e| McError::Internal(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("body")))
        .map_err(|e| McError::Internal(e.to_string()))?;
    writer
        .write_event(Event::End(BytesEnd::new("opml")))
        .map_err(|e| McError::Internal(e.to_string()))?;

    Ok(String::from_utf8_lossy(&writer.into_inner().into_inner()).to_string())
}

pub async fn search_itunes(query: &str, limit: usize) -> Result<Vec<ProviderSearchResult>> {
    let client = default_http_client()?;
    let resp = client
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", query),
            ("media", "podcast"),
            ("limit", &limit.clamp(1, 25).to_string()),
        ])
        .send()
        .await
        .map_err(|e| McError::Network(e.to_string()))?;
    let json: Value = resp.json().await.map_err(|e| McError::Provider {
        provider: "itunes".into(),
        message: e.to_string(),
    })?;
    let mut out = Vec::new();
    if let Some(arr) = json.get("results").and_then(|v| v.as_array()) {
        for r in arr {
            let id = r
                .get("collectionId")
                .and_then(|v| v.as_i64())
                .map(|n| n.to_string())
                .unwrap_or_default();
            let title = r
                .get("collectionName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || title.is_empty() {
                continue;
            }
            out.push(ProviderSearchResult {
                source: "itunes".to_string(),
                external_id: id,
                media_type: Some(MediaType::Podcast),
                title,
                original_title: None,
                year: r
                    .get("releaseDate")
                    .and_then(|v| v.as_str())
                    .and_then(super::parse_partial_year),
                creator: r
                    .get("artistName")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                overview: String::new(),
                cover_url: r
                    .get("artworkUrl600")
                    .or_else(|| r.get("artworkUrl100"))
                    .and_then(|v| v.as_str())
                    .map(String::from),
                public_rating: None,
                extra_url: r.get("feedUrl").and_then(|v| v.as_str()).map(String::from),
                extra_json: None,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_with_more_than_50_episodes() {
        let mut items = String::new();
        for i in 1..=75 {
            items.push_str(&format!(
                r#"<item>
                    <title>Ep {i}</title>
                    <description>Sinopsis episodio {i}</description>
                    <pubDate>Mon, 01 Jan 2024 10:00:00 GMT</pubDate>
                    <itunes:duration>42:10</itunes:duration>
                    <enclosure url="https://cdn.example.com/ep{i}.mp3" type="audio/mpeg" />
                </item>"#
            ));
        }
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
              <channel>
                <title>Mi Podcast</title>
                <description>Desc</description>
                <itunes:author>Autor</itunes:author>
                <itunes:image href="https://cdn.example.com/cover.jpg"/>
                {items}
              </channel>
            </rss>"#
        );
        let feed = parse_feed_xml(&xml).unwrap();
        assert_eq!(feed.title, "Mi Podcast");
        assert_eq!(feed.episodes.len(), 75);
        assert_eq!(
            feed.episodes[0].audio_url.as_deref(),
            Some("https://cdn.example.com/ep1.mp3")
        );
        assert_eq!(feed.episodes[74].overview, "Sinopsis episodio 75");
        assert_eq!(feed.episodes[0].runtime_minutes, Some(43));
    }

    #[test]
    fn parses_atom_feed() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Atom Pod</title>
          <entry>
            <title>Episodio Atom</title>
            <summary>Resumen Atom</summary>
            <published>2025-02-10T12:00:00Z</published>
            <link rel="enclosure" type="audio/mpeg" href="https://cdn.example.com/atom1.mp3"/>
          </entry>
        </feed>"#;
        let feed = parse_feed_xml(xml).unwrap();
        assert_eq!(feed.title, "Atom Pod");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(
            feed.episodes[0].audio_url.as_deref(),
            Some("https://cdn.example.com/atom1.mp3")
        );
        assert_eq!(feed.episodes[0].air_date.as_deref(), Some("2025-02-10"));
    }

    #[test]
    fn opml_roundtrip() {
        let feeds = vec![
            OpmlFeed {
                title: "Pod A".into(),
                xml_url: "https://a.example/feed.xml".into(),
            },
            OpmlFeed {
                title: "Pod B".into(),
                xml_url: "https://b.example/rss".into(),
            },
        ];
        let xml = generate_opml(&feeds).unwrap();
        let parsed = parse_opml(&xml).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].title, "Pod A");
        assert_eq!(parsed[1].xml_url, "https://b.example/rss");
    }
}
