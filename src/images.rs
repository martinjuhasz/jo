//! Bildanhänge: prüfen per Magic-Bytes, auf Platte unter JO_DATA_DIR/images/ ablegen.
use std::path::{Path, PathBuf};

pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

pub fn detect_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("image/png")
    } else if bytes.len() >= 3 && bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn path_for(data_dir: &Path, id: &str) -> Option<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some(data_dir.join("images").join(id))
}

pub fn save(data_dir: &Path, id: &str, bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.is_empty() {
        return Err("Bild ist leer".into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("Bild ist größer als 5 MiB".into());
    }
    let mime = detect_mime(bytes).ok_or_else(|| "Bildformat nicht unterstützt (nur PNG, JPEG, WebP, GIF)".to_string())?;
    let target = path_for(data_dir, id).ok_or_else(|| "ungültige Meldungs-ID".to_string())?;
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Bildordner nicht schreibbar: {e}"))?;
    }
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Bild konnte nicht gespeichert werden: {e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("Bild konnte nicht gespeichert werden: {e}"))?;
    Ok(mime)
}

pub fn read(data_dir: &Path, id: &str) -> std::io::Result<Vec<u8>> {
    let target = path_for(data_dir, id).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "ungültige ID"))?;
    std::fs::read(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_formats() {
        assert_eq!(detect_mime(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0]), Some("image/png"));
        assert_eq!(detect_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(detect_mime(b"GIF89a..."), Some("image/gif"));
        assert_eq!(detect_mime(b"RIFF\x00\x00\x00\x00WEBP"), Some("image/webp"));
        assert_eq!(detect_mime(b"<svg></svg>"), None);
    }
}
