//! Optional 2D horizontal cloud coverage and cloud-type weather map sampling
//! plus uniform encoding shared by [`crate::clouds::CloudLayer`] and
//! `site/js/shaders/clouds.frag`.
//!
//! Weather maps follow the Schneider & Vos (2015) RGBA8 convention:
//! - `R`: horizontal cloud coverage (`0..=1`).
//! - `G`: continuous cloud type (`0.0` = Stratus, `0.333` = Stratocumulus,
//!   `0.667` = Cumulus, `1.0` = Cumulonimbus) when `A < 0.9`.
//! - `B`: local top-altitude scale (`0.5..=1.0`) when `A < 0.9`.
//! - `A`: `255` for legacy coverage-only textures (preserves `layer.kind` and
//!   full layer top height); `128` (`< 230`) when `G`/`B` carry weather-engine
//!   cloud-type and height modulation.

use simbiguity_math::{float, Vec3};

use crate::scene::{Texture, TextureId};

/// Decoded sample of a 2D cloud weather map at one horizontal world point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherMapSample {
    /// Horizontal cloud coverage multiplier (`0..=1`).
    pub coverage: f64,
    /// Optional continuous cloud-type override in `0.0..=3.0`.
    pub cloud_type: Option<f64>,
    /// Local top-altitude scale factor (`0.5..=1.0`; `1.0` for coverage-only maps).
    pub height_scale: f64,
}

impl WeatherMapSample {
    /// Default unmapped sample: full coverage, no cloud-type override, full height.
    pub const UNMAPPED: WeatherMapSample = WeatherMapSample {
        coverage: 1.0,
        cloud_type: None,
        height_scale: 1.0,
    };

    /// Outside-bounds sample: zero cloud coverage.
    pub const CLEAR: WeatherMapSample = WeatherMapSample {
        coverage: 0.0,
        cloud_type: None,
        height_scale: 1.0,
    };
}

/// Packs one weather-map RGBA8 texel carrying horizontal `coverage` (`0..=1`),
/// continuous `cloud_type` (`0.0..=3.0`), and local `height_scale` (`0.5..=1.0`).
///
/// Alpha is written as `128` so both Rust and GLSL/WGSL recognize the texel as
/// a typed weather map (leaving legacy `A = 255` coverage-only maps unchanged).
pub fn pack_weather_map_texel(coverage: f64, cloud_type: f64, height_scale: f64) -> [u8; 4] {
    let to_u8 = |v: f64| -> u8 {
        if v.is_nan() {
            0
        } else {
            (v.clamp(0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8
        }
    };
    let type01 = (cloud_type / 3.0).clamp(0.0, 1.0);
    let height01 = ((height_scale - 0.5) * 2.0).clamp(0.0, 1.0);
    [to_u8(coverage), to_u8(type01), to_u8(height01), 128]
}

/// Encodes `u_cloudCoverage = [xmin, zmin, 1 / (xmax - xmin), 1 / (zmax - zmin)]`,
/// or `[0.0; 4]` when `coverage_map` is `None` or degenerate.
pub(crate) fn coverage_uniform(coverage_map: Option<(TextureId, [f64; 4])>) -> [f32; 4] {
    if let Some((_, [xmin, zmin, xmax, zmax])) = coverage_map {
        let inv_dx = (1.0 / (xmax - xmin)) as f32;
        let inv_dz = (1.0 / (zmax - zmin)) as f32;
        if inv_dx > 0.0 && inv_dz > 0.0 && inv_dx.is_finite() && inv_dz.is_finite() {
            return [xmin as f32, zmin as f32, inv_dx, inv_dz];
        }
    }
    [0.0; 4]
}

/// Samples an optional 2D horizontal coverage map bilinearly at `(pos.x, pos.z)`.
/// Returns `1.0` when disabled or missing, `0.0` outside the world bounds.
pub(crate) fn sample_coverage_map(
    coverage_map: Option<(TextureId, [f64; 4])>,
    pos: Vec3,
    textures: &[Texture],
) -> f64 {
    sample_weather_map(coverage_map, pos, textures).coverage
}

/// Samples an optional 2D horizontal weather map (coverage, optional continuous
/// cloud type, and local top-height scale) bilinearly at `(pos.x, pos.z)`.
pub fn sample_weather_map(
    coverage_map: Option<(TextureId, [f64; 4])>,
    pos: Vec3,
    textures: &[Texture],
) -> WeatherMapSample {
    let Some((tex_id, [xmin, zmin, xmax, zmax])) = coverage_map else {
        return WeatherMapSample::UNMAPPED;
    };
    let dx = xmax - xmin;
    let dz = zmax - zmin;
    if !(dx.is_finite() && dz.is_finite() && dx > 0.0 && dz > 0.0) {
        return WeatherMapSample::UNMAPPED;
    }
    let u = (pos.x - xmin) / dx;
    let v = (pos.z - zmin) / dz;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return WeatherMapSample::CLEAR;
    }
    let Some(tex) = textures.get(tex_id.0 as usize) else {
        return WeatherMapSample::UNMAPPED;
    };
    let rgba = sample_texture_rgba_bilinear(tex, u, v);
    if rgba[3] < 0.9 {
        WeatherMapSample {
            coverage: rgba[0],
            cloud_type: Some(rgba[1] * 3.0),
            height_scale: 0.5 + 0.5 * rgba[2],
        }
    } else {
        WeatherMapSample {
            coverage: rgba[0],
            cloud_type: None,
            height_scale: 1.0,
        }
    }
}

fn sample_texture_rgba_bilinear(tex: &Texture, u: f64, v: f64) -> [f64; 4] {
    let w = tex.width as usize;
    let h = tex.height as usize;
    if w == 0 || h == 0 || tex.pixels.len() < w * h * 4 {
        return [1.0, 1.0, 1.0, 1.0];
    }
    let fx = (u.clamp(0.0, 1.0) * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
    let fy = (v.clamp(0.0, 1.0) * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
    let x0 = float::floor(fx) as usize;
    let y0 = float::floor(fy) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let mut out = [0.0; 4];
    for (c, slot) in out.iter_mut().enumerate() {
        let at = |x: usize, y: usize| f64::from(tex.pixels[(y * w + x) * 4 + c]) / 255.0;
        let c00 = at(x0, y0);
        let c10 = at(x1, y0);
        let c01 = at(x0, y1);
        let c11 = at(x1, y1);
        let a = c00 + (c10 - c00) * tx;
        let b = c01 + (c11 - c01) * tx;
        *slot = a + (b - a) * ty;
    }
    out
}
