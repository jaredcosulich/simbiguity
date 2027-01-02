//! Setup-coupled depth-limited breaking march and radiation-stress forcing
//! updates using cached bathymetry wave kinematics.

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;

use crate::breaking::{
    battjes_janssen_dissipation, mccowan_max_height, plunge_factor_for, wave_energy_density,
    DEFAULT_BJ_ALPHA,
};
use crate::currents::{compute_radiation_forcing, smooth_wet_field};
use crate::dispersion::{GRAVITY, SEAWATER_DENSITY};
use crate::sim::{zero_f64_vec, SurfZone};

/// Flat slab offsets (`0..7` blocks of `len`, followed by `height` entries for
/// `row_h_in`) inside [`WaveCache::buf`].
pub(crate) const OFF_CG_COS: usize = 0;
pub(crate) const OFF_SXX_K: usize = 1;
pub(crate) const OFF_SXY_K: usize = 2;
pub(crate) const OFF_SYY_K: usize = 3;
const OFF_SXX: usize = 4;
const OFF_SXY: usize = 5;
const OFF_SYY: usize = 6;

/// Pre-allocated per-cell wave-kinematics and radiation-stress slab so
/// setup-coupled wave-breaking and forcing updates stay allocation-free with a
/// single backing vector.
#[derive(Debug, Clone)]
pub(crate) struct WaveCache {
    pub(crate) len: usize,
    pub(crate) buf: Vec<f64>,
    pub(crate) xi0: f64,
}

impl WaveCache {
    #[inline(never)]
    pub(crate) fn new(len: usize, height: usize) -> Self {
        Self {
            len,
            buf: zero_f64_vec(7 * len + height),
            xi0: 0.0,
        }
    }

    #[inline(always)]
    pub(crate) fn set_field(&mut self, block: usize, idx: usize, val: f64) {
        self.buf[block * self.len + idx] = val;
    }

    #[inline(always)]
    pub(crate) fn row_h_in(&self, iz: usize) -> f64 {
        self.buf[7 * self.len + iz]
    }

    #[inline(always)]
    pub(crate) fn set_row_h_in(&mut self, iz: usize, val: f64) {
        self.buf[7 * self.len + iz] = val;
    }
}

struct ForcingConstants {
    dx: f64,
    freq: f64,
    gamma_b: f64,
    plunge_factor: f64,
    norm_scale: f64,
    inv_rho_g: f64,
}

/// Evaluates Battjes–Janssen breaking dissipation with a continuous onset ramp,
/// McCowan depth-limited height cap, and normalized breaker intensity for a
/// single breaking cell (`h_trial >= h_max`), returning
/// `(h_clamped, flux_clamped, breaker_intensity)`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn eval_breaking_cell(
    flux_prev: f64,
    cg_cos: f64,
    h_trial: f64,
    h_max: f64,
    dx: f64,
    freq: f64,
    inv_rho_g: f64,
    norm_scale: f64,
) -> (f64, f64, f64) {
    let diss = battjes_janssen_dissipation(freq, h_trial, h_max, DEFAULT_BJ_ALPHA);
    let onset_ramp = ((h_trial - h_max) / (0.08 * h_max.max(0.1))).clamp(0.0, 1.0);
    let flux_after = (flux_prev - onset_ramp * diss * dx).max(0.0);
    let e_diss = flux_after / cg_cos;
    let h_diss = sqrt((e_diss * inv_rho_g).max(0.0));
    let h_clamped = h_diss.min(h_max);
    let flux_clamped = wave_energy_density(h_clamped) * cg_cos;
    let drop = ((flux_prev - flux_clamped) / dx).max(0.0);

    let raw_int = (drop / norm_scale).clamp(0.0, 1.4);
    let onset_boost = ((h_trial - h_max) / (0.25 * h_max.max(0.1))).clamp(0.0, 1.0);
    let brk = (raw_int * 0.85 + onset_boost * 0.45).clamp(0.0, 1.0);
    (h_clamped, flux_clamped, brk)
}

