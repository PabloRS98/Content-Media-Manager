use crate::error::Result;
use crate::models::{MediaItem, MediaStatus, MediaType, Priority};
use crate::repo::{query_catalog, CatalogQuery};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recommendation {
    pub item: MediaItem,
    pub score: f64,
    pub reason: String,
}

/// Motor de recomendaciones local: afinidad por géneros/creadores favoritos + prioridad +
/// tiempo restante real. Excluye siempre `descartado` y ya completados/abandonados.
pub fn recommend_local(
    conn: &Connection,
    usuario_id: i64,
    limit: usize,
) -> Result<Vec<Recommendation>> {
    let all = query_catalog(
        conn,
        usuario_id,
        &CatalogQuery {
            per_page: 10_000,
            page: 1,
            ..Default::default()
        },
    )?
    .items;

    let mut genre_affinity: HashMap<String, f64> = HashMap::new();
    let mut creator_affinity: HashMap<String, f64> = HashMap::new();
    for it in &all {
        if let Some(r) = it.rating_100 {
            if r >= 70 {
                let w = (r as f64 - 60.0) / 40.0 + if it.is_favorite { 0.5 } else { 0.0 };
                for g in &it.generos {
                    *genre_affinity.entry(g.to_lowercase()).or_insert(0.0) += w;
                }
                if let Some(c) = it.creator.as_deref().filter(|s| !s.trim().is_empty()) {
                    *creator_affinity.entry(c.to_lowercase()).or_insert(0.0) += w;
                }
            }
        }
    }

    let mut scored = Vec::new();
    for it in all {
        if matches!(
            it.status,
            MediaStatus::Descartado | MediaStatus::Completado | MediaStatus::Abandonado
        ) {
            continue;
        }
        let mut score = match it.priority {
            Priority::Alta => 3.0,
            Priority::Media => 1.5,
            Priority::Baja => 0.5,
        };
        if it.status == MediaStatus::EnProgreso {
            score += 2.0;
        }
        let mut reasons = Vec::new();
        let g_score: f64 = it
            .generos
            .iter()
            .filter_map(|g| genre_affinity.get(&g.to_lowercase()))
            .sum();
        if g_score > 0.0 {
            score += g_score.min(5.0);
            reasons.push("afinidad de género".to_string());
        }
        if let Some(c) = it.creator.as_deref() {
            if let Some(cs) = creator_affinity.get(&c.to_lowercase()) {
                score += cs.min(3.0);
                reasons.push("creador favorito".to_string());
            }
        }
        if let Some(pr) = it.public_rating {
            score += (pr / 10.0) * 1.5;
        }
        if let Some(ref st) = it.episode_stats {
            if st.remaining_minutes > 0 && st.remaining_minutes <= 180 {
                score += 1.0;
                reasons.push("pocos episodios restantes".to_string());
            }
        }
        if reasons.is_empty() {
            reasons.push("prioridad en tu lista".to_string());
        }
        scored.push(Recommendation {
            item: it,
            score,
            reason: reasons.join(", "),
        });
    }

    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    scored.truncate(limit);
    Ok(scored)
}

