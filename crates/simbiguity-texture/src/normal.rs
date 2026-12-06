//! Normal maps: the slope of a surface, stored as colours.
//!
//! A **height map** says how far each texel stands out of the surface. A
//! light grazing a bumpy wall does not care about the height, only the
//! **slope**, because the slope sets which way each bit of surface faces.
//! A normal map stores that facing direction, so a flat polygon shades as
//! if it had every groove and pore.
//!
//! The slope comes from a **Sobel filter**: a 3×3 weighted difference that
//! estimates `∂h/∂x` while averaging over the row above and below, so a
//! single noisy texel does not make a spike:
//!
//! ```text
//!         | -1  0  +1 |
//! ∂h/∂x ≈ | -2  0  +2 | / (8·Δx)        (∂h/∂y is the same, turned 90°)
//!         | -1  0  +1 |
//! ```
//!
//! The surface `z = h(x, y)` then has normal `(-∂h/∂x, -∂h/∂y, 1)`,
//! normalised. Edges wrap, so a tileable height map gives a tileable normal
//! map.

use alloc::vec::Vec;

use simbiguity_math::float;

use crate::image::Image;

/// Unit normals (tangent space: x along `u`, y along `v`, z out of the
/// surface) of a `width × height` height map in metres, whose texels are
/// `texel` metres apart. Rows run from `v = 0`. Edges wrap.
pub fn normals_from_height(height: &[f64], width: u32, rows: u32, texel: f64) -> Vec<[f64; 3]> {
    let (w, h) = (width as usize, rows as usize);
    let at = |x: usize, y: usize| height[y * w + x];
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (yd, yu) = ((y + h - 1) % h, (y + 1) % h);
        for x in 0..w {
            let (xl, xr) = ((x + w - 1) % w, (x + 1) % w);
            let gx = (at(xr, yd) + 2.0 * at(xr, y) + at(xr, yu))
                - (at(xl, yd) + 2.0 * at(xl, y) + at(xl, yu));
            let gy = (at(xl, yu) + 2.0 * at(x, yu) + at(xr, yu))
                - (at(xl, yd) + 2.0 * at(x, yd) + at(xr, yd));
            let (dx, dy) = (gx / (8.0 * texel), gy / (8.0 * texel));
            let len = float::sqrt(dx * dx + dy * dy + 1.0);
            out.push([-dx / len, -dy / len, 1.0 / len]);
        }
    }
    out
}

/// A unit normal as a byte: `round(127·n + 128)`, so `0` encodes as `128`
/// exactly and a flat surface is `(128, 128, 255)`. Decode with
/// `(byte − 128) / 127` (the PBR shader does).
pub fn encode_component(n: f64) -> u8 {
    float::round((127.0 * n + 128.0).clamp(1.0, 255.0)) as u8
}

/// The inverse of [`encode_component`].
pub fn decode_component(b: u8) -> f64 {
    (f64::from(b) - 128.0) / 127.0
}

/// Packs unit normals into an RGBA image (alpha 255).
pub fn encode_normals(normals: &[[f64; 3]], width: u32, rows: u32) -> Image {
    let mut img = Image::new(width, rows);
    for (i, n) in normals.iter().enumerate() {
        let (x, y) = ((i % width as usize) as u32, (i / width as usize) as u32);
        img.set(
            x,
            y,
            [
                encode_component(n[0]),
                encode_component(n[1]),
                encode_component(n[2]),
                255,
            ],
        );
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A perfectly flat surface has no slope anywhere, so every normal
    /// points straight out: z = 1.0 (the plan's `flat_height_gives_up_normal`
    /// acceptance value, ±1e-9) and x = y = 0.
    #[test]
    fn flat_height_gives_up_normal() {
        let n = normals_from_height(&[0.003; 16], 4, 4, 0.01);
        for v in n {
            assert!((v[2] - 1.0).abs() <= 1e-9);
            assert_eq!([v[0], v[1]], [0.0, 0.0]);
        }
    }

    /// A ramp rising 0.1 m per metre along x: the Sobel filter measures the
    /// slope ∂h/∂x = 0.1, and the normal is (−0.1, 0, 1)/√1.01 =
    /// (−0.099504, 0, 0.995037). Checked away from the wrap-around edges.
    #[test]
    fn a_ramp_tilts_the_normal_against_the_slope() {
        let (w, h, texel) = (6u32, 3u32, 0.02);
        let heights: Vec<f64> = (0..w * h).map(|i| 0.1 * f64::from(i % w) * texel).collect();
        let n = normals_from_height(&heights, w, h, texel);
        let mid = n[(w + 2) as usize];
        assert!((mid[0] + 0.1 / 1.01f64.sqrt()).abs() < 1e-12);
        assert!(mid[1].abs() < 1e-12);
        assert!((mid[2] - 1.0 / 1.01f64.sqrt()).abs() < 1e-12);
    }

    /// Normals are unit length wherever the height map is bumpy: the
    /// shader relies on that to light them correctly.
    #[test]
    fn normals_are_unit_length() {
        let heights: Vec<f64> = (0..64).map(|i| 0.001 * f64::from(i * 7 % 11)).collect();
        for v in normals_from_height(&heights, 8, 8, 0.005) {
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-12);
        }
    }

    /// The byte encoding puts 0 at exactly 128, +1 at 255 and −1 at 1, and
    /// decoding 128 gives exactly 0: a flat normal survives the round trip
    /// with no tilt.
    #[test]
    fn normal_bytes_encode_zero_exactly() {
        assert_eq!(encode_component(0.0), 128);
        assert_eq!(encode_component(1.0), 255);
        assert_eq!(encode_component(-1.0), 1);
        assert_eq!(decode_component(128), 0.0);
        assert_eq!(decode_component(255), 1.0);
        for b in 1..=255u8 {
            assert_eq!(encode_component(decode_component(b)), b);
        }
    }

    /// A flat normal map packs to the familiar lavender (128, 128, 255),
    /// with alpha 255.
    #[test]
    fn flat_normals_pack_to_lavender() {
        let img = encode_normals(&[[0.0, 0.0, 1.0]; 6], 3, 2);
        assert_eq!(img.get(2, 1), [128, 128, 255, 255]);
        assert_eq!(img.get(0, 0), [128, 128, 255, 255]);
    }
}
