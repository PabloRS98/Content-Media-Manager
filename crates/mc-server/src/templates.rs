use axum::{
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use mc_core::markdown::render_markdown_safe;
use mc_core::models::{format_rating, EscalaNota, MediaStatus, MediaType};
use minijinja::{value::Value, Environment, Error, ErrorKind};
use std::str::FromStr;

use crate::assets::{static_url, EmbeddedTemplates};

pub fn build_jinja_env() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_loader(|name| {
        if let Some(file) = EmbeddedTemplates::get(name) {
            let content = String::from_utf8(file.data.into_owned())
                .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()))?;
            Ok(Some(content))
        } else {
            Ok(None)
        }
    });

    env.add_function("static_url", |path: String| -> Value {
        let u = static_url(&path);
        // Escape any HTML special chars defensively while keeping `/` clean
        let safe = u
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        Value::from_safe_string(safe)
    });

    env.add_filter(
        "format_rating",
        |rating_100: Option<i64>, escala: Option<String>| -> String {
            let esc = escala
                .as_deref()
                .and_then(|s| EscalaNota::from_str(s).ok())
                .unwrap_or(EscalaNota::Stars5);
            format_rating(rating_100, esc)
        },
    );

    env.add_filter(
        "rating_display",
        |rating_100: Option<i64>, escala: Option<String>| -> String {
            let esc = escala
                .as_deref()
                .and_then(|s| EscalaNota::from_str(s).ok())
                .unwrap_or(EscalaNota::Stars5);
            let s = format_rating(rating_100, esc);
            if s.is_empty() {
                "—".to_string()
            } else {
                s
            }
        },
    );

    env.add_filter("tipo_label", |mt: String| -> String {
        MediaType::from_str(&mt)
            .map(|t| t.label_es().to_string())
            .unwrap_or(mt)
    });

    env.add_filter("tipo_plural", |mt: String| -> String {
        MediaType::from_str(&mt)
            .map(|t| t.label_plural_es().to_string())
            .unwrap_or(mt)
    });

    env.add_filter(
        "estado_label",
        |status: String, mt: Option<String>| -> String {
            let Ok(st) = MediaStatus::from_str(&status) else {
                return status;
            };
            if let Some(m) = mt.as_deref().and_then(|s| MediaType::from_str(s).ok()) {
                m.estado_label(st).to_string()
            } else {
                st.label_es().to_string()
            }
        },
    );

    env.add_filter("markdown", |text: Option<String>| -> Value {
        let html = render_markdown_safe(text.as_deref().unwrap_or(""));
        Value::from_safe_string(html)
    });

    env.add_filter(
        "cover_src",
        |local: Option<String>, url: Option<String>| -> String {
            if let Some(l) = local.filter(|s| !s.trim().is_empty()) {
                let fname = l
                    .trim_start_matches("/covers/")
                    .trim_start_matches("covers/");
                if fname.starts_with("http://") || fname.starts_with("https://") {
                    return fname.to_string();
                }
                return format!("/covers/{fname}");
            }
            url.unwrap_or_default()
        },
    );

    env.add_filter(
        "truncate_chars",
        |text: Option<String>, max_len: usize| -> String {
            let s = text.unwrap_or_default();
            if s.chars().count() <= max_len {
                return s;
            }
            let mut out: String = s.chars().take(max_len.saturating_sub(1)).collect();
            out.push('…');
            out
        },
    );

    env.add_filter("hours_fmt", |mins: Option<i64>| -> String {
        let Some(m) = mins else {
            return "—".to_string();
        };
        if m <= 0 {
            return "—".to_string();
        }
        let h = m / 60;
        let rem = m % 60;
        if h > 0 && rem > 0 {
            format!("{h}h {rem}m")
        } else if h > 0 {
            format!("{h}h")
        } else {
            format!("{rem}m")
        }
    });

    env.add_filter("json_attr", |v: Value| -> String {
        serde_json::to_string(&v).unwrap_or_else(|_| "{}".to_string())
    });

    env.add_filter("urlencode", |s: String| -> String {
        percent_encoding::utf8_percent_encode(&s, percent_encoding::NON_ALPHANUMERIC).to_string()
    });

    env.add_filter("pct", |cur: f64, total: f64| -> i64 {
        if total <= 0.0 {
            0
        } else {
            ((cur / total) * 100.0).round().clamp(0.0, 100.0) as i64
        }
    });

    env
}

pub fn render_template(env: &Environment<'_>, name: &str, ctx: serde_json::Value) -> Response {
    let tmpl = match env.get_template(name) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("Error cargando plantilla {name}: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Error de plantilla ({name}): {e}"),
            )
                .into_response();
        }
    };
    match tmpl.render(ctx) {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            tracing::error!("Error renderizando plantilla {name}: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Error renderizando ({name}): {e}"),
            )
                .into_response()
        }
    }
}

