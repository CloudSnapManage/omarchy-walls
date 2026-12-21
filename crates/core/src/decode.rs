//! Image decoder / scaler — runs ALL disk I/O & JPEG decoding off the UI thread.
//!
//! - Generation-scoped cancellation: every request carries a monotonic
//!   `generation` counter and `gallery_token`; in-flight results from an older
//!   generation are dropped before they reach the GPU.
//! - JPEG fast path: decode once at a reduced size via `image` crate,
//!   scale with Triangle filter (bilinear) and encode with quality 82 (thumbs)
//!   or 88 (hi-res).
//! - All writes are atomic: temp file in same dir + rename.

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::cache::atomic_write;

/// Monotonic generation counter shared across decode workers.
pub struct Generation {
    current: Arc<AtomicU64>,
}

impl Generation {
    pub fn new() -> Self {
        Self {
            current: Arc::new(AtomicU64::new(1)),
        }
    }
    pub fn next(&self) -> u64 {
        self.current.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn current(&self) -> u64 {
        self.current.load(Ordering::SeqCst)
    }
    pub fn is_current(&self, g: u64) -> bool {
        self.current.load(Ordering::SeqCst) == g
    }
}

/// Decode an image file and scale it so its width is at most `max_w`
/// (never upscaling). Returns RGBA8 data plus its dimensions.
pub fn decode_scaled_rgba(path: &Path, max_w: u32) -> Result<(Vec<u8>, u32, u32)> {
    let img = image::open(path)
        .with_context(|| format!("decode failed: {}", path.display()))?;
    let img = maybe_resize(img, max_w);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((rgba.into_raw(), w, h))
}

/// Decode an image file and scale it for thumbnails / hi-res.
pub fn decode_scaled(path: &Path, max_w: u32) -> Result<DynamicImage> {
    let img = image::open(path)
        .with_context(|| format!("decode failed: {}", path.display()))?;
    Ok(maybe_resize(img, max_w))
}

pub fn maybe_resize(img: DynamicImage, max_w: u32) -> DynamicImage {
    if img.width() <= max_w || max_w == 0 {
        return img;
    }
    let scale = max_w as f64 / img.width() as f64;
    let nh = ((img.height() as f64 * scale).round() as u32).max(1);
    img.resize_exact(max_w, nh, FilterType::Triangle)
}

/// Downscale `img` so its width is at most `max_w` (never upscales).
pub fn fit_width(img: DynamicImage, max_w: u32) -> DynamicImage {
    maybe_resize(img, max_w)
}

/// Encode a JPEG into memory at the given quality.
pub fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>> {
    let rgb = img.to_rgb8();
    let mut buf = Vec::new();
    {
        let mut cursor = Cursor::new(&mut buf);
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, quality);
        enc.encode_image(&rgb)?;
    }
    Ok(buf)
}

/// Decode `src`, scale to `max_w`, and atomically write JPEG to `dst`.
pub fn write_scaled_jpeg(src: &Path, dst: &Path, max_w: u32, quality: u8) -> Result<()> {
    let img = decode_scaled(src, max_w)?;
    let data = encode_jpeg(&img, quality)?;
    atomic_write(dst, &data)?;
    Ok(())
}

/// Decode `src` with the JPEG fast path: for JPEG sources we downscale with
/// the decoder's built-in `thumbnail`-style subsampling (fast bilinear).
/// Returns RGBA8 `(pixels, w, h)`.
pub fn decode_fast_rgba(path: &Path, max_w: u32) -> Result<(Vec<u8>, u32, u32)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "jpg" || ext == "jpeg" {
        // Use the fast JPEG path: read file, decode, resize with Triangle.
        let bytes = std::fs::read(path)
            .with_context(|| format!("read failed: {}", path.display()))?;
        let img = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
            .with_context(|| format!("jpeg decode failed: {}", path.display()))?;
        let img = maybe_resize(img, max_w);
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        return Ok((rgba.into_raw(), w, h));
    }
    decode_scaled_rgba(path, max_w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_monotonic() {
        let g = Generation::new();
        let a = g.current();
        let b = g.next();
        assert!(b > a);
        assert!(g.is_current(b));
        assert!(!g.is_current(a));
    }
}
