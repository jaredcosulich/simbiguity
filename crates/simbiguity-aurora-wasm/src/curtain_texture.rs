//! Live CIE-spectral aurora curtain emission texture baker with `(kp, e0)`
//! altitude-profile caching and zero-allocation warm updates.

use std::vec::Vec;

use simbiguity_aurora::{AuroraCurtainSim, AuroraState};
use simbiguity_core::Simulation;
use simbiguity_math::float;
use simbiguity_render::Texture;

use crate::spectral::SpectralPrimaries;

/// Spectral curtain texture width (horizontal arc rays).
pub(crate) const CURTAIN_TEX_W: u32 = 192;
/// Spectral curtain texture height (vertical thermosphere altitude 86–320 km).
pub(crate) const CURTAIN_TEX_H: u32 = 48;

/// Lowest thermospheric altitude mapped to curtain bottom (`v = 0`).
pub(crate) const ALT_MIN_KM: f64 = 86.0;
/// Highest thermospheric altitude mapped to curtain top (`v = 1`).
pub(crate) const ALT_MAX_KM: f64 = 320.0;

/// Cached altitude-profile emission samples and reusable ray-weight scratch
/// for [`bake_curtain_texture`], valid while `(kp_index, electron_energy_kev)`
/// stay unchanged.
pub(crate) struct CurtainBakeCache {
    params_key: Option<(u64, u64)>,
    /// Flat `[r, g, b, edge_fade, v]` quintuples per altitude row.
    alt_samples: Vec<f64>,
    /// Flat `[weight, sin_col, cos_col]` triples per horizontal texel column.
    ray_weights: Vec<f64>,
    inv_norm: f64,
    aurora_tint: [f32; 3],
}

impl Default for CurtainBakeCache {
    fn default() -> Self {
        Self {
            params_key: None,
            alt_samples: Vec::with_capacity((CURTAIN_TEX_H as usize) * 5),
            ray_weights: Vec::with_capacity((CURTAIN_TEX_W as usize) * 3),
            inv_norm: 1.0,
            aurora_tint: [0.2, 1.0, 0.35],
        }
    }
}

impl CurtainBakeCache {
    /// Refreshes the altitude emission profile, normalization gain, and mean
    /// linear aurora tint whenever `(kp_index, electron_energy_kev)` changed.
    /// Returns `true` when the cache was recomputed.
    #[inline]
    pub(crate) fn refresh_altitude_profile(
        &mut self,
        state: &AuroraState,
        primaries: &SpectralPrimaries,
    ) -> bool {
        let params_key = (
            state.kp_index.to_bits(),
            state.electron_energy_kev.to_bits(),
        );
        if self.params_key == Some(params_key) {
            return false;
        }
        let h = CURTAIN_TEX_H as usize;
        let model = state.emission_model();
        let mut max_chan = 0.25_f64;
        let mut tint_sum = [0.0_f64; 3];
        self.alt_samples.clear();
        for iy in 0..h {
            let v = (iy as f64 + 0.5) / (h as f64);
            let alt_km = ALT_MIN_KM + v * (ALT_MAX_KM - ALT_MIN_KM);
            let sample = model.sample(alt_km, 1.0);
            let bottom_fade = float::clamp_f64((v / 0.11).min(1.0), 0.0, 1.0);
            let top_fade = float::clamp_f64(((1.0 - v) / 0.18).min(1.0), 0.0, 1.0);
            let edge_fade = bottom_fade * bottom_fade * bottom_fade * top_fade * top_fade;
            let rgb = primaries.emission_to_linear_rgb(&sample);
            self.alt_samples
                .extend_from_slice(&[rgb[0], rgb[1], rgb[2], edge_fade, v]);

            let peak_row = rgb[0].max(rgb[1]).max(rgb[2]) * edge_fade;
            if peak_row * 1.6 > max_chan {
                max_chan = peak_row * 1.6;
            }
            tint_sum[0] += rgb[0] * edge_fade;
            tint_sum[1] += rgb[1] * edge_fade;
            tint_sum[2] += rgb[2] * edge_fade;
        }
        self.inv_norm = 1.0 / max_chan.max(1e-6);
        let max_t = tint_sum[0].max(tint_sum[1]).max(tint_sum[2]).max(1e-6);
        self.aurora_tint = [
            (tint_sum[0] / max_t) as f32,
            (tint_sum[1] / max_t) as f32,
            (tint_sum[2] / max_t) as f32,
        ];
        self.params_key = Some(params_key);
        true
    }
}

