//! Procedural PBR textures and OFC fault stress colormap for the 3D earthquake scene.

use std::vec;

use simbiguity_colour::blackbody_rgb;
use simbiguity_math::float::{clamp_f64, cos, powf, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{catalog_material, Finish, Heightfield, Texture};

use crate::scene3d::geometry::{CUT_Z, DOMAIN_MAX_X, DOMAIN_MIN_X, DOMAIN_MIN_Z};

/// Procedural texture size for terrain, strata, and building facades.
pub(crate) const TEX_SIZE: u32 = 128;
/// OFC fault stress/rupture texture resolution.
pub(crate) const FAULT_TEX_SIZE: u32 = 64;

/// Deterministic value hash in `[-1, 1]` for procedural rock and soil grain.
#[inline]
pub(crate) fn grain_noise(ix: usize, iz: usize) -> f64 {
    let mut h = (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    let u = ((h >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
    u * 2.0 - 1.0
}

/// Linear RGB `[0..=1]` to sRGB `u8`.
#[inline]
pub(crate) fn lin_to_srgb_u8(v: f64) -> u8 {
    let c = clamp_f64(v, 0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * powf(c, 1.0 / 2.4) - 0.055
    };
    (clamp_f64(s, 0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Evaluates sunlit outdoor sky radiance (linear RGB) for `SkyIbl`.
pub(crate) fn sky_radiance(dir: Vec3, sun_dir: Vec3) -> [f64; 3] {
    let up = dir.y.clamp(-1.0, 1.0);
    if up < 0.0 {
        let t = (-up).clamp(0.0, 1.0);
        return [
            1.6 * (1.0 - 0.45 * t),
            1.4 * (1.0 - 0.48 * t),
            1.1 * (1.0 - 0.52 * t),
        ];
    }
    let horizon = powf(1.0 - up, 2.4);
    let sun_dot = dir.dot(sun_dir).max(0.0);
    let sun_halo = powf(sun_dot, 16.0) * 4.5;
    let r = 2.0 + 3.2 * horizon + sun_halo * 1.15;
    let g = 3.4 + 2.8 * horizon + sun_halo * 0.96;
    let b = 6.2 + 2.0 * horizon + sun_halo * 0.72;
    [r, g, b]
}

/// Bakes the 128×128 sunlit valley terrain albedo texture (meadow grass,
/// alluvial town grid, hillside rock, and fault trace).
pub(crate) fn bake_terrain_texture(hf: &impl Heightfield) -> Texture {
    let s = TEX_SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];
    for iz in 0..s {
        let vz = (iz as f64 + 0.5) / s as f64;
        let z = DOMAIN_MIN_Z + vz * (CUT_Z - DOMAIN_MIN_Z);
        for ix in 0..s {
            let ux = (ix as f64 + 0.5) / s as f64;
            let x = DOMAIN_MIN_X + ux * (DOMAIN_MAX_X - DOMAIN_MIN_X);
            let h = hf.height_at(x, z);
            let g = 0.025 * grain_noise(ix, iz) + 0.015 * grain_noise(ix / 2, iz / 2);

            let hill_t = clamp_f64((h - 0.25) / 2.2, 0.0, 1.0);
            let rock_t = clamp_f64((h - 1.8) / 1.4, 0.0, 1.0);

            let mut r = 0.16 + 0.14 * hill_t + 0.10 * rock_t + g;
            let mut gr = 0.24 + 0.05 * hill_t - 0.04 * rock_t + g * 0.9;
            let mut b = 0.11 + 0.04 * hill_t + 0.09 * rock_t + g * 0.7;

            if z.abs() < 9.2 && x > -4.5 && x < 17.5 {
                let near_row = ((x + 2.0).abs().min((x - 5.0).abs()).min((x - 15.0).abs())) < 1.3;
                let near_road = (z + 1.5).abs() < 0.45 || (z - 5.1).abs() < 0.45;
                if near_row || near_road {
                    r = 0.22 + g * 0.5;
                    gr = 0.21 + g * 0.5;
                    b = 0.19 + g * 0.5;
                }
            }

            let fault_dist = (x + 10.0 - 0.4 * sin(z * 0.22)).abs();
            if fault_dist < 0.45 {
                let ft = 1.0 - fault_dist / 0.45;
                r = r * (1.0 - 0.45 * ft) + 0.32 * 0.45 * ft;
                gr = gr * (1.0 - 0.45 * ft) + 0.20 * 0.45 * ft;
                b = b * (1.0 - 0.45 * ft) + 0.13 * 0.45 * ft;
            }

            let off = (iz * s + ix) * 4;
            pixels[off] = lin_to_srgb_u8(r);
            pixels[off + 1] = lin_to_srgb_u8(gr);
            pixels[off + 2] = lin_to_srgb_u8(b);
            pixels[off + 3] = 255;
        }
    }
    Texture {
        width: TEX_SIZE,
        height: TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Bakes the 128×128 geological strata cutaway texture using catalog sandstone,
/// shale/slate, and basement granite colours with realistic dipping beds.
pub(crate) fn bake_strata_texture() -> Texture {
    let soil = catalog_material("soil", Finish::Raw, 0.0, 1).color;
    let sandstone = catalog_material("sandstone", Finish::Raw, 0.0, 2).color;
    let shale = catalog_material("slate", Finish::Raw, 0.0, 3).color;
    let granite = catalog_material("granite", Finish::Raw, 0.0, 4).color;

    let s = TEX_SIZE as usize;
    let mut pixels = vec![0u8; s * s * 4];
    for iy in 0..s {
        let v = (iy as f64 + 0.5) / s as f64;
        for ix in 0..s {
            let u = (ix as f64 + 0.5) / s as f64;
            let fold = 0.032 * sin(u * 11.0 + 0.7) + 0.014 * cos(u * 23.0);
            let fault_throw = if u < 0.25 { -0.045 } else { 0.025 };
            let depth_v = clamp_f64(v + fold + fault_throw, 0.0, 1.0);
            let grain = 0.022 * grain_noise(ix, iy) + 0.016 * grain_noise(ix / 2, iy / 2);
            let band = 0.03 * sin(depth_v * 58.0);

            let base = if depth_v > 0.88 {
                soil
            } else if depth_v > 0.62 {
                sandstone
            } else if depth_v > 0.34 {
                shale
            } else {
                granite
            };

            let mut r = f64::from(base[0]) + grain + band;
            let mut g = f64::from(base[1]) + grain * 0.9 + band * 0.8;
            let mut b = f64::from(base[2]) + grain * 0.8 + band * 0.6;

            let f_dist = (u - 0.25).abs();
            if f_dist < 0.012 {
                let k = 1.0 - f_dist / 0.012;
                r = r * (1.0 - 0.6 * k) + 0.08 * k;
                g = g * (1.0 - 0.6 * k) + 0.05 * k;
                b = b * (1.0 - 0.6 * k) + 0.04 * k;
            }

            let off = (iy * s + ix) * 4;
            pixels[off] = lin_to_srgb_u8(r);
            pixels[off + 1] = lin_to_srgb_u8(g);
            pixels[off + 2] = lin_to_srgb_u8(b);
            pixels[off + 3] = 255;
        }
    }
    Texture {
        width: TEX_SIZE,
        height: TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Bakes a realistic facade albedo texture with window bays for a building tier
/// (`tier = 0`: brick 2-storey house, `1`: concrete/sandstone 6-storey mid-rise,
/// `2`: slate/glass 20-storey tower).
pub(crate) fn bake_building_texture(tier: u8) -> Texture {
    let base = match tier {
        0 => {
            let c = catalog_material("brick", Finish::Raw, 0.0, 11).color;
            [
                (c[0] * 1.45).min(0.85),
                (c[1] * 1.25).min(0.65),
                (c[2] * 1.15).min(0.55),
            ]
        }
        1 => {
            let c = catalog_material("sandstone", Finish::Raw, 0.0, 22).color;
            [
                (c[0] * 1.35).min(0.90),
                (c[1] * 1.35).min(0.88),
                (c[2] * 1.30).min(0.84),
            ]
        }
        _ => {
            let c = catalog_material("concrete", Finish::Raw, 0.0, 33).color;
            [
                (c[0] * 1.05).min(0.72),
                (c[1] * 1.15).min(0.78),
                (c[2] * 1.28).min(0.86),
            ]
        }
    };
    let s = 64usize;
    let mut pixels = vec![0u8; s * s * 4];
    let floors = match tier {
        0 => 2,
        1 => 6,
        _ => 16,
    };
    let cols = match tier {
        0 => 3,
        1 => 4,
        _ => 6,
    };
    for iy in 0..s {
        let v = (iy as f64 + 0.5) / s as f64;
        let fy = (v * floors as f64).fract();
        for ix in 0..s {
            let u = (ix as f64 + 0.5) / s as f64;
            let fx = (u * cols as f64).fract();
            let g = 0.018 * grain_noise(ix, iy);
            let is_window =
                fy > 0.24 && fy < 0.76 && fx > 0.18 && fx < 0.82 && v < 0.94 && v > 0.05;
            let (r, gr, b) = if is_window {
                match tier {
                    0 => (0.20 + g, 0.27 + g, 0.36 + g),
                    1 => (0.18 + g, 0.26 + g, 0.38 + g),
                    _ => (0.18 + g, 0.32 + g, 0.48 + g),
                }
            } else {
                (
                    f64::from(base[0]) + g,
                    f64::from(base[1]) + g * 0.9,
                    f64::from(base[2]) + g * 0.8,
                )
            };
            let off = (iy * s + ix) * 4;
            pixels[off] = lin_to_srgb_u8(r);
            pixels[off + 1] = lin_to_srgb_u8(gr);
            pixels[off + 2] = lin_to_srgb_u8(b);
            pixels[off + 3] = 255;
        }
    }
    Texture {
        width: s as u32,
        height: s as u32,
        pixels,
        srgb: true,
    }
}

/// Encodes a 16-bit normalised stress texel `[0..=65535]` from OFC cell stress.
#[inline]
pub fn quantize_stress_u16(stress: f64, threshold: f64) -> u16 {
    if !stress.is_finite() || !threshold.is_finite() || threshold <= 0.0 {
        return 0;
    }
    let norm = clamp_f64(stress / threshold, 0.0, 1.0);
    (norm * 65535.0 + 0.5) as u16
}

/// Maps normalised stress `[0..1]` and rupture flash `[0..1]` to RGBA8 using
/// cool-blue → amber → hot incandescent colours via `simbiguity_colour::blackbody_rgb`.
pub(crate) fn stress_to_rgba(norm: f64, flash: f64) -> [u8; 4] {
    let t = clamp_f64(norm, 0.0, 1.0);
    let (mut r, mut g, mut b) = if t < 0.55 {
        let u = t / 0.55;
        (0.05 + 0.14 * u, 0.11 + 0.24 * u, 0.28 + 0.16 * u)
    } else {
        let u = (t - 0.55) / 0.45;
        let bb = blackbody_rgb(1200.0 + u * 2400.0);
        (
            0.19 + bb[0] * 0.78,
            0.35 * (1.0 - 0.5 * u) + bb[1] * 0.62,
            0.44 * (1.0 - u) + bb[2] * 0.25,
        )
    };
    if flash > 0.02 {
        let f = clamp_f64(flash, 0.0, 1.0);
        let hot = blackbody_rgb(4800.0);
        r = r * (1.0 - f) + hot[0] * f;
        g = g * (1.0 - f) + hot[1] * f;
        b = b * (1.0 - f) + hot[2] * f;
    }
    [lin_to_srgb_u8(r), lin_to_srgb_u8(g), lin_to_srgb_u8(b), 255]
}
