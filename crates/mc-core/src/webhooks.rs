use crate::models::MediaType;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrobbleEvent {
    pub provider: String,
    pub media_type: MediaType,
    pub title: String,
    pub season_number: Option<i64>,
    pub episode_number: Option<i64>,
    pub year: Option<i64>,
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<String>,
}

/// Parsea un payload JSON de Plex webhook (`media.scrobble`).
pub fn parse_plex_webhook(payload: &Value) -> Option<ScrobbleEvent> {
    let event = payload.get("event")?.as_str()?;
    if event != "media.scrobble" {
        return None;
    }
    let meta = payload.get("Metadata")?;
    let mtype = meta.get("type")?.as_str()?;
    let (media_type, title, season_number, episode_number) = match mtype {
        "movie" => (
            MediaType::Pelicula,
            meta.get("title")?.as_str()?.to_string(),
            None,
            None,
        ),
        "episode" => (
            MediaType::Serie,
            meta.get("grandparentTitle")
                .or_else(|| meta.get("title"))?
                .as_str()?
                .to_string(),
            meta.get("parentIndex").and_then(|v| v.as_i64()),
            meta.get("index").and_then(|v| v.as_i64()),
        ),
        _ => return None,
    };
    let year = meta.get("year").and_then(|v| v.as_i64());
    let mut imdb_id = None;
    let mut tmdb_id = None;
    if let Some(guids) = meta.get("Guid").and_then(|v| v.as_array()) {
        for g in guids {
            if let Some(id_s) = g.get("id").and_then(|v| v.as_str()) {
                if let Some(rest) = id_s.strip_prefix("imdb://") {
                    imdb_id = Some(rest.to_string());
                } else if let Some(rest) = id_s.strip_prefix("tmdb://") {
                    tmdb_id = Some(rest.to_string());
                }
            }
        }
    }
    Some(ScrobbleEvent {
        provider: "plex".to_string(),
        media_type,
        title,
        season_number,
        episode_number,
        year,
        imdb_id,
        tmdb_id,
    })
}

/// Parsea un payload JSON de Jellyfin webhook (`PlaybackStop` con progreso >= 90%).
pub fn parse_jellyfin_webhook(payload: &Value) -> Option<ScrobbleEvent> {
    let event = payload
        .get("NotificationType")
        .or_else(|| payload.get("Event"))?
        .as_str()?;
    if event != "PlaybackStop" {
        return None;
    }
    let pos_ticks = payload
        .get("PlaybackPositionTicks")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let runtime_ticks = payload
        .get("RunTimeTicks")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let played_to_completion = payload
        .get("PlayedToCompletion")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !played_to_completion && (runtime_ticks <= 0.0 || (pos_ticks / runtime_ticks) < 0.90) {
        return None;
    }

    let item_type = payload.get("ItemType")?.as_str()?;
    let (media_type, title, season_number, episode_number) = match item_type {
        "Movie" => (
            MediaType::Pelicula,
            payload.get("Name")?.as_str()?.to_string(),
            None,
            None,
        ),
        "Episode" => (
            MediaType::Serie,
            payload
                .get("SeriesName")
                .or_else(|| payload.get("Name"))?
                .as_str()?
                .to_string(),
            payload.get("SeasonNumber").and_then(|v| v.as_i64()),
            payload.get("EpisodeNumber").and_then(|v| v.as_i64()),
        ),
        _ => return None,
    };

    Some(ScrobbleEvent {
        provider: "jellyfin".to_string(),
        media_type,
        title,
        season_number,
        episode_number,
        year: payload.get("Year").and_then(|v| v.as_i64()),
        imdb_id: payload
            .get("Provider_imdb")
            .and_then(|v| v.as_str())
            .map(String::from),
        tmdb_id: payload
            .get("Provider_tmdb")
            .and_then(|v| v.as_str())
            .map(String::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_plex_movie_and_episode_scrobble() {
        let p = json!({
            "event": "media.scrobble",
            "Metadata": {
                "type": "episode",
                "grandparentTitle": "Severance",
                "parentIndex": 2,
                "index": 3,
                "year": 2025,
                "Guid": [{"id": "imdb://tt11280740"}, {"id": "tmdb://95396"}]
            }
        });
        let ev = parse_plex_webhook(&p).unwrap();
        assert_eq!(ev.media_type, MediaType::Serie);
        assert_eq!(ev.title, "Severance");
        assert_eq!(ev.season_number, Some(2));
        assert_eq!(ev.episode_number, Some(3));
        assert_eq!(ev.imdb_id.as_deref(), Some("tt11280740"));

        let ignored = json!({"event": "media.pause", "Metadata": {"type": "movie", "title": "X"}});
        assert!(parse_plex_webhook(&ignored).is_none());
    }

    #[test]
    fn parses_jellyfin_playback_stop_threshold() {
        let under = json!({
            "NotificationType": "PlaybackStop",
            "ItemType": "Movie",
            "Name": "Dune",
            "PlaybackPositionTicks": 500,
            "RunTimeTicks": 1000
        });
        assert!(parse_jellyfin_webhook(&under).is_none());

        let over = json!({
            "NotificationType": "PlaybackStop",
            "ItemType": "Movie",
            "Name": "Dune",
            "PlaybackPositionTicks": 920,
            "RunTimeTicks": 1000,
            "Provider_imdb": "tt1160419"
        });
        let ev = parse_jellyfin_webhook(&over).unwrap();
        assert_eq!(ev.title, "Dune");
        assert_eq!(ev.imdb_id.as_deref(), Some("tt1160419"));
    }
}
