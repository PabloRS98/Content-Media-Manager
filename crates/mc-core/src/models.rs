use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Libro,
    Pelicula,
    Serie,
    Anime,
    Manga,
    Videojuego,
    Podcast,
}

impl MediaType {
    pub const ALL: &'static [MediaType] = &[
        MediaType::Libro,
        MediaType::Pelicula,
        MediaType::Serie,
        MediaType::Anime,
        MediaType::Manga,
        MediaType::Videojuego,
        MediaType::Podcast,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            MediaType::Libro => "libro",
            MediaType::Pelicula => "pelicula",
            MediaType::Serie => "serie",
            MediaType::Anime => "anime",
            MediaType::Manga => "manga",
            MediaType::Videojuego => "videojuego",
            MediaType::Podcast => "podcast",
        }
    }

    pub fn is_episodic(&self) -> bool {
        matches!(
            self,
            MediaType::Serie | MediaType::Anime | MediaType::Podcast
        )
    }

    pub fn label_es(&self) -> &'static str {
        match self {
            MediaType::Libro => "Libro",
            MediaType::Pelicula => "Película",
            MediaType::Serie => "Serie",
            MediaType::Anime => "Anime",
            MediaType::Manga => "Manga",
            MediaType::Videojuego => "Videojuego",
            MediaType::Podcast => "Podcast",
        }
    }

    pub fn label_plural_es(&self) -> &'static str {
        match self {
            MediaType::Libro => "Libros",
            MediaType::Pelicula => "Películas",
            MediaType::Serie => "Series",
            MediaType::Anime => "Anime",
            MediaType::Manga => "Manga",
            MediaType::Videojuego => "Videojuegos",
            MediaType::Podcast => "Podcasts",
        }
    }

    /// Etiquetas contextuales de estado según el tipo de medio.
    pub fn etiquetas_estado(&self) -> &'static [(MediaStatus, &'static str)] {
        match self {
            MediaType::Libro | MediaType::Manga => &[
                (MediaStatus::Wishlist, "Lo quiero"),
                (MediaStatus::Pendiente, "Por leer"),
                (MediaStatus::EnProgreso, "Leyendo"),
                (MediaStatus::AlDia, "Al día"),
                (MediaStatus::EnPausa, "En pausa"),
                (MediaStatus::Completado, "Leído"),
                (MediaStatus::Abandonado, "Abandonado"),
                (MediaStatus::Descartado, "Descartado"),
            ],
            MediaType::Pelicula => &[
                (MediaStatus::Wishlist, "La quiero ver"),
                (MediaStatus::Pendiente, "Pendiente"),
                (MediaStatus::EnProgreso, "Viendo"),
                (MediaStatus::AlDia, "Al día"),
                (MediaStatus::EnPausa, "En pausa"),
                (MediaStatus::Completado, "Vista"),
                (MediaStatus::Abandonado, "Abandonada"),
                (MediaStatus::Descartado, "Descartada"),
            ],
            MediaType::Serie | MediaType::Anime => &[
                (MediaStatus::Wishlist, "La quiero ver"),
                (MediaStatus::Pendiente, "Por ver"),
                (MediaStatus::EnProgreso, "Viendo"),
                (MediaStatus::AlDia, "Al día"),
                (MediaStatus::EnPausa, "En pausa"),
                (MediaStatus::Completado, "Vista"),
                (MediaStatus::Abandonado, "Abandonada"),
                (MediaStatus::Descartado, "Descartada"),
            ],
            MediaType::Videojuego => &[
                (MediaStatus::Wishlist, "Lo quiero"),
                (MediaStatus::Pendiente, "Por jugar"),
                (MediaStatus::EnProgreso, "Jugando"),
                (MediaStatus::AlDia, "Al día"),
                (MediaStatus::EnPausa, "En pausa"),
                (MediaStatus::Completado, "Completado"),
                (MediaStatus::Abandonado, "Abandonado"),
                (MediaStatus::Descartado, "Descartado"),
            ],
            MediaType::Podcast => &[
                (MediaStatus::Wishlist, "Lo quiero escuchar"),
                (MediaStatus::Pendiente, "Por escuchar"),
                (MediaStatus::EnProgreso, "Escuchando"),
                (MediaStatus::AlDia, "Al día"),
                (MediaStatus::EnPausa, "En pausa"),
                (MediaStatus::Completado, "Escuchado"),
                (MediaStatus::Abandonado, "Abandonado"),
                (MediaStatus::Descartado, "Descartado"),
            ],
        }
    }

    pub fn parse_enabled_list(raw: Option<&str>) -> Vec<MediaType> {
        let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return MediaType::ALL.to_vec();
        };
        let parsed: Vec<MediaType> = s
            .split(',')
            .filter_map(|part| MediaType::from_str(part.trim()).ok())
            .collect();
        if parsed.is_empty() {
            return MediaType::ALL.to_vec();
        }
        MediaType::ALL
            .iter()
            .copied()
            .filter(|mt| parsed.contains(mt))
            .collect()
    }

    pub fn to_enabled_csv(types: &[MediaType]) -> Option<String> {
        let ordered: Vec<MediaType> = MediaType::ALL
            .iter()
            .copied()
            .filter(|mt| types.contains(mt))
            .collect();
        if ordered.is_empty() || ordered.len() == MediaType::ALL.len() {
            None
        } else {
            Some(
                ordered
                    .iter()
                    .map(|mt| mt.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            )
        }
    }

    pub fn default_color_hex(&self) -> &'static str {
        match self {
            MediaType::Libro => "#d6a24c",
            MediaType::Pelicula => "#e0796b",
            MediaType::Serie => "#6fb5b5",
            MediaType::Anime => "#e38ba8",
            MediaType::Manga => "#b49bd6",
            MediaType::Videojuego => "#a8bd73",
            MediaType::Podcast => "#c497c4",
        }
    }

    pub fn is_valid_hex_color(s: &str) -> bool {
        let bytes = s.as_bytes();
        bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
    }

    pub fn parse_category_colors(raw: Option<&str>) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return out;
        };
        if let Ok(parsed) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(s) {
            for (k, v) in parsed {
                let k_low = k.trim().to_lowercase();
                let v_low = v.trim().to_lowercase();
                if MediaType::from_str(&k_low).is_ok() && Self::is_valid_hex_color(&v_low) {
                    out.insert(k_low, v_low);
                }
            }
        }
        out
    }

    pub fn serialize_category_colors(
        map: &std::collections::BTreeMap<String, String>,
    ) -> Option<String> {
        let cleaned: std::collections::BTreeMap<String, String> = map
            .iter()
            .filter_map(|(k, v)| {
                let mt = MediaType::from_str(k).ok()?;
                let v_low = v.trim().to_lowercase();
                if !Self::is_valid_hex_color(&v_low) || v_low == mt.default_color_hex() {
                    return None;
                }
                Some((mt.as_str().to_string(), v_low))
            })
            .collect();
        if cleaned.is_empty() {
            None
        } else {
            serde_json::to_string(&cleaned).ok()
        }
    }

    pub fn estado_label(&self, status: MediaStatus) -> &'static str {
        self.etiquetas_estado()
            .iter()
            .find(|(s, _)| *s == status)
            .map(|(_, l)| *l)
            .unwrap_or(status.label_es())
    }
}

