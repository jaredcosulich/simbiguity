//! sRGB image buffer, zero-dependency PNG encoder, Magma heatmap colouring
//! re-exported from [`simbiguity_reference`], plus deterministic capture hashing
//! and box blur helpers for realism board verification.

use repo_rules::sha256::sha256_hex;

pub use simbiguity_reference::{colorize_heatmap, RgbImage};

/// Computes a deterministic SHA-256 hex digest over image dimensions and
/// quantized RGBA8 pixels so identical capture poses and seeds produce an
/// identical hash across runs.
pub fn capture_image_hash(img: &RgbImage) -> String {
    let rgba = img.to_rgba8();
    let mut payload = Vec::with_capacity(8 + rgba.len());
    payload.extend_from_slice(&img.width.to_le_bytes());
    payload.extend_from_slice(&img.height.to_le_bytes());
    payload.extend_from_slice(&rgba);
    sha256_hex(&payload)
}

/// Applies a separable square box blur of radius `radius` pixels to `img`
/// (used to verify that deliberately blurred frames fail their realism floor).
pub fn blur_rgb_image(img: &RgbImage, radius: usize) -> RgbImage {
    if radius == 0 || img.width == 0 || img.height == 0 {
        return img.clone();
    }
    let w = img.width as usize;
    let h = img.height as usize;
    let mut horiz = vec![[0.0; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let count = (x1 - x0 + 1) as f64;
            let mut acc = [0.0; 3];
            for sx in x0..=x1 {
                let p = img.pixels[y * w + sx];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            horiz[y * w + x] = [acc[0] / count, acc[1] / count, acc[2] / count];
        }
    }
    let mut out = vec![[0.0; 3]; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        let count = (y1 - y0 + 1) as f64;
        for x in 0..w {
            let mut acc = [0.0; 3];
            for sy in y0..=y1 {
                let p = horiz[sy * w + x];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            out[y * w + x] = [acc[0] / count, acc[1] / count, acc[2] / count];
        }
    }
    RgbImage {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}