pub fn hx_toast_header(message: &str, category: &str, undo_url: Option<&str>) -> String {
    let mut obj = serde_json::json!({
        "showToast": {
            "message": message,
            "category": category,
        }
    });
    if let Some(u) = undo_url {
        obj["showToast"]["undoUrl"] = serde_json::Value::String(u.to_string());
    }
    let raw = obj.to_string();
    // Ensure valid HTTP HeaderValue (strictly visible ASCII) by escaping non-ASCII as \uXXXX
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0u16; 2]) {
                out.push_str(&format!("\\u{:04x}", unit));
            }
        }
    }
    out
}

pub fn base_context(
    user: Option<&mc_core::models::Usuario>,
    all_users: &[mc_core::models::Usuario],
    active_nav: &str,
    page_title: &str,
) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    map.insert(
        "user".to_string(),
        user.map(|u| serde_json::to_value(u).unwrap_or_default())
            .unwrap_or(serde_json::Value::Null),
    );
    map.insert(
        "all_users".to_string(),
        serde_json::to_value(all_users).unwrap_or_default(),
    );
    map.insert(
        "multi_user".to_string(),
        serde_json::Value::Bool(all_users.len() > 1),
    );
    map.insert(
        "active_nav".to_string(),
        serde_json::Value::String(active_nav.to_string()),
    );
    map.insert(
        "page_title".to_string(),
        serde_json::Value::String(page_title.to_string()),
    );
    let theme = user.map(|u| u.tema.as_str()).unwrap_or("vintage-dark");
    map.insert(
        "active_theme".to_string(),
        serde_json::Value::String(theme.to_string()),
    );
    let escala = user.map(|u| u.escala_nota.as_str()).unwrap_or("stars_5");
    map.insert(
        "escala_nota".to_string(),
        serde_json::Value::String(escala.to_string()),
    );
    let all_media_types = serde_json::json!([
        {"id": "libro", "label": "Libros", "singular": "Libro"},
        {"id": "pelicula", "label": "Películas", "singular": "Película"},
        {"id": "serie", "label": "Series", "singular": "Serie"},
        {"id": "anime", "label": "Anime", "singular": "Anime"},
        {"id": "manga", "label": "Manga", "singular": "Manga"},
        {"id": "videojuego", "label": "Videojuegos", "singular": "Videojuego"},
        {"id": "podcast", "label": "Podcasts", "singular": "Podcast"}
    ]);
    let enabled_ids: Vec<&str> = match user {
        Some(u) if !u.enabled_media_types.is_empty() => {
            u.enabled_media_types.iter().map(|m| m.as_str()).collect()
        }
        _ => MediaType::ALL.iter().map(|m| m.as_str()).collect(),
    };
    let filtered_media_types: Vec<serde_json::Value> = all_media_types
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| {
            entry
                .get("id")
                .and_then(|v| v.as_str())
                .map(|id| enabled_ids.contains(&id))
                .unwrap_or(true)
        })
        .collect();
    map.insert("all_media_types".to_string(), all_media_types);
    map.insert(
        "media_types".to_string(),
        serde_json::Value::Array(filtered_media_types),
    );
    map.insert(
        "enabled_media_ids".to_string(),
        serde_json::json!(enabled_ids),
    );

    let mut cat_colors = serde_json::Map::new();
    let mut cat_style = String::new();
    for mt in MediaType::ALL {
        let key = mt.as_str();
        let custom = user.and_then(|u| u.category_colors.get(key));
        let hex = custom
            .map(|s| s.as_str())
            .unwrap_or_else(|| mt.default_color_hex());
        cat_colors.insert(key.to_string(), serde_json::Value::String(hex.to_string()));
        if let Some(c) = custom {
            if MediaType::is_valid_hex_color(c) {
                cat_style.push_str(&format!("--c-{key}:{c};"));
            }
        }
    }
    map.insert(
        "category_colors".to_string(),
        serde_json::Value::Object(cat_colors),
    );
    map.insert(
        "category_colors_style".to_string(),
        serde_json::Value::String(cat_style),
    );
    map.insert(
        "all_statuses".to_string(),
        serde_json::json!([
            {"id": "wishlist", "label": "Lista de deseos"},
            {"id": "pendiente", "label": "Pendiente"},
            {"id": "en_progreso", "label": "En progreso"},
            {"id": "al_dia", "label": "Al día"},
            {"id": "en_pausa", "label": "En pausa"},
            {"id": "completado", "label": "Completado"},
            {"id": "abandonado", "label": "Abandonado"},
            {"id": "descartado", "label": "Descartado"}
        ]),
    );
    map.insert(
        "themes".to_string(),
        serde_json::json!([
            {"id": "vintage-dark", "label": "Ébano Vintage"},
            {"id": "vintage-light", "label": "Papel Sepia"},
            {"id": "oled-black", "label": "OLED Negro"},
            {"id": "nordic-slate", "label": "Pizarra Nórdico"},
            {"id": "clean-light", "label": "Claro Limpio"}
        ]),
    );
    map
}
