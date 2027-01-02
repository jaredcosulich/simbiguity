//! Cross-shore wave shoaling, Snell refraction, bathymetry wave-kinematics
//! precomputation, and circulation row-bounds indexing.

use simbiguity_math::float::{cos, sin};

use crate::breaking::{
    classify_breaker, iribarren_from_period, mccowan_max_height, wave_energy_density,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::currents::MIN_CIRC_DEPTH;
use crate::currents::{radiation_stress, wave_setdown};
use crate::dispersion::{
    angular_frequency_from_period, deep_phase_speed, group_ratio_n, refract_angle,
    refraction_coefficient, shoaling_coefficient, wavenumber, GRAVITY,
};
use crate::sim::SurfZone;
use crate::wave_forcing::{update_wave_forcing, OFF_CG_COS, OFF_SXX_K, OFF_SXY_K, OFF_SYY_K};

struct RowConstants {
    omega: f64,
    c0: f64,
    k0: f64,
    theta0: f64,
    h0: f64,
    gamma_b: f64,
    dx: f64,
}

/// Precomputes bathymetry-based shoaling kinematics (`k`, `theta`, `phase`,
/// `cg * cos(theta)`, and unit-`H²` radiation-stress coefficients) along one
/// cross-shore transect (`iz`), returning `(setdown_sum, setdown_cnt)`.
#[inline(never)]
fn solve_row_kinematics(sim: &mut SurfZone, iz: usize, c: &RowConstants) -> (f64, usize) {
    let w = sim.params.width;
    let row = iz * w;
    let z_m = (iz as f64 + 0.5) * c.dx;
    let mut started = false;
    let mut phi = c.k0 * sin(c.theta0) * z_m;
    let mut k_prev = c.k0;
    let mut cos_prev = cos(c.theta0);
    let mut setdown_sum = 0.0;
    let mut setdown_cnt = 0usize;
    let e_unit = wave_energy_density(1.0);
    sim.wave_cache.set_row_h_in(iz, 0.0);

    for ix in 0..w {
        let idx = row + ix;
        let depth = -sim.bed[idx];
        if depth <= 0.04 {
            sim.wavenumber_field[idx] = k_prev;
            sim.ray_angle[idx] = 0.0;
            sim.phase[idx] = phi;
            sim.wave_cache.set_field(OFF_CG_COS, idx, 0.0);
            sim.wave_cache.set_field(OFF_SXX_K, idx, 0.0);
            sim.wave_cache.set_field(OFF_SXY_K, idx, 0.0);
            sim.wave_cache.set_field(OFF_SYY_K, idx, 0.0);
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

        if !started {
            let ks = shoaling_coefficient(c.omega, depth);
            let kr = refraction_coefficient(c.theta0, theta);
            let h_raw = c.h0 * ks * kr;
            sim.wave_cache.set_row_h_in(iz, h_raw);
            let h_in = h_raw.min(mccowan_max_height(depth, c.gamma_b));
            setdown_sum += wave_setdown(k, h_in, depth);
            setdown_cnt += 1;
            started = true;
        }

        let rs_unit = radiation_stress(e_unit, n, theta);
        sim.wavenumber_field[idx] = k;
        sim.ray_angle[idx] = theta;
        sim.phase[idx] = phi;
        sim.wave_cache.set_field(OFF_CG_COS, idx, cg * cos_t);
        sim.wave_cache.set_field(OFF_SXX_K, idx, rs_unit.sxx);
        sim.wave_cache.set_field(OFF_SXY_K, idx, rs_unit.sxy);
        sim.wave_cache.set_field(OFF_SYY_K, idx, rs_unit.syy);
    }

    (setdown_sum, setdown_cnt)
}

/// Recomputes wave shoaling, Snell refraction, McCowan / Battjes–Janssen
/// breaking, and Longuet-Higgins & Stewart radiation-stress forcing across
/// the full 2D bathymetry grid.
#[inline(never)]
pub(crate) fn compute_wave_field(sim: &mut SurfZone) {
    let h = sim.params.height;
    let dx = sim.params.cell_size;
    let omega = angular_frequency_from_period(sim.params.wave_period);
    let xi0 = iribarren_from_period(
        sim.params.beach_slope,
        sim.params.offshore_height,
        sim.params.wave_period,
    );
    sim.wave_cache.xi0 = xi0;

    let rc = RowConstants {
        omega,
        c0: deep_phase_speed(omega),
        k0: omega * omega / GRAVITY,
        theta0: sim.params.offshore_angle_rad,
        h0: sim.params.offshore_height,
        gamma_b: sim.params.gamma_b,
        dx,
    };

    let mut max_d = 1.0_f64;
    for &b in &sim.bed {
        if -b > max_d {
            max_d = -b;
        }
    }
    sim.max_depth = max_d;

    let mut setdown_sum = 0.0_f64;
    let mut setdown_cnt = 0usize;

    for iz in 0..h {
        let (sd_sum, sd_cnt) = solve_row_kinematics(sim, iz, &rc);
        setdown_sum += sd_sum;
        setdown_cnt += sd_cnt;
    }

    sim.offshore_setdown = if setdown_cnt > 0 {
        setdown_sum / (setdown_cnt as f64)
    } else {
        0.0
    };

    sim.summary.iribarren = xi0;
    sim.summary.breaker_type = classify_breaker(xi0);

    update_wave_forcing::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(sim);

    #[cfg(not(target_arch = "wasm32"))]
    compute_circ_row_bounds(sim.params.width, h, &sim.bed, &mut sim.circ_row_bounds);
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
