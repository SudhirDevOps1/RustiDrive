//! # rustidrive-thumbnail-engine
//!
//! Generates small previews for **images only** (PNG, JPEG, GIF, WebP, BMP). Decoding is
//! bounded by pixel dimensions and allocation size so a malicious or huge image cannot
//! exhaust memory. Video, PDF and office previews are intentionally not produced: rendering
//! them requires parsers with a much larger attack surface, and nothing downloaded is ever
//! executed.

use image::{ImageError, ImageReader, Limits};
use rustidrive_app_core::{RustDriveError, Result};

pub const MAX_DIMENSION: u32 = 8192;
pub const MAX_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_EDGE: u32 = 256;

/// Returns true when the extension is one we preview.
pub fn is_previewable(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
}

/// Decodes `bytes` under strict limits and writes a JPEG thumbnail of at most `edge` px.
pub fn make_thumbnail(bytes: &[u8], edge: u32) -> Result<Vec<u8>> {
    let reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| RustDriveError::InvalidArgument(format!("cannot read image: {e}")))?;
    let mut reader = reader;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC_BYTES);
    reader.limits(limits);
    let img = reader.decode().map_err(map_err)?;
    if img.width() == 0 || img.height() == 0 {
        return Err(RustDriveError::InvalidArgument("empty image".into()));
    }
    let thumb = img.thumbnail(edge, edge);
    let mut out = std::io::Cursor::new(Vec::new());
    thumb.write_to(&mut out, image::ImageFormat::Jpeg).map_err(map_err)?;
    Ok(out.into_inner())
}

fn map_err(e: ImageError) -> RustDriveError {
    match e {
        ImageError::Limits(_) => RustDriveError::InvalidArgument("image exceeds preview limits".into()),
        other => RustDriveError::InvalidArgument(format!("cannot decode image: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn generates_bounded_jpeg() {
        let t = make_thumbnail(&sample(1000, 500), 256).unwrap();
        assert!(t.len() < 100 * 1024);
        let img = image::load_from_memory(&t).unwrap();
        assert_eq!(img.width(), 256);
        assert_eq!(img.height(), 128);
    }

    #[test]
    fn refuses_garbage_and_oversized() {
        assert!(make_thumbnail(b"not an image", 64).is_err());
        assert!(!is_previewable("report.pdf"));
        assert!(is_previewable("photo.JPG"));
    }

    #[test]
    fn refuses_dimension_bomb_header() {
        // A PNG header claiming 100000x100000 pixels must be rejected before allocation.
        let mut bomb = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        bomb.extend_from_slice(&100_000u32.to_be_bytes());
        bomb.extend_from_slice(&100_000u32.to_be_bytes());
        bomb.extend_from_slice(&[8, 2, 0, 0, 0]);
        assert!(make_thumbnail(&bomb, 64).is_err());
    }
}
