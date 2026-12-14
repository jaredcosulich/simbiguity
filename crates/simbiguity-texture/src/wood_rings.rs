//! Wood grain and end-grain cross-sections driven by explicit annual growth
//! ring widths and latewood fractions.
//!
//! Separated from [`crate::wood`] to keep both modules concise while
//! re-exporting [`wood_from_rings`] and [`end_grain_from_rings`] from
//! `simbiguity_texture::wood`.

use alloc::vec::Vec;

use simbiguity_math::float;

use crate::image::Image;
use crate::maps::{bake_albedo_dyn, MaterialMaps, Sample};
use crate::noise::Noise;
use crate::wood::{grain_with, wood_shade, wood_with, Figure, WoodParams};
use crate::{apply_albedo_gain, mix3, scale3, smoothstep, TextureError};
use simbiguity_core::Rng;

/// Builds cumulative normalised ring boundaries in `[0, 1]` and clamped per-ring
/// latewood fractions from plain width and latewood slices.
fn build_ring_profile(ring_widths: &[f64], latewood: &[f64]) -> Option<(Vec<f64>, Vec<f64>)> {
    if ring_widths.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for &w in ring_widths {
        if w.is_finite() && w > 0.0 {
            total += w;
        }
    }
    if total <= 1.0e-12 {
        return None;
    }
    let mut cum = Vec::with_capacity(ring_widths.len() + 1);
    let mut lw = Vec::with_capacity(ring_widths.len());
    cum.push(0.0);
    let mut acc = 0.0;
    for (i, &w) in ring_widths.iter().enumerate() {
        let w_pos = if w.is_finite() && w > 0.0 { w } else { 0.0 };
        acc += w_pos;
        cum.push(acc / total);
        let raw_lw = latewood.get(i).copied().unwrap_or(0.35);
        let clamped = if raw_lw.is_finite() {
            float::clamp_f64(raw_lw, 0.08, 0.88)
        } else {
            0.35
        };
        lw.push(clamped);
    }
    if let Some(last) = cum.last_mut() {
        *last = 1.0;
    }
    Some((cum, lw))
}

/// Evaluates the latewood blend factor `[0, 1]` at normalised radial/across-grain
/// coordinate `pos ∈ [0, 1]` against cumulative ring boundaries `cum` and
/// per-ring latewood fractions `lw`.
fn sample_ring_latewood(cum: &[f64], lw: &[f64], pos: f64) -> f64 {
    let p = float::clamp_f64(pos, 0.0, 1.0);
    let idx = cum
        .partition_point(|&c| c <= p)
        .saturating_sub(1)
        .min(lw.len().saturating_sub(1));
    let c0 = cum[idx];
    let c1 = cum[idx + 1];
    let span = (c1 - c0).max(1.0e-12);
    let s = float::clamp_f64((p - c0) / span, 0.0, 1.0);
    let l = lw[idx];
    let edge0 = float::clamp_f64(1.0 - l * 1.15, 0.05, 0.85);
    let edge1 = float::clamp_f64(1.0 - l * 0.25, edge0 + 0.04, 0.96);
    smoothstep(edge0, edge1, s) * (1.0 - smoothstep(0.96, 1.0, s))
}

/// Evaluates an anti-aliased latewood blend factor `[0, 1]` over a texel
/// footprint `dp` (in normalised `[0, 1]` radial/across-grain units) using a
/// 5-tap filter across the texel to prevent concentric moiré when narrow outer
/// rings approach single-texel width.
fn sample_ring_latewood_aa(cum: &[f64], lw: &[f64], pos: f64, dp: f64, wrap: bool) -> f64 {
    const OFFSETS: [f64; 5] = [-0.4, -0.2, 0.0, 0.2, 0.4];
    let mut sum = 0.0;
    for &o in &OFFSETS {
        let p = pos + o * dp;
        let q = if wrap {
            p - float::floor(p)
        } else {
            float::clamp_f64(p, 0.0, 1.0)
        };
        sum += sample_ring_latewood(cum, lw, q);
    }
    sum * 0.2
}