impl fmt::Display for MediaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MediaType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "libro" | "book" => Ok(MediaType::Libro),
            "pelicula" | "película" | "movie" | "film" => Ok(MediaType::Pelicula),
            "serie" | "tv" | "show" => Ok(MediaType::Serie),
            "anime" => Ok(MediaType::Anime),
            "manga" => Ok(MediaType::Manga),
            "videojuego" | "juego" | "game" => Ok(MediaType::Videojuego),
            "podcast" => Ok(MediaType::Podcast),
            other => Err(format!("Tipo de medio desconocido: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaStatus {
    Wishlist,
    Pendiente,
    EnProgreso,
    AlDia,
    EnPausa,
    Completado,
    Abandonado,
    Descartado,
}

impl MediaStatus {
    pub const ALL: &'static [MediaStatus] = &[
        MediaStatus::Wishlist,
        MediaStatus::Pendiente,
        MediaStatus::EnProgreso,
        MediaStatus::AlDia,
        MediaStatus::EnPausa,
        MediaStatus::Completado,
        MediaStatus::Abandonado,
        MediaStatus::Descartado,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            MediaStatus::Wishlist => "wishlist",
            MediaStatus::Pendiente => "pendiente",
            MediaStatus::EnProgreso => "en_progreso",
            MediaStatus::AlDia => "al_dia",
            MediaStatus::EnPausa => "en_pausa",
            MediaStatus::Completado => "completado",
            MediaStatus::Abandonado => "abandonado",
            MediaStatus::Descartado => "descartado",
        }
    }

    pub fn label_es(&self) -> &'static str {
        match self {
            MediaStatus::Wishlist => "Lista de deseos",
            MediaStatus::Pendiente => "Pendiente",
            MediaStatus::EnProgreso => "En progreso",
            MediaStatus::AlDia => "Al día",
            MediaStatus::EnPausa => "En pausa",
            MediaStatus::Completado => "Completado",
            MediaStatus::Abandonado => "Abandonado",
            MediaStatus::Descartado => "Descartado",
        }
    }
}