/// Marches depth-limited wave height, breaking intensity, and radiation stress
/// along one cross-shore transect (`iz`) using total water depth `h + η̄`,
/// returning `Some((onset_depth, onset_height))` at the first breaking cell.
#[inline(never)]
fn solve_row_wave_forcing(
    sim: &mut SurfZone,
    iz: usize,
    c: &ForcingConstants,
) -> Option<(f64, f64)> {
    let w = sim.params.width;
    let len = sim.wave_cache.len;
    let row = iz * w;
    let h_in_raw = sim.wave_cache.row_h_in(iz);
    let mut flux_prev = 0.0_f64;
    let mut started = false;
    let mut onset = None;
    let off_cg = OFF_CG_COS * len;
    let off_sxx_k = OFF_SXX_K * len;
    let off_sxy_k = OFF_SXY_K * len;
    let off_syy_k = OFF_SYY_K * len;
    let off_sxx = OFF_SXX * len;
    let off_sxy = OFF_SXY * len;
    let off_syy = OFF_SYY * len;

    for ix in 0..w {
        let idx = row + ix;
        let still_h = -sim.bed[idx];
        if still_h <= 0.04 {
            sim.wave_height[idx] = 0.0;
            sim.breaker_intensity[idx] = 0.0;
            sim.curl_amount[idx] = 0.0;
            sim.wave_cache.buf[off_sxx + idx] = 0.0;
            sim.wave_cache.buf[off_sxy + idx] = 0.0;
            sim.wave_cache.buf[off_syy + idx] = 0.0;
            continue;
        }

        let total_depth = (still_h + sim.setup[idx]).max(0.0);
        let cg_cos = sim.wave_cache.buf[off_cg + idx];
        let h_max = mccowan_max_height(total_depth, c.gamma_b);
        let (h_loc, brk_int) = if !started {
            let h_in = h_in_raw.min(h_max);
            flux_prev = wave_energy_density(h_in) * cg_cos;
            started = true;
            (h_in, 0.0)
        } else {
            let e_trial = (flux_prev / cg_cos).max(0.0);
            let h_trial = sqrt((e_trial * c.inv_rho_g).max(0.0));
            if h_trial < h_max {
                flux_prev = wave_energy_density(h_trial) * cg_cos;
                (h_trial, 0.0)
            } else {
                if onset.is_none() {
                    onset = Some((total_depth, h_max));
                }
                let (h_clamped, flux_clamped, brk) = eval_breaking_cell(
                    flux_prev,
                    cg_cos,
                    h_trial,
                    h_max,
                    c.dx,
                    c.freq,
                    c.inv_rho_g,
                    c.norm_scale,
                );
                flux_prev = flux_clamped;
                (h_clamped, brk)
            }
        };

        let h2 = h_loc * h_loc;
        sim.wave_height[idx] = h_loc;
        sim.breaker_intensity[idx] = brk_int;
        sim.curl_amount[idx] = brk_int * c.plunge_factor;
        let sxx_k = sim.wave_cache.buf[off_sxx_k + idx];
        let sxy_k = sim.wave_cache.buf[off_sxy_k + idx];
        let syy_k = sim.wave_cache.buf[off_syy_k + idx];
        sim.wave_cache.buf[off_sxx + idx] = h2 * sxx_k;
        sim.wave_cache.buf[off_sxy + idx] = h2 * sxy_k;
        sim.wave_cache.buf[off_syy + idx] = h2 * syy_k;
    }

    onset
}

