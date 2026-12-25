use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::AppState;

#[derive(RustEmbed)]
#[folder = "../../assets/templates"]
pub struct EmbeddedTemplates;

#[derive(RustEmbed)]
#[folder = "../../assets/static"]
pub struct EmbeddedStatic;

static STATIC_HASHES: OnceLock<HashMap<String, String>> = OnceLock::new();

fn build_hashes() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for file in EmbeddedStatic::iter() {
        let key = file.as_ref().to_string();
        if let Some(content) = EmbeddedStatic::get(&key) {
            let mut hasher = Sha256::new();
            hasher.update(content.data.as_ref());
            let hex_hash = hex::encode(hasher.finalize());
            map.insert(key, hex_hash[..12].to_string());
        }
    }
    map
}

pub fn static_url(path: &str) -> String {
    let clean = path.trim_start_matches('/').trim_start_matches("static/");
    let hashes = STATIC_HASHES.get_or_init(build_hashes);
    if let Some(v) = hashes.get(clean) {
        format!("/static/{clean}?v={v}")
    } else {
        format!("/static/{clean}")
    }
}

pub async fn serve_static(Path(path): Path<String>) -> Response {
    let clean = path.trim_start_matches('/');
    if clean.contains("..") || clean.contains('\\') {
        return (StatusCode::BAD_REQUEST, "Ruta inválida").into_response();
    }
    let Some(content) = EmbeddedStatic::get(clean) else {
        return (StatusCode::NOT_FOUND, "Recurso no encontrado").into_response();
    };
    let mime = mime_guess::from_path(clean)
        .first_or_octet_stream()
        .to_string();
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                "public, max-age=31536000, immutable".to_string(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        content.data.into_owned(),
    )
        .into_response()
}

/// Valida que un nombre de archivo sea un basename seguro (sin `/`, `\`, `..`, ni NUL).
pub fn is_safe_basename(filename: &str) -> bool {
    !filename.is_empty()
        && filename.len() <= 200
        && !filename.contains('/')
        && !filename.contains('\\')
        && !filename.contains("..")
        && !filename.contains('\0')
        && filename != "."
        && !filename.starts_with('.')
}

pub async fn serve_cover(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    if !is_safe_basename(&filename) {
        return (StatusCode::BAD_REQUEST, "Nombre de archivo inválido").into_response();
    }
    let covers_dir = state.data_dir().join("covers");
    let full = covers_dir.join(&filename);
    // Double check canonical path when possible
    let Ok(bytes) = tokio::fs::read(&full).await else {
        return (StatusCode::NOT_FOUND, "Portada no encontrada").into_response();
    };
    let mime = mime_guess::from_path(&filename)
        .first_or_octet_stream()
        .to_string();
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                "public, max-age=31536000, immutable".to_string(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response()
}