/// Selector "duelo de 3": devuelve 3 opciones distintas de alta afinidad para decidir qué ver/leer/jugar.
pub fn duel_of_three(conn: &Connection, usuario_id: i64) -> Result<Vec<Recommendation>> {
    recommend_local(conn, usuario_id, 3)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapDay {
    pub date: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityStats {
    pub year: i64,
    pub total_completed: i64,
    pub by_type: BTreeMap<String, i64>,
    pub total_reconsumos: i64,
    pub games_in_progress: i64,
    pub audiobooks_count: i64,
    pub streak_days: i64,
    pub heatmap_365: Vec<HeatmapDay>,
}

pub fn compute_activity_stats(
    conn: &Connection,
    usuario_id: i64,
    year: i64,
    media_type_filter: Option<MediaType>,
) -> Result<ActivityStats> {
    let year_prefix = format!("{year:04}-%");
    let mut by_type: BTreeMap<String, i64> = BTreeMap::new();
    let mut total_completed = 0i64;

    {
        let mut stmt = conn.prepare(
            "SELECT media_type, COUNT(*) FROM media_items
             WHERE usuario_id = ?1 AND status = 'completado' AND completed_at LIKE ?2
             GROUP BY media_type",
        )?;
        let rows = stmt.query_map(params![usuario_id, year_prefix], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for r in rows {
            let (mt, cnt) = r?;
            if let Some(f) = media_type_filter {
                if mt != f.as_str() {
                    continue;
                }
            }
            total_completed += cnt;
            by_type.insert(mt, cnt);
        }
    }

    let total_reconsumos: i64 = conn.query_row(
        "SELECT COUNT(*) FROM consumos c JOIN media_items m ON m.id = c.media_item_id
         WHERE m.usuario_id = ?1 AND c.pass_number > 1 AND c.completed_at LIKE ?2",
        params![usuario_id, year_prefix],
        |r| r.get(0),
    )?;
    let games_in_progress: i64 = conn.query_row(
        "SELECT COUNT(*) FROM media_items WHERE usuario_id = ?1 AND media_type = 'videojuego' AND status = 'en_progreso'",
        params![usuario_id],
        |r| r.get(0),
    )?;
    let audiobooks_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM media_items WHERE usuario_id = ?1 AND media_type = 'libro' AND book_format = 'audiolibro'",
        params![usuario_id],
        |r| r.get(0),
    )?;

    // Heatmap 365 días (completed_at + episodes.watched_at + reading_sessions.session_date)
    let mut day_counts: BTreeMap<String, i64> = BTreeMap::new();
    let today = Utc::now().date_naive();
    let start_day = today - Duration::days(364);
    let start_s = start_day.format("%Y-%m-%d").to_string();

    for sql in [
        "SELECT completed_at, COUNT(*) FROM media_items WHERE usuario_id = ?1 AND completed_at >= ?2 GROUP BY completed_at",
        "SELECT e.watched_at, COUNT(*) FROM episodes e JOIN media_items m ON m.id = e.item_id WHERE m.usuario_id = ?1 AND e.watched = 1 AND e.watched_at >= ?2 GROUP BY e.watched_at",
        "SELECT rs.session_date, COUNT(*) FROM reading_sessions rs JOIN media_items m ON m.id = rs.media_item_id WHERE m.usuario_id = ?1 AND rs.session_date >= ?2 GROUP BY rs.session_date",
    ] {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![usuario_id, start_s], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for (d, c) in rows.flatten() {
            *day_counts.entry(d).or_insert(0) += c;
        }
    }

    let active_dates: HashSet<String> = day_counts
        .iter()
        .filter(|(_, c)| **c > 0)
        .map(|(d, _)| d.clone())
        .collect();
    let mut streak = 0i64;
    let mut cursor = today;
    if !active_dates.contains(&cursor.format("%Y-%m-%d").to_string()) {
        cursor -= Duration::days(1);
    }
    while active_dates.contains(&cursor.format("%Y-%m-%d").to_string()) {
        streak += 1;
        cursor -= Duration::days(1);
    }

    let heatmap_365 = (0..365)
        .map(|offset| {
            let d = (start_day + Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string();
            let count = *day_counts.get(&d).unwrap_or(&0);
            HeatmapDay { date: d, count }
        })
        .collect();

    Ok(ActivityStats {
        year,
        total_completed,
        by_type,
        total_reconsumos,
        games_in_progress,
        audiobooks_count,
        streak_days: streak,
        heatmap_365,
    })
}

fn ical_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// Generador iCal `.ics` RFC 5545 con próximos episodios y estrenos del catálogo.
pub fn generate_ical(conn: &Connection, usuario_id: i64, calendar_name: &str) -> Result<String> {
    let today_s = Utc::now().format("%Y-%m-%d").to_string();
    let dtstamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Media Catalog v2.0//ES".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        format!("X-WR-CALNAME:{}", ical_escape(calendar_name)),
    ];

    // Próximos episodios
    {
        let mut stmt = conn.prepare(
            "SELECT m.title, e.season_number, e.episode_number, COALESCE(e.name, ''), e.air_date, e.id
             FROM episodes e JOIN media_items m ON m.id = e.item_id
             WHERE m.usuario_id = ?1 AND e.air_date >= ?2
             ORDER BY e.air_date ASC",
        )?;
        let rows = stmt.query_map(params![usuario_id, today_s], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for row in rows {
            let (title, sn, en, ep_name, air_date, eid) = row?;
            if let Ok(d) = NaiveDate::parse_from_str(&air_date, "%Y-%m-%d") {
                let next_d = d + Duration::days(1);
                let summary = if ep_name.is_empty() {
                    format!("{title} T{sn}E{en}")
                } else {
                    format!("{title} T{sn}E{en} - {ep_name}")
                };
                lines.push("BEGIN:VEVENT".to_string());
                lines.push(format!("UID:ep-{eid}@media-catalog"));
                lines.push(format!("DTSTAMP:{dtstamp}"));
                lines.push(format!(
                    "DTSTART;VALUE=DATE:{:04}{:02}{:02}",
                    d.year(),
                    d.month(),
                    d.day()
                ));
                lines.push(format!(
                    "DTEND;VALUE=DATE:{:04}{:02}{:02}",
                    next_d.year(),
                    next_d.month(),
                    next_d.day()
                ));
                lines.push(format!("SUMMARY:{}", ical_escape(&summary)));
                lines.push("END:VEVENT".to_string());
            }
        }
    }

    // Estrenos de ítems
    {
        let mut stmt = conn.prepare(
            "SELECT id, title, media_type, release_date FROM media_items
             WHERE usuario_id = ?1 AND release_date >= ?2
             ORDER BY release_date ASC",
        )?;
        let rows = stmt.query_map(params![usuario_id, today_s], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (id, title, mt, rel) = row?;
            if let Ok(d) = NaiveDate::parse_from_str(&rel, "%Y-%m-%d") {
                let next_d = d + Duration::days(1);
                lines.push("BEGIN:VEVENT".to_string());
                lines.push(format!("UID:item-{id}@media-catalog"));
                lines.push(format!("DTSTAMP:{dtstamp}"));
                lines.push(format!(
                    "DTSTART;VALUE=DATE:{:04}{:02}{:02}",
                    d.year(),
                    d.month(),
                    d.day()
                ));
                lines.push(format!(
                    "DTEND;VALUE=DATE:{:04}{:02}{:02}",
                    next_d.year(),
                    next_d.month(),
                    next_d.day()
                ));
                lines.push(format!("SUMMARY:Estreno ({mt}): {}", ical_escape(&title)));
                lines.push("END:VEVENT".to_string());
            }
        }
    }

    lines.push("END:VCALENDAR".to_string());
    Ok(lines.join("\r\n") + "\r\n")
}