/// A `size × size` tile of longitudinal plank wood grain driven by explicit
/// annual `ring_widths` and per-ring `latewood` fractions (`0..=1`), reusing
/// the earlywood/latewood colouring, pores, ray flecks and relief of
/// [`wood_with`].
///
/// The grain runs along `u` and rings progress in chronological order across
/// `v`, so narrow drought rings show directly as tightly packed dark stripes
/// in the sawn plank. If `ring_widths` contains no positive values, falls back
/// to [`wood_with`].
pub fn wood_from_rings(
    params: &WoodParams,
    ring_widths: &[f64],
    latewood: &[f64],
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let Some((cum, lw)) = build_ring_profile(ring_widths, latewood) else {
        return wood_with(params, seed, size);
    };
    let noise = Noise::new(seed);
    let mean_step = 1.0 / (lw.len() as f64);
    let wander_scale = params.wander * 0.45 * mean_step;
    let dp = 1.0 / f64::from(size.max(1));
    MaterialMaps::bake(size, 0.5, |u, v| {
        let bend = noise.warped(u, v, 1, 3, 3, 0.5, 0.25);
        let pos = v + wander_scale * bend;
        let late = sample_ring_latewood_aa(&cum, &lw, pos, dp, true);
        wood_shade(&noise, params, u, v, late)
    })
}

/// Evaluates one end-grain texel at `(u, v)` against cumulative ring boundaries
/// `cum` and per-ring latewood fractions `lw`.
#[allow(clippy::too_many_arguments)]
fn shade_end_grain_texel(
    noise: &Noise,
    params: &WoodParams,
    cum: &[f64],
    lw: &[f64],
    dp: f64,
    u: f64,
    v: f64,
) -> Sample {
    let wood_radius = 0.425;
    let bark_outer = 0.468;
    let bg_color = [0.91, 0.89, 0.85];
    let bark_dark = scale3(params.latewood, 0.38);
    let bark_mid = scale3(params.latewood, 0.62);
    let pith_color = scale3(params.latewood, 0.45);
    let sapwood_early = scale3(params.earlywood, 1.12);

    let dx = u - 0.5;
    let dy = v - 0.5;
    let dist = float::sqrt(dx * dx + dy * dy);
    let angle = float::atan2(dy, dx);
    let theta = (angle + core::f64::consts::PI) / core::f64::consts::TAU;

    // Gentle organic lobe eccentricity around the trunk circumference.
    let lobe = 0.024 * noise.fbm(theta, 0.17, 3, 2, 3, 0.5) + 0.010 * noise.fbm(u, v, 3, 3, 2, 0.5);
    let local_wood_r = wood_radius * (1.0 + lobe);
    let local_bark_r =
        bark_outer * (1.0 + lobe * 1.15) + 0.008 * noise.fbm(theta, 0.73, 18, 2, 2, 0.5);

    if dist > local_bark_r {
        return Sample {
            albedo: bg_color,
            roughness: 0.92,
            metallic: 0.0,
            height: -0.002,
        };
    }

    if dist > local_wood_r {
        let fissure = noise.fbm(theta, dist * 4.0, 28, 4, 3, 0.5) * 0.5 + 0.5;
        let bark = mix3(bark_dark, bark_mid, smoothstep(0.25, 0.78, fissure));
        return Sample {
            albedo: apply_albedo_gain(bark, params.albedo_gain),
            roughness: 0.92,
            metallic: 0.0,
            height: params.height_scale * (0.0008 * fissure - 0.0003),
        };
    }

    let r_norm = float::clamp_f64(dist / local_wood_r, 0.0, 1.0);
    let late = sample_ring_latewood_aa(cum, lw, r_norm, dp, false);

    // Heartwood (inner ~68%) is warmer and slightly deeper; outer sapwood is paler.
    let sap = smoothstep(0.62, 0.84, r_norm);
    let early_col = mix3(params.earlywood, sapwood_early, sap);
    let late_col = mix3(params.latewood, scale3(params.latewood, 1.08), sap);
    let mut base = mix3(early_col, late_col, late);

    // Pith core at the very centre.
    let pith = 1.0 - smoothstep(0.008, 0.022, r_norm);
    base = mix3(base, pith_color, pith * 0.85);

    // Medullary rays radiating from pith to bark.
    let ray_noise = noise.fbm(theta, r_norm * 0.6, 48, 2, 2, 0.5) * 0.5 + 0.5;
    let ray = (0.35 + 0.65 * float::clamp_f64(params.ray_flecks, 0.0, 1.0))
        * smoothstep(0.62, 0.86, ray_noise)
        * smoothstep(0.03, 0.12, r_norm);

    // Open earlywood pores (cross-section dots).
    let pore_n = noise.value(u * 140.0, v * 140.0, 140, 140);
    let pore = smoothstep(
        1.0 - 0.14 * float::clamp_f64(params.pores, 0.0, 1.0),
        1.0,
        pore_n,
    ) * (1.0 - late);

    // Subtle radial cell-wall micro-texture.
    let cell = noise.value(u * 64.0, v * 64.0, 64, 64) * 2.0 - 1.0;
    let mod_factor = ((1.0 + 0.06 * cell + 0.16 * ray) * (1.0 - 0.42 * pore)).max(0.05);
    let albedo = apply_albedo_gain(scale3(base, mod_factor), params.albedo_gain);
    let roughness = float::clamp_f64(
        params.roughness + 0.10 * late + 0.08 * pore - 0.05 * ray,
        0.10,
        0.96,
    );
    let height = params.height_scale * (0.00025 * late - 0.0004 * pore + 0.00006 * ray);
    Sample {
        albedo,
        roughness,
        metallic: 0.0,
        height,
    }
}