/// Evaluates horizontal Alfvénic ray weights `[weight, u, ph]` per curtain
/// texture column into `out` without reallocating after warm-up.
#[inline]
pub(crate) fn compute_curtain_ray_weights(state: &AuroraState, w: usize, out: &mut Vec<f64>) {
    let rays = &state.rays;
    let n_rays = rays.len();
    let t = state.time_s;
    out.clear();
    if n_rays < 2 {
        return;
    }
    for ix in 0..w {
        let u = (ix as f64 + 0.5) / (w as f64);
        let rf = u * ((n_rays - 1) as f64);
        let i0 = (rf as usize).min(n_rays - 1);
        let i1 = (i0 + 1).min(n_rays - 1);
        let frac = rf - (i0 as f64);
        let r0 = &rays[i0];
        let r1 = &rays[i1];
        let flux = r0.flux + (r1.flux - r0.flux) * frac;
        let curl = r0.fold_curl + (r1.fold_curl - r0.fold_curl) * frac;
        let ph = r0.alfven_phase + (r1.alfven_phase - r0.alfven_phase) * frac;

        let fine_beam = 0.55
            + 0.30 * float::sin(u * 110.0 + ph * 1.4 + t * 2.1)
            + 0.22 * float::sin(u * 235.0 - t * 3.4 + ph * 0.7);
        let end_taper = float::sin(u * core::f64::consts::PI);
        let smooth_end = end_taper * end_taper;
        let boost = (1.0 + 0.55 * curl + 0.5 * state.substorm_pulse) * fine_beam.max(0.15);
        let weight = flux * boost * smooth_end;
        let (sin_c, cos_c) = float::sin_cos(u * 30.0 + ph);
        out.extend_from_slice(&[weight, sin_c, cos_c]);
    }
}

/// Rasterizes the cached altitude samples and live horizontal ray weights into
/// `tex`'s RGBA8 sRGB pixel buffer.
#[inline]
pub(crate) fn rasterize_curtain_pixels(
    tex: &mut Texture,
    cache: &CurtainBakeCache,
    primaries: &SpectralPrimaries,
    t: f64,
) {
    let inv_norm = cache.inv_norm;
    let mut px_chunks = tex.pixels.chunks_exact_mut(4);
    for alt in cache.alt_samples.chunks_exact(5) {
        let (r0, g0, b0, fade, v) = (alt[0], alt[1], alt[2], alt[3], alt[4]);
        let (sin_r, cos_r) = float::sin_cos(v * 14.0 - t * 3.2);
        let fade_inv = fade * inv_norm;
        for rw in cache.ray_weights.chunks_exact(3) {
            let (weight, sin_c, cos_c) = (rw[0], rw[1], rw[2]);
            let vertical_shimmer = 0.85 + 0.15 * (sin_r * cos_c + cos_r * sin_c);
            let gain = weight * fade_inv * vertical_shimmer;
            let rr = float::clamp_f64(r0 * gain, 0.0, 1.0);
            let gg = float::clamp_f64(g0 * gain, 0.0, 1.0);
            let bb = float::clamp_f64(b0 * gain, 0.0, 1.0);

            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(rr);
                px[1] = primaries.encode_srgb_u8(gg);
                px[2] = primaries.encode_srgb_u8(bb);
                px[3] = 255;
            }
        }
    }
}

/// Bakes the live `CURTAIN_TEX_W × CURTAIN_TEX_H` spectral emission texture
/// from `AuroraCurtainSim` + `simbiguity-colour` CIE 1931 primaries, using
/// `cache` to avoid recomputing the altitude profile when `(kp, e0)` is
/// unchanged and performing zero heap allocations on warm steps.
///
/// Also returns the mean linear RGB aurora tint for dynamic mountain lighting
/// and `SkyIbl` updates.
pub(crate) fn bake_curtain_texture(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    cache: &mut CurtainBakeCache,
) -> [f32; 3] {
    let w = CURTAIN_TEX_W as usize;
    let h = CURTAIN_TEX_H as usize;
    if tex.pixels.len() != w * h * 4 {
        tex.pixels.resize(w * h * 4, 255);
        tex.width = CURTAIN_TEX_W;
        tex.height = CURTAIN_TEX_H;
    }

    let state = sim.state();
    if state.rays.len() < 2 {
        return [0.2, 1.0, 0.35];
    }

    cache.refresh_altitude_profile(state, primaries);
    compute_curtain_ray_weights(state, w, &mut cache.ray_weights);
    rasterize_curtain_pixels(tex, cache, primaries, state.time_s);
    cache.aurora_tint
}