impl fmt::Display for MediaStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MediaStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "wishlist" => Ok(MediaStatus::Wishlist),
            "pendiente" | "backlog" | "pending" => Ok(MediaStatus::Pendiente),
            "en_progreso" | "en progreso" | "in_progress" => Ok(MediaStatus::EnProgreso),
            "al_dia" | "al día" | "caught_up" => Ok(MediaStatus::AlDia),
            "en_pausa" | "en pausa" | "paused" | "on_hold" => Ok(MediaStatus::EnPausa),
            "completado" | "completed" | "finished" | "done" => Ok(MediaStatus::Completado),
            "abandonado" | "dropped" | "abandoned" => Ok(MediaStatus::Abandonado),
            "descartado" | "discarded" | "ignored" => Ok(MediaStatus::Descartado),
            other => Err(format!("Estado desconocido: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Alta,
    Media,
    Baja,
}

impl Priority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Priority::Alta => "alta",
            Priority::Media => "media",
            Priority::Baja => "baja",
        }
    }

    pub fn label_es(&self) -> &'static str {
        match self {
            Priority::Alta => "Alta",
            Priority::Media => "Media",
            Priority::Baja => "Baja",
        }
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Priority {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "alta" | "high" => Ok(Priority::Alta),
            "media" | "medium" | "normal" => Ok(Priority::Media),
            "baja" | "low" => Ok(Priority::Baja),
            other => Err(format!("Prioridad desconocida: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookFormat {
    Fisico,
    Ebook,
    Audiolibro,
}

impl BookFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            BookFormat::Fisico => "fisico",
            BookFormat::Ebook => "ebook",
            BookFormat::Audiolibro => "audiolibro",
        }
    }
}

impl fmt::Display for BookFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BookFormat {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "fisico" | "físico" | "paperback" | "hardcover" | "print" => Ok(BookFormat::Fisico),
            "ebook" | "kindle" | "epub" | "digital" => Ok(BookFormat::Ebook),
            "audiolibro" | "audiobook" | "audio" => Ok(BookFormat::Audiolibro),
            other => Err(format!("Formato de libro desconocido: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalaNota {
    Stars5,
    TenDecimal,
    Hundred,
}

impl EscalaNota {
    pub fn as_str(&self) -> &'static str {
        match self {
            EscalaNota::Stars5 => "stars_5",
            EscalaNota::TenDecimal => "ten_decimal",
            EscalaNota::Hundred => "hundred",
        }
    }
}

impl fmt::Display for EscalaNota {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EscalaNota {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "stars_5" | "stars" | "5" => Ok(EscalaNota::Stars5),
            "ten_decimal" | "10" => Ok(EscalaNota::TenDecimal),
            "hundred" | "100" => Ok(EscalaNota::Hundred),
            other => Err(format!("Escala de nota desconocida: {other}")),
        }
    }
}

