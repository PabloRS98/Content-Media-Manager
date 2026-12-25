use crate::error::{McError, Result};
use crate::net::safe_fetch_bytes;
use image::imageops::FilterType;
use image::ImageFormat;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const MAX_WIDTH: u32 = 480;

/// Valida que los bytes correspondan a una imagen JPEG, PNG, WebP o GIF por magic bytes.
pub fn detect_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::WebP);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    None
}

/// Redimensiona a máx. 480 px de ancho y guarda en `<data_dir>/covers/<sha256>.webp`.
/// Devuelve el nombre de archivo relativo (`<sha256>.webp`).
pub fn save_cover_bytes(data_dir: &Path, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_COVER_BYTES {
        return Err(McError::Validation(
            "La portada supera el tamaño máximo (8 MB)".to_string(),
        ));
    }
    let fmt = detect_image_format(bytes).ok_or_else(|| {
        McError::Validation("Formato de imagen no válido (solo JPEG, PNG, WebP, GIF)".to_string())
    })?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let hash = hex::encode(hasher.finalize());
    let filename = format!("{hash}.webp");
    let covers_dir = data_dir.join("covers");
    fs::create_dir_all(&covers_dir)?;
    let dest = covers_dir.join(&filename);
    if dest.exists() {
        return Ok(filename);
    }

    let img = image::load_from_memory_with_format(bytes, fmt)
        .map_err(|e| McError::Validation(format!("No se pudo decodificar la imagen: {e}")))?;
    if img.width() < 20 || img.height() < 20 {
        return Err(McError::Validation(
            "Imagen demasiado pequeña (placeholder)".to_string(),
        ));
    }
    let resized = if img.width() > MAX_WIDTH {
        let new_h = ((img.height() as f64) * (MAX_WIDTH as f64 / img.width() as f64))
            .round()
            .max(1.0) as u32;
        img.resize_exact(MAX_WIDTH, new_h, FilterType::Lanczos3)
    } else {
        img
    };

    let mut out = Cursor::new(Vec::new());
    resized
        .write_to(&mut out, ImageFormat::WebP)
        .map_err(|e| McError::Internal(format!("Error al codificar WebP: {e}")))?;
    fs::write(&dest, out.into_inner())?;
    Ok(filename)
}

/// Descarga una portada (http o https) con protección anti-SSRF y la cachea en WebP local.
pub async fn download_and_cache_cover(data_dir: &Path, url: &str) -> Result<String> {
    let (bytes, _) = safe_fetch_bytes(url, MAX_COVER_BYTES, Duration::from_secs(15)).await?;
    save_cover_bytes(data_dir, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};

    #[test]
    fn saves_and_resizes_valid_png_to_webp() {
        let tmp = tempfile::tempdir().unwrap();
        let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(800, 1200, |x, y| {
            Rgb([(x % 255) as u8, (y % 255) as u8, 120])
        });
        let mut png_bytes = Cursor::new(Vec::new());
        img.write_to(&mut png_bytes, ImageFormat::Png).unwrap();
        let name = save_cover_bytes(tmp.path(), png_bytes.get_ref()).unwrap();
        assert!(name.ends_with(".webp"));
        let saved = tmp.path().join("covers").join(&name);
        assert!(saved.exists());
        let decoded = image::open(saved).unwrap();
        assert_eq!(decoded.width(), 480);
    }

    #[test]
    fn rejects_invalid_magic_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(save_cover_bytes(tmp.path(), b"<html>not an image</html>").is_err());
    }

    #[test]
    fn rejects_tiny_placeholder_image() {
        let tmp = tempfile::tempdir().unwrap();
        let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(1, 1, |_, _| Rgb([0, 0, 0]));
        let mut png_bytes = Cursor::new(Vec::new());
        img.write_to(&mut png_bytes, ImageFormat::Png).unwrap();
        assert!(save_cover_bytes(tmp.path(), png_bytes.get_ref()).is_err());
    }
}