/// A `size × size` end-grain cross-section of a cut trunk driven by explicit
/// annual `ring_widths` and per-ring `latewood` fractions (`0..=1`).
///
/// Concentric rings radiate outward from the pith at `(0.5, 0.5)` with subtle
/// organic growth eccentricity, radial medullary rays, heartwood-to-sapwood
/// tone shift, and a dark fissured bark rim outside the cambium. Falls back to
/// [`wood_with`] if `ring_widths` contains no positive values.
pub fn end_grain_from_rings(
    params: &WoodParams,
    ring_widths: &[f64],
    latewood: &[f64],
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let Some((cum, lw)) = build_ring_profile(ring_widths, latewood) else {
        return wood_with(params, seed, size);
    };
    let noise = Noise::new(seed);
    let dp = 1.0 / (0.425 * f64::from(size.max(1)));
    MaterialMaps::bake(size, 0.5, |u, v| {
        shade_end_grain_texel(&noise, params, &cum, &lw, dp, u, v)
    })
}

/// Albedo-only `size × size` image matching [`wood_from_rings`]`::albedo`
/// bit-for-bit without synthesising normal, height, roughness, or AO maps.
pub fn wood_albedo_from_rings(
    params: &WoodParams,
    ring_widths: &[f64],
    latewood: &[f64],
    seed: u64,
    size: u32,
) -> Result<Image, TextureError> {
    let noise = Noise::new(seed);
    let Some((cum, lw)) = build_ring_profile(ring_widths, latewood) else {
        let figure = Figure::random(&mut Rng::with_stream(seed, 3));
        return bake_albedo_dyn(size, &mut |u, v| grain_with(&noise, params, u, v, figure));
    };
    let mean_step = 1.0 / (lw.len() as f64);
    let wander_scale = params.wander * 0.45 * mean_step;
    let dp = 1.0 / f64::from(size.max(1));
    bake_albedo_dyn(size, &mut |u, v| {
        let bend = noise.warped(u, v, 1, 3, 3, 0.5, 0.25);
        let pos = v + wander_scale * bend;
        let late = sample_ring_latewood_aa(&cum, &lw, pos, dp, true);
        wood_shade(&noise, params, u, v, late)
    })
}