/// Formatea `rating_100` (0..=100) según la preferencia del usuario.
pub fn format_rating(rating_100: Option<i64>, escala: EscalaNota) -> String {
    let Some(r) = rating_100 else {
        return String::new();
    };
    let clamped = r.clamp(0, 100) as f64;
    match escala {
        EscalaNota::Stars5 => {
            let stars = (clamped / 20.0 * 2.0).round() / 2.0;
            if (stars.fract()).abs() < f64::EPSILON {
                format!("{:.0}/5", stars)
            } else {
                format!("{:.1}/5", stars)
            }
        }
        EscalaNota::TenDecimal => {
            let ten = clamped / 10.0;
            if (ten.fract()).abs() < f64::EPSILON {
                format!("{:.0}/10", ten)
            } else {
                format!("{:.1}/10", ten)
            }
        }
        EscalaNota::Hundred => format!("{}/100", clamped.round() as i64),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usuario {
    pub id: i64,
    pub nombre: String,
    #[serde(skip_serializing)]
    pub password_hash: Option<String>,
    pub has_password: bool,
    pub sesion_version: i64,
    pub idioma_preferido: String,
    pub escala_nota: EscalaNota,
    pub tema: String,
    pub compartir_actividad_casa: bool,
    pub anti_spoiler_episodios: bool,
    pub webhook_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub enabled_media_types: Vec<MediaType>,
    pub onboarding_done: bool,
    pub category_colors: std::collections::BTreeMap<String, String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Genero {
    pub id: i64,
    pub nombre: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalId {
    pub id: i64,
    pub media_item_id: i64,
    pub source: String,
    pub external_id: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EpisodeStats {
    pub total: i64,
    pub watched: i64,
    pub aired: i64,
    pub aired_watched: i64,
    pub upcoming: i64,
    pub next_episode_label: Option<String>,
    pub next_episode_air_date: Option<String>,
    pub next_episode_id: Option<i64>,
    pub remaining_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: i64,
    pub usuario_id: i64,
    pub media_type: MediaType,
    pub title: String,
    pub original_title: Option<String>,
    pub language: Option<String>,
    pub title_locked: bool,
    pub external_id: Option<String>,
    pub external_source: Option<String>,
    pub cover_url: Option<String>,
    pub cover_local: Option<String>,
    pub cover_checked_at: Option<String>,
    pub year: Option<i64>,
    pub creator: Option<String>,
    pub overview: String,
    pub cast: Option<String>,
    pub status: MediaStatus,
    pub priority: Priority,
    pub rating: Option<i64>,
    pub rating_100: Option<i64>,
    pub public_rating: Option<f64>,
    pub is_favorite: bool,
    pub notes: String,
    pub review: String,
    pub has_spoilers: bool,
    pub progress_current: Option<f64>,
    pub progress_total: Option<f64>,
    pub progress_unit: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub page_count: Option<i64>,
    pub hltb_hours: Option<f64>,
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_100: Option<f64>,
    pub playtime_hours: Option<f64>,
    pub storefront: Option<String>,
    pub achievements_unlocked: Option<i64>,
    pub achievements_total: Option<i64>,
    pub exe_process_name: Option<String>,
    pub book_format: Option<BookFormat>,
    pub audiobook_minutes: Option<i64>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub pace: Option<String>,
    pub moods: Option<String>,
    pub volumes_current: Option<i64>,
    pub volumes_total: Option<i64>,
    pub is_single_episode: bool,
    pub parent_podcast_title: Option<String>,
    pub airing_status: Option<String>,
    pub include_specials: bool,
    pub plataforma: Option<String>,
    pub saga: Option<String>,
    pub saga_order: Option<i64>,
    pub tmdb_collection_id: Option<i64>,
    pub release_date: Option<String>,
    pub release_notified: bool,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub generos: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub external_ids: Vec<ExternalId>,
    #[serde(default)]
    pub episode_stats: Option<EpisodeStats>,
}

impl MediaItem {
    pub fn display_cover(&self) -> Option<&str> {
        self.cover_local
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.cover_url.as_deref().filter(|s| !s.is_empty()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    pub id: i64,
    pub item_id: i64,
    pub season_number: i64,
    pub episode_number: i64,
    pub name: Option<String>,
    pub overview: String,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub watched: bool,
    pub watched_at: Option<String>,
    pub notified: bool,
    pub rating_100: Option<i64>,
    pub notes: String,
    pub audio_url: Option<String>,
}

impl Episode {
    pub fn is_aired(&self, today: NaiveDate) -> bool {
        match self
            .air_date
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        {
            Some(d) => d <= today,
            None => true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeasonMeta {
    pub id: i64,
    pub media_item_id: i64,
    pub season_number: i64,
    pub rating_100: Option<i64>,
    pub review: String,
    pub poster_url: Option<String>,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Consumo {
    pub id: i64,
    pub media_item_id: i64,
    pub pass_number: i64,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub rating_100: Option<i64>,
    pub review: String,
    pub format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookQuote {
    pub id: i64,
    pub media_item_id: i64,
    pub page: Option<i64>,
    pub chapter: Option<String>,
    pub quote_text: String,
    pub note: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingSession {
    pub id: i64,
    pub media_item_id: i64,
    pub session_date: String,
    pub pages_read: Option<i64>,
    pub minutes: Option<i64>,
    pub note: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnualGoal {
    pub id: i64,
    pub usuario_id: i64,
    pub year: i64,
    pub media_type: String,
    pub target_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lista {
    pub id: i64,
    pub usuario_id: i64,
    pub name: String,
    pub description: String,
    pub filtro_estado: Option<String>,
    pub is_ranked: bool,
    pub smart_filter_json: Option<String>,
    pub is_shared_house: bool,
    pub created_at: String,
    #[serde(default)]
    pub item_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListMember {
    pub list_id: i64,
    pub usuario_id: i64,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HouseRecommendation {
    pub id: i64,
    pub from_usuario_id: i64,
    pub to_usuario_id: i64,
    pub media_item_id: Option<i64>,
    pub title: String,
    pub media_type: MediaType,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
    pub message: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderSearchResult {
    pub source: String,
    pub external_id: String,
    pub media_type: Option<MediaType>,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub creator: Option<String>,
    pub overview: String,
    pub cover_url: Option<String>,
    pub public_rating: Option<f64>,
    pub extra_url: Option<String>,
    pub extra_json: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeData {
    pub season_number: i64,
    pub episode_number: i64,
    pub name: Option<String>,
    pub overview: String,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<i64>,
    pub audio_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderDetails {
    pub source: String,
    pub external_id: String,
    pub media_type: Option<MediaType>,
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub language: Option<String>,
    pub year: Option<i64>,
    pub creator: Option<String>,
    pub overview: Option<String>,
    pub cast: Option<String>,
    pub cover_url: Option<String>,
    pub generos: Vec<String>,
    pub runtime_minutes: Option<i64>,
    pub page_count: Option<i64>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub volumes_total: Option<i64>,
    pub progress_total: Option<f64>,
    pub progress_unit: Option<String>,
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_100: Option<f64>,
    pub playtime_hours: Option<f64>,
    pub storefront: Option<String>,
    pub achievements_unlocked: Option<i64>,
    pub achievements_total: Option<i64>,
    pub public_rating: Option<f64>,
    pub airing_status: Option<String>,
    pub release_date: Option<String>,
    pub saga: Option<String>,
    pub tmdb_collection_id: Option<i64>,
    pub extra_external_ids: Vec<(String, String, Option<String>)>,
    pub episodes: Vec<EpisodeData>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub source: String,
    pub created: usize,
    pub updated: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicatePair {
    pub item_a_id: i64,
    pub item_a_title: String,
    pub item_b_id: i64,
    pub item_b_title: String,
    pub media_type: MediaType,
    pub reason: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoAction {
    pub id: i64,
    pub usuario_id: i64,
    pub action_type: String,
    pub label: String,
    pub payload_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncPayload {
    pub generated_at: String,
    pub source_instance: String,
    #[serde(default)]
    pub items: Vec<serde_json::Value>,
    #[serde(default)]
    pub episodes: Vec<serde_json::Value>,
    #[serde(default)]
    pub listas: Vec<serde_json::Value>,
    #[serde(default)]
    pub consumos: Vec<serde_json::Value>,
    #[serde(default)]
    pub book_quotes: Vec<serde_json::Value>,
    #[serde(default)]
    pub reading_sessions: Vec<serde_json::Value>,
    #[serde(default)]
    pub annual_goals: Vec<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_formatting() {
        assert_eq!(format_rating(Some(80), EscalaNota::Stars5), "4/5");
        assert_eq!(format_rating(Some(90), EscalaNota::Stars5), "4.5/5");
        assert_eq!(format_rating(Some(85), EscalaNota::TenDecimal), "8.5/10");
        assert_eq!(format_rating(Some(80), EscalaNota::TenDecimal), "8/10");
        assert_eq!(format_rating(Some(87), EscalaNota::Hundred), "87/100");
        assert_eq!(format_rating(None, EscalaNota::Stars5), "");
    }

    #[test]
    fn media_type_helpers() {
        assert!(MediaType::Serie.is_episodic());
        assert!(MediaType::Anime.is_episodic());
        assert!(MediaType::Podcast.is_episodic());
        assert!(!MediaType::Libro.is_episodic());
        assert!(!MediaType::Manga.is_episodic());
        assert_eq!(
            MediaType::Libro.estado_label(MediaStatus::Completado),
            "Leído"
        );
        assert_eq!(
            MediaType::Pelicula.estado_label(MediaStatus::Completado),
            "Vista"
        );
    }
}
