//! Cross-shore wave shoaling, Snell refraction, McCowan / Battjes–Janssen
//! breaking march, and Longuet-Higgins & Stewart radiation-stress forcing.

use alloc::vec;

use simbiguity_math::float::{cos, sin, sqrt};

use crate::breaking::{
    battjes_janssen_dissipation, classify_breaker, curl_profile, iribarren_from_period,
    mccowan_max_height, wave_energy_density, DEFAULT_BJ_ALPHA,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::currents::MIN_CIRC_DEPTH;
use crate::currents::{
    compute_radiation_forcing, radiation_stress, smooth_wet_field, wave_setdown,
};
use crate::dispersion::{
    angular_frequency_from_period, deep_phase_speed, group_ratio_n, refract_angle,
    refraction_coefficient, shoaling_coefficient, wavenumber, GRAVITY, SEAWATER_DENSITY,
};
use crate::sim::SurfZone;

struct RowConstants {
    omega: f64,
    freq: f64,
    c0: f64,
    k0: f64,
    theta0: f64,
    h0: f64,
    gamma_b: f64,
    xi0: f64,
    dx: f64,
}

struct RowSummary {
    onset_depth: f64,
    onset_height: f64,
    setdown_sum: f64,
    setdown_cnt: usize,
}

/// Marches wave energy flux, phase, refraction, breaking dissipation, and
/// radiation stress tensors along one cross-shore transect (`iz`).
fn solve_row_shoaling(
    sim: &mut SurfZone,
    iz: usize,
    c: &RowConstants,
    sxx: &mut [f64],
    sxy: &mut [f64],
    syy: &mut [f64],
) -> RowSummary {
    let w = sim.params.width;
    let row = iz * w;
    let z_m = (iz as f64 + 0.5) * c.dx;
    let mut flux_prev = 0.0_f64;
    let mut started = false;
    let mut broken_in_row = false;
    let mut phi = c.k0 * sin(c.theta0) * z_m;
    let mut k_prev = c.k0;
    let mut cos_prev = cos(c.theta0);

    let mut summary = RowSummary {
        onset_depth: 0.0,
        onset_height: 0.0,
        setdown_sum: 0.0,
        setdown_cnt: 0,
    };

    for ix in 0..w {
        let idx = row + ix;
        let depth = -sim.bed[idx];
        if depth <= 0.04 {
            sim.wave_height[idx] = 0.0;
            sim.wavenumber_field[idx] = k_prev;
            sim.ray_angle[idx] = 0.0;
            sim.phase[idx] = phi;
            sim.breaker_intensity[idx] = 0.0;
            sim.curl_amount[idx] = 0.0;
            continue;
        }

        let k = wavenumber(c.omega, depth);
        let phase_c = if k > 0.0 { c.omega / k } else { c.c0 };
        let n = group_ratio_n(k, depth);
        let cg = (n * phase_c).max(0.05);
        let theta = refract_angle(c.theta0, c.c0, phase_c);
        let cos_t = cos(theta).abs().max(0.15);

        if ix > 0 {
            phi += 0.5 * (k_prev * cos_prev + k * cos_t) * c.dx;
        }
        k_prev = k;
        cos_prev = cos_t;

        let h_max = mccowan_max_height(depth, c.gamma_b);
        let (h_loc, brk_int) = if !started {
            let ks = shoaling_coefficient(c.omega, depth);
            let kr = refraction_coefficient(c.theta0, theta);
            let h_in = (c.h0 * ks * kr).min(h_max);
            flux_prev = wave_energy_density(h_in) * cg * cos_t;
            started = true;
            summary.setdown_sum += wave_setdown(k, h_in, depth);
            summary.setdown_cnt += 1;
            (h_in, 0.0)
        } else {
            let e_trial = (flux_prev / (cg * cos_t)).max(0.0);
            let h_trial = sqrt((8.0 * e_trial / (SEAWATER_DENSITY * GRAVITY)).max(0.0));
            if h_trial < h_max {
                flux_prev = wave_energy_density(h_trial) * cg * cos_t;
                (h_trial, 0.0)
            } else {
                if !broken_in_row {
                    summary.onset_depth = depth;
                    summary.onset_height = h_max;
                    broken_in_row = true;
                }
                let diss = battjes_janssen_dissipation(c.freq, h_trial, h_max, DEFAULT_BJ_ALPHA);
                let flux_after = (flux_prev - diss * c.dx).max(0.0);
                let e_diss = flux_after / (cg * cos_t);
                let h_diss = sqrt((8.0 * e_diss / (SEAWATER_DENSITY * GRAVITY)).max(0.0));
                let h_clamped = h_diss.min(h_max);
                let flux_clamped = wave_energy_density(h_clamped) * cg * cos_t;
                let drop = ((flux_prev - flux_clamped) / c.dx).max(0.0);
                flux_prev = flux_clamped;

                let norm_scale =
                    (0.20 * SEAWATER_DENSITY * GRAVITY * c.freq * c.h0 * c.h0).max(1.0);
                let raw_int = (drop / norm_scale).clamp(0.0, 1.4);
                let onset_boost = ((h_trial - h_max) / (0.25 * h_max.max(0.1))).clamp(0.0, 1.0);
                let brk = (raw_int * 0.85 + onset_boost * 0.45).clamp(0.0, 1.0);
                (h_clamped, brk)
            }
        };

        let rs = radiation_stress(wave_energy_density(h_loc), n, theta);
        let (_, curl) = curl_profile(c.xi0, brk_int);

        sim.wave_height[idx] = h_loc;
        sim.wavenumber_field[idx] = k;
        sim.ray_angle[idx] = theta;
        sim.phase[idx] = phi;
        sim.breaker_intensity[idx] = brk_int;
        sim.curl_amount[idx] = curl;
        sxx[idx] = rs.sxx;
        sxy[idx] = rs.sxy;
        syy[idx] = rs.syy;
    }

    summary
}

/// Recomputes wave shoaling, Snell refraction, McCowan / Battjes–Janssen
/// breaking, and Longuet-Higgins & Stewart radiation-stress forcing across
/// the full 2D bathymetry grid.
pub(crate) fn compute_wave_field(sim: &mut SurfZone) {
    let w = sim.params.width;
    let h = sim.params.height;
    let dx = sim.params.cell_size;
    let omega = angular_frequency_from_period(sim.params.wave_period);
    let rc = RowConstants {
        omega,
        freq: 1.0 / sim.params.wave_period,
        c0: deep_phase_speed(omega),
        k0: omega * omega / GRAVITY,
        theta0: sim.params.offshore_angle_rad,
        h0: sim.params.offshore_height,
        gamma_b: sim.params.gamma_b,
        xi0: iribarren_from_period(
            sim.params.beach_slope,
            sim.params.offshore_height,
            sim.params.wave_period,
        ),
        dx,
    };

    let len = w * h;
    let mut sxx = vec![0.0; len];
    let mut sxy = vec![0.0; len];
    let mut syy = vec![0.0; len];

    let mut max_d = 1.0_f64;
    for &b in &sim.bed {
        if -b > max_d {
            max_d = -b;
        }
    }
    sim.max_depth = max_d;

    let mid_row = h / 2;
    let mut onset_depth = 0.0_f64;
    let mut onset_height = 0.0_f64;
    let mut setdown_sum = 0.0_f64;
    let mut setdown_cnt = 0usize;

    for iz in 0..h {
        let row_summary = solve_row_shoaling(sim, iz, &rc, &mut sxx, &mut sxy, &mut syy);
        if iz == mid_row {
            onset_depth = row_summary.onset_depth;
            onset_height = row_summary.onset_height;
        }
        setdown_sum += row_summary.setdown_sum;
        setdown_cnt += row_summary.setdown_cnt;
    }

    sim.offshore_setdown = if setdown_cnt > 0 {
        setdown_sum / (setdown_cnt as f64)
    } else {
        0.0
    };

    smooth_wet_field(w, h, &sim.bed, &mut sxx, &mut sim.scratch_a);
    smooth_wet_field(w, h, &sim.bed, &mut sxy, &mut sim.scratch_a);
    smooth_wet_field(w, h, &sim.bed, &mut syy, &mut sim.scratch_a);

    compute_radiation_forcing(
        w,
        h,
        dx,
        &sim.bed,
        &sxx,
        &sxy,
        &syy,
        &mut sim.force_x,
        &mut sim.force_z,
    );

    sim.summary.iribarren = rc.xi0;
    sim.summary.breaker_type = classify_breaker(rc.xi0);
    sim.summary.breaking_depth = onset_depth;
    sim.summary.breaking_height = onset_height;

    #[cfg(not(target_arch = "wasm32"))]
    compute_circ_row_bounds(w, h, &sim.bed, &mut sim.circ_row_bounds);
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(never)]
fn compute_circ_row_bounds(w: usize, h: usize, bed: &[f64], out: &mut alloc::vec::Vec<u32>) {
    out.resize(h, 0);
    for (iz, slot) in out.iter_mut().enumerate() {
        let row = iz * w;
        let row_m = (if iz == 0 { h - 1 } else { iz - 1 }) * w;
        let row_p = (if iz + 1 == h { 0 } else { iz + 1 }) * w;
        let mut wet_end = w;
        while wet_end > 0 && -bed[row + wet_end - 1] <= MIN_CIRC_DEPTH {
            wet_end -= 1;
        }
        let mut int_end = 1usize;
        while int_end + 1 < w {
            let dry = -bed[row + int_end] <= MIN_CIRC_DEPTH
                || -bed[row + int_end - 1] <= MIN_CIRC_DEPTH
                || -bed[row + int_end + 1] <= MIN_CIRC_DEPTH
                || -bed[row_m + int_end] <= MIN_CIRC_DEPTH
                || -bed[row_p + int_end] <= MIN_CIRC_DEPTH;
            if dry {
                break;
            }
            int_end += 1;
        }
        *slot = (wet_end as u32 & 0xffff) | ((int_end as u32) << 16);
    }
}