/// Albedo-only `size × size` image matching [`end_grain_from_rings`]`::albedo`
/// bit-for-bit without synthesising normal, height, roughness, or AO maps.
pub fn end_grain_albedo_from_rings(
    params: &WoodParams,
    ring_widths: &[f64],
    latewood: &[f64],
    seed: u64,
    size: u32,
) -> Result<Image, TextureError> {
    let noise = Noise::new(seed);
    let Some((cum, lw)) = build_ring_profile(ring_widths, latewood) else {
        let figure = Figure::random(&mut Rng::with_stream(seed, 3));
        return bake_albedo_dyn(size, &mut |u, v| grain_with(&noise, params, u, v, figure));
    };
    let dp = 1.0 / (0.425 * f64::from(size.max(1)));
    bake_albedo_dyn(size, &mut |u, v| {
        shade_end_grain_texel(&noise, params, &cum, &lw, dp, u, v)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::Species;

    fn row_mean_red(m: &MaterialMaps, y: u32) -> f64 {
        let mut sum = 0u64;
        for x in 0..m.albedo.width {
            sum += u64::from(m.albedo.get(x, y)[0]);
        }
        sum as f64 / f64::from(m.albedo.width)
    }

    /// `wood_from_rings` is bit-deterministic for the same seed and ring series,
    /// and a band of narrow high-latewood drought rings renders darker than a
    /// band of wide well-watered earlywood rings.
    #[test]
    fn wood_from_rings_deterministic_and_shows_drought_band() {
        let params = WoodParams::from_species(Species::OAK);
        let mut widths = alloc::vec![3.5; 24];
        let mut latewood = alloc::vec![0.25; 24];
        for i in 10..18 {
            widths[i] = 0.7;
            latewood[i] = 0.72;
        }

        let a = wood_from_rings(&params, &widths, &latewood, 42, 64).expect("plank a");
        let b = wood_from_rings(&params, &widths, &latewood, 42, 64).expect("plank b");
        assert_eq!(a.albedo.pixels, b.albedo.pixels);
        assert_eq!(a.normal.pixels, b.normal.pixels);

        // Compute mean brightness over the wide early rings (top strip) vs the
        // tightly packed high-latewood drought rings (middle strip).
        let total: f64 = widths.iter().sum();
        let before_drought: f64 = widths[..10].iter().sum();
        let after_drought: f64 = widths[..18].iter().sum();
        let y_drought = (((before_drought + after_drought) * 0.5 / total) * 64.0) as u32;
        let y_normal = ((before_drought * 0.5 / total) * 64.0) as u32;
        assert!(
            row_mean_red(&a, y_drought) < row_mean_red(&a, y_normal),
            "drought band red {} should be darker than normal band {}",
            row_mean_red(&a, y_drought),
            row_mean_red(&a, y_normal)
        );
    }

    /// `end_grain_from_rings` renders a light background outside the bark, a
    /// dark fissured bark rim around `r ≈ 0.45`, and warmer wood rings inside.
    #[test]
    fn end_grain_from_rings_renders_wood_bark_and_background() {
        let params = WoodParams::from_species(Species::OAK);
        let widths = alloc::vec![2.5; 30];
        let latewood = alloc::vec![0.32; 30];
        let a = end_grain_from_rings(&params, &widths, &latewood, 11, 96).expect("disc a");
        let b = end_grain_from_rings(&params, &widths, &latewood, 11, 96).expect("disc b");
        assert_eq!(a.albedo.pixels, b.albedo.pixels);

        // Corner (0, 0) is outside the trunk on the pale background.
        let corner = a.albedo.get(0, 0);
        // Outer bark rim (~44.5% of radius right of center) is dark bark.
        let bark = a.albedo.get(90, 48);
        // Interior wood (~20% of radius right of center) is brighter than bark.
        let wood = a.albedo.get(67, 48);
        assert!(
            corner[0] > 230,
            "background corner should be light: {corner:?}"
        );
        assert!(
            bark[0] < wood[0],
            "bark rim {bark:?} should be darker than interior wood {wood:?}"
        );
    }

    /// Empty or all-zero ring width slices fall back cleanly to `wood_with`
    /// without panicking, and zero texture size returns `TextureError::BadSize`.
    #[test]
    fn ring_grain_handles_empty_widths_and_bad_size() {
        let params = WoodParams::from_species(Species::PINE);
        let fallback = wood_with(&params, 7, 32).expect("wood_with");
        let empty_plank = wood_from_rings(&params, &[], &[], 7, 32).expect("empty plank");
        let zero_disc =
            end_grain_from_rings(&params, &[0.0, -1.0, f64::NAN], &[], 7, 32).expect("zero disc");
        assert_eq!(empty_plank.albedo.pixels, fallback.albedo.pixels);
        assert_eq!(zero_disc.albedo.pixels, fallback.albedo.pixels);
        assert_eq!(
            wood_albedo_from_rings(&params, &[], &[], 7, 32)
                .expect("empty albedo plank")
                .pixels,
            fallback.albedo.pixels
        );
        assert_eq!(
            end_grain_albedo_from_rings(&params, &[0.0], &[], 7, 32)
                .expect("zero albedo disc")
                .pixels,
            fallback.albedo.pixels
        );
        let plank_full = wood_from_rings(&params, &[2.0, 1.0], &[0.3, 0.7], 7, 32).expect("full");
        let plank_alb =
            wood_albedo_from_rings(&params, &[2.0, 1.0], &[0.3, 0.7], 7, 32).expect("albedo");
        assert_eq!(plank_alb.pixels, plank_full.albedo.pixels);
        let disc_full =
            end_grain_from_rings(&params, &[2.0, 1.0], &[0.3, 0.7], 7, 32).expect("disc full");
        let disc_alb = end_grain_albedo_from_rings(&params, &[2.0, 1.0], &[0.3, 0.7], 7, 32)
            .expect("disc albedo");
        assert_eq!(disc_alb.pixels, disc_full.albedo.pixels);
        assert!(wood_from_rings(&params, &[2.0, 2.0], &[0.3, 0.3], 7, 0).is_err());
        assert!(end_grain_from_rings(&params, &[2.0, 2.0], &[0.3, 0.3], 7, 0).is_err());
    }
}