/// Allocation-free update of depth-limited wave heights, breaking intensity,
/// and total-depth (`h + η̄`) radiation-stress forcing using the current
/// `setup` field and cached bathymetry wave kinematics.
#[inline(never)]
pub(crate) fn update_wave_forcing<const USE_SIMD: bool>(sim: &mut SurfZone) {
    let w = sim.params.width;
    let h = sim.params.height;
    let len = sim.wave_cache.len;
    let dx = sim.params.cell_size;
    let freq = 1.0 / sim.params.wave_period;
    let h0 = sim.params.offshore_height;
    let fc = ForcingConstants {
        dx,
        freq,
        gamma_b: sim.params.gamma_b,
        plunge_factor: plunge_factor_for(sim.wave_cache.xi0),
        norm_scale: (0.20 * SEAWATER_DENSITY * GRAVITY * freq * h0 * h0).max(1.0),
        inv_rho_g: 8.0 / (SEAWATER_DENSITY * GRAVITY),
    };
    let mid_row = h / 2;
    let mut onset_depth = 0.0_f64;
    let mut onset_height = 0.0_f64;

    for iz in 0..h {
        let row_onset = solve_row_wave_forcing(sim, iz, &fc);
        if iz == mid_row {
            if let Some((d, bh)) = row_onset {
                onset_depth = d;
                onset_height = bh;
            }
        }
    }

    let (_, stress) = sim.wave_cache.buf.split_at_mut(OFF_SXX * len);
    let (sxx, rest) = stress.split_at_mut(len);
    let (sxy, rest) = rest.split_at_mut(len);
    let (syy, _) = rest.split_at_mut(len);
    smooth_wet_field::<USE_SIMD>(w, h, &sim.bed, sxx, &mut sim.scratch_a);
    smooth_wet_field::<USE_SIMD>(w, h, &sim.bed, sxy, &mut sim.scratch_a);
    smooth_wet_field::<USE_SIMD>(w, h, &sim.bed, syy, &mut sim.scratch_a);

    compute_radiation_forcing::<USE_SIMD>(
        w,
        h,
        dx,
        &sim.bed,
        &sim.setup,
        sxx,
        sxy,
        syy,
        &mut sim.force_x,
        &mut sim.force_z,
    );

    sim.summary.breaking_depth = onset_depth;
    sim.summary.breaking_height = onset_height;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SurfParams;

    /// Verifies `eval_breaking_cell` ramps smoothly from zero excess at breaking
    /// onset, caps height at `h_max` when breaking strongly, and grows breaker
    /// intensity monotonically with excess wave height.
    #[test]
    fn eval_breaking_cell_ramps_smoothly_and_caps_at_h_max() {
        let inv_rho_g = 8.0 / (SEAWATER_DENSITY * GRAVITY);
        let freq = 0.1;
        let dx = 1.25;
        let cg_cos = 4.0;
        let h_max = 1.2;
        let norm_scale = (0.20 * SEAWATER_DENSITY * GRAVITY * freq * 1.5 * 1.5).max(1.0);

        // Exactly at onset (h_trial == h_max): onset_ramp == 0, no discontinuous drop.
        let flux_at_onset = wave_energy_density(h_max) * cg_cos;
        let (h0, f0, b0) = eval_breaking_cell(
            flux_at_onset,
            cg_cos,
            h_max,
            h_max,
            dx,
            freq,
            inv_rho_g,
            norm_scale,
        );
        assert!((h0 - h_max).abs() < 1e-12);
        assert!((f0 - flux_at_onset).abs() < 1e-9);
        assert!(b0.abs() < 1e-12);

        // Slight overshoot: continuous ramp keeps breaker intensity small and positive.
        let h_slight = h_max * 1.02;
        let flux_slight = wave_energy_density(h_slight) * cg_cos;
        let (h1, f1, b1) = eval_breaking_cell(
            flux_slight,
            cg_cos,
            h_slight,
            h_max,
            dx,
            freq,
            inv_rho_g,
            norm_scale,
        );
        assert!(h1 <= h_max + 1e-12);
        assert!(f1 < flux_slight);
        assert!(b1 > 0.0 && b1 < 0.5);

        // Strong overshoot: capped cleanly at h_max with stronger breaker intensity.
        let h_strong = h_max * 1.35;
        let flux_strong = wave_energy_density(h_strong) * cg_cos;
        let (h2, f2, b2) = eval_breaking_cell(
            flux_strong,
            cg_cos,
            h_strong,
            h_max,
            dx,
            freq,
            inv_rho_g,
            norm_scale,
        );
        assert!((h2 - h_max).abs() < 1e-12);
        assert!(f2 < flux_strong);
        assert!(b2 > b1 && b2 <= 1.0);
    }

    /// Verifies `update_wave_forcing` couples positive `setup` into the McCowan
    /// breaking cap (`h + η̄`), raising depth-limited surf-zone wave heights
    /// relative to zero setup and keeping scalar/SIMD outputs bit-identical.
    #[test]
    fn update_wave_forcing_couples_total_depth_and_matches_scalar() {
        let mut sim_zero = SurfZone::planar(SurfParams {
            width: 48,
            height: 8,
            ..SurfParams::default()
        })
        .expect("planar beach");
        let mut sim_setup = sim_zero.clone();
        for i in 0..sim_setup.bed.len() {
            if -sim_setup.bed[i] > 0.2 {
                sim_setup.setup[i] = 0.25;
            }
        }
        let mut sim_scalar = sim_setup.clone();

        update_wave_forcing::<true>(&mut sim_zero);
        update_wave_forcing::<true>(&mut sim_setup);
        update_wave_forcing::<false>(&mut sim_scalar);

        // Positive setup raises depth-limited breaking height inside the surf zone.
        let mid_row = sim_zero.params.height / 2 * sim_zero.params.width;
        let mut saw_higher = false;
        for ix in 0..sim_zero.params.width {
            let idx = mid_row + ix;
            if sim_zero.breaker_intensity[idx] > 0.0 && -sim_zero.bed[idx] > 0.4 {
                assert!(sim_setup.wave_height[idx] > sim_zero.wave_height[idx]);
                saw_higher = true;
            }
            assert_eq!(
                sim_setup.force_x[idx].to_bits(),
                sim_scalar.force_x[idx].to_bits()
            );
            assert_eq!(
                sim_setup.force_z[idx].to_bits(),
                sim_scalar.force_z[idx].to_bits()
            );
        }
        assert!(saw_higher, "expected breaking cells in planar surf zone");
    }
}
