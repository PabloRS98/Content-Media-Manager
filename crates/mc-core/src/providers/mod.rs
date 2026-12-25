pub mod anilist;
pub mod googlebooks;
pub mod hltb;
pub mod igdb_rawg;
pub mod itunes_rss;
pub mod openlibrary;
pub mod retroachievements;
pub mod steam_store;
pub mod steam_user;
pub mod telegram;
pub mod tmdb;
pub mod trakt;
pub mod tvmaze;
pub mod wikipedia;

use crate::models::MediaType;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DetectedInput {
    Isbn { isbn: String },
    Imdb { id: String },
    Tmdb { media_type: MediaType, id: String },
    Steam { app_id: String },
    AniList { media_type: MediaType, id: String },
    RssUrl { url: String },
    Text { query: String },
}

fn clean_isbn(raw: &str) -> Option<String> {
    let digits: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == 'X' || *c == 'x')
        .collect();
    if digits.len() == 10
        || (digits.len() == 13 && (digits.starts_with("978") || digits.starts_with("979")))
    {
        Some(digits.to_uppercase())
    } else {
        None
    }
}

/// Detector inteligente para la paleta `Ctrl+K`: ISBN-10/13, URL RSS/Atom,
/// URL/ID IMDb, URL TMDB, URL Steam `/app/<id>`, URL AniList o texto libre.
pub fn detect_input(raw: &str) -> DetectedInput {
    let s = raw.trim();
    if s.is_empty() {
        return DetectedInput::Text {
            query: String::new(),
        };
    }

    static RE_IMDB: OnceLock<Regex> = OnceLock::new();
    static RE_TMDB: OnceLock<Regex> = OnceLock::new();
    static RE_STEAM: OnceLock<Regex> = OnceLock::new();
    static RE_ANILIST: OnceLock<Regex> = OnceLock::new();

    let re_imdb = RE_IMDB.get_or_init(|| Regex::new(r"(?i)\b(tt\d{6,10})\b").unwrap());
    let re_tmdb =
        RE_TMDB.get_or_init(|| Regex::new(r"(?i)themoviedb\.org/(movie|tv)/(\d+)").unwrap());
    let re_steam =
        RE_STEAM.get_or_init(|| Regex::new(r"(?i)store\.steampowered\.com/app/(\d+)").unwrap());
    let re_anilist =
        RE_ANILIST.get_or_init(|| Regex::new(r"(?i)anilist\.co/(anime|manga)/(\d+)").unwrap());

    if let Some(caps) = re_tmdb.captures(s) {
        let mt = if caps[1].eq_ignore_ascii_case("tv") {
            MediaType::Serie
        } else {
            MediaType::Pelicula
        };
        return DetectedInput::Tmdb {
            media_type: mt,
            id: caps[2].to_string(),
        };
    }
    if let Some(caps) = re_steam.captures(s) {
        return DetectedInput::Steam {
            app_id: caps[1].to_string(),
        };
    }
    if let Some(caps) = re_anilist.captures(s) {
        let mt = if caps[1].eq_ignore_ascii_case("manga") {
            MediaType::Manga
        } else {
            MediaType::Anime
        };
        return DetectedInput::AniList {
            media_type: mt,
            id: caps[2].to_string(),
        };
    }
    if s.to_lowercase().contains("imdb.com")
        || (s.starts_with("tt") && s.len() >= 8 && s[2..].chars().all(|c| c.is_ascii_digit()))
    {
        if let Some(caps) = re_imdb.captures(s) {
            return DetectedInput::Imdb {
                id: caps[1].to_lowercase(),
            };
        }
    }
    let lower = s.to_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://"))
        && (lower.contains(".rss")
            || lower.contains(".xml")
            || lower.contains("feed")
            || lower.contains("rss")
            || lower.contains("atom"))
    {
        return DetectedInput::RssUrl { url: s.to_string() };
    }
    if s.chars()
        .all(|c| c.is_ascii_digit() || c == '-' || c == ' ' || c == 'X' || c == 'x')
    {
        if let Some(isbn) = clean_isbn(s) {
            return DetectedInput::Isbn { isbn };
        }
    }

    DetectedInput::Text {
        query: s.to_string(),
    }
}

pub fn parse_partial_year(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.len() >= 4 {
        trimmed[..4]
            .parse::<i64>()
            .ok()
            .filter(|y| (1000..=2100).contains(y))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_various_inputs() {
        assert_eq!(
            detect_input("978-0-547-92822-7"),
            DetectedInput::Isbn {
                isbn: "9780547928227".to_string()
            }
        );
        assert_eq!(
            detect_input("https://www.imdb.com/title/tt0133093/"),
            DetectedInput::Imdb {
                id: "tt0133093".to_string()
            }
        );
        assert_eq!(
            detect_input("https://www.themoviedb.org/tv/1396-breaking-bad"),
            DetectedInput::Tmdb {
                media_type: MediaType::Serie,
                id: "1396".to_string()
            }
        );
        assert_eq!(
            detect_input("https://store.steampowered.com/app/1245620/ELDEN_RING/"),
            DetectedInput::Steam {
                app_id: "1245620".to_string()
            }
        );
        assert_eq!(
            detect_input("https://anilist.co/anime/21/One-Piece/"),
            DetectedInput::AniList {
                media_type: MediaType::Anime,
                id: "21".to_string()
            }
        );
        assert_eq!(
            detect_input("https://example.com/podcast/feed.xml"),
            DetectedInput::RssUrl {
                url: "https://example.com/podcast/feed.xml".to_string()
            }
        );
        assert_eq!(
            detect_input("Dune"),
            DetectedInput::Text {
                query: "Dune".to_string()
            }
        );
    }
}