#[cfg(test)]
mod tests {
    use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraInput};
    use simbiguity_core::{Seconds, Simulation};

    use super::*;

    fn test_sim() -> AuroraCurtainSim {
        let mut sim = AuroraCurtainSim::new(AuroraConfig {
            ray_count: 32,
            kp_index: 4.0,
            electron_energy_kev: 3.5,
            shear_rate: 1.4,
            span: 112.0,
            seed: 42,
        })
        .expect("valid aurora config");
        sim.step(Seconds(0.2));
        sim
    }

    /// `CurtainBakeCache::refresh_altitude_profile` hits on unchanged `(kp, e0)`
    /// and invalidates immediately when either geomagnetic parameter changes.
    #[test]
    fn curtain_cache_hits_on_same_params_and_invalidates_on_change() {
        let mut sim = test_sim();
        let primaries = SpectralPrimaries::compute();
        let mut cache = CurtainBakeCache::default();

        assert!(cache.refresh_altitude_profile(sim.state(), &primaries));
        assert!(!cache.refresh_altitude_profile(sim.state(), &primaries));
        assert_eq!(cache.alt_samples.len(), (CURTAIN_TEX_H as usize) * 5);

        sim.step(Seconds(0.16));
        assert!(!cache.refresh_altitude_profile(sim.state(), &primaries));

        sim.apply(AuroraInput::SetElectronEnergyKev(0.8));
        assert!(cache.refresh_altitude_profile(sim.state(), &primaries));
        assert!(!cache.refresh_altitude_profile(sim.state(), &primaries));

        sim.apply(AuroraInput::SetKp(7.5));
        assert!(cache.refresh_altitude_profile(sim.state(), &primaries));
    }

    /// `compute_curtain_ray_weights` fills `w * 3` finite non-negative weights
    /// that taper smoothly near both arc ends and grow during substorm pulses.
    #[test]
    fn compute_curtain_ray_weights_tapers_ends_and_responds_to_substorm() {
        let mut sim = test_sim();
        let mut quiet_w = Vec::new();
        compute_curtain_ray_weights(sim.state(), CURTAIN_TEX_W as usize, &mut quiet_w);
        assert_eq!(quiet_w.len(), (CURTAIN_TEX_W as usize) * 3);
        let mid_idx = (CURTAIN_TEX_W as usize / 2) * 3;
        assert!(quiet_w[0] < quiet_w[mid_idx]);
        assert!(quiet_w[quiet_w.len() - 3] < quiet_w[mid_idx]);

        sim.apply(AuroraInput::TriggerSubstormPulse(2.0));
        let mut storm_w = Vec::new();
        compute_curtain_ray_weights(sim.state(), CURTAIN_TEX_W as usize, &mut storm_w);
        assert!(storm_w[mid_idx] > quiet_w[mid_idx]);
    }

    /// Warm cached `bake_curtain_texture` produces bit-identical RGBA8 pixels
    /// and tint compared to a freshly initialized uncached bake across steps.
    #[test]
    fn cached_curtain_bake_matches_cold_bake_bit_for_bit() {
        let mut sim = test_sim();
        let primaries = SpectralPrimaries::compute();
        let mut warm_cache = CurtainBakeCache::default();
        let mut warm_tex = Texture {
            width: 0,
            height: 0,
            pixels: Vec::new(),
            srgb: true,
        };
        let _ = bake_curtain_texture(&mut warm_tex, &sim, &primaries, &mut warm_cache);

        for _ in 0..4 {
            sim.step(Seconds(0.16));
            let warm_tint = bake_curtain_texture(&mut warm_tex, &sim, &primaries, &mut warm_cache);

            let mut cold_cache = CurtainBakeCache::default();
            let mut cold_tex = Texture {
                width: CURTAIN_TEX_W,
                height: CURTAIN_TEX_H,
                pixels: std::vec![0u8; (CURTAIN_TEX_W * CURTAIN_TEX_H * 4) as usize],
                srgb: true,
            };
            let cold_tint = bake_curtain_texture(&mut cold_tex, &sim, &primaries, &mut cold_cache);

            assert_eq!(warm_tint, cold_tint);
            assert_eq!(warm_tex.pixels, cold_tex.pixels);
        }
    }
}
