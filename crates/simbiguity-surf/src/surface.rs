//! Instantaneous asymmetric surf-zone surface elevation and swash-zone beach
//! wetness updates.

use simbiguity_math::float::{cos, exp, sin, sqrt};
use simbiguity_math::simd::F64x2;
use simbiguity_math::stencil::cos_x2;

use crate::breaking::{curl_profile, plunge_factor_for};
use crate::dispersion::angular_frequency_from_period;
use crate::sim::SurfZone;

#[derive(Clone, Copy)]
struct SurfSimdConsts {
    omega_t: f64,
    xi0: f64,
    grp_mod: f64,
    dry_decay: f64,
    omega_t_v: F64x2,
    plunge_v: F64x2,
    grp_mod_v: F64x2,
    dry_decay_v: F64x2,
    zero: F64x2,
    one: F64x2,
    half: F64x2,
    two: F64x2,
    three: F64x2,
    k025: F64x2,
    k055: F64x2,
    k090: F64x2,
    k065: F64x2,
    k040: F64x2,
    k115: F64x2,
    k036: F64x2,
    k014: F64x2,
    k001: F64x2,
    k0012: F64x2,
    k003: F64x2,
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn eval_surface_cell(
    bed_z: f64,
    phase: f64,
    setup: f64,
    brk: f64,
    wh: f64,
    prev_wet: f64,
    omega_t: f64,
    xi0: f64,
    grp_mod: f64,
    swash_level: f64,
    dry_decay: f64,
) -> (f64, f64) {
    let still_h = -bed_z;
    if still_h > 0.05 {
        let psi = phase - omega_t;
        let (skew, curl) = curl_profile(xi0, brk);
        let c1 = cos(psi);
        let c2 = cos(2.0 * psi - 0.65 * (0.4 + curl));
        let c3 = cos(3.0 * psi - 1.15 * curl);
        let wave_shape = (c1 + 0.36 * skew * c2 + 0.14 * skew * skew * c3)
            / (1.0 + 0.36 * skew + 0.14 * skew * skew);
        let amp = 0.5 * wh * grp_mod;
        let eta = setup + amp * wave_shape;
        let near_shore = (1.0 - (still_h / 0.55).clamp(0.0, 1.0)).powi(2);
        let blended = eta * (1.0 - near_shore) + (eta.max(swash_level)) * near_shore;
        (blended.max(bed_z + 0.01), 1.0)
    } else {
        let sheet = swash_level - bed_z;
        if sheet > 0.012 {
            (bed_z + sheet, (prev_wet + 0.55).min(1.0))
        } else {
            (bed_z - 0.03, prev_wet * dry_decay)
        }
    }
}

/// Outlined on `wasm32` so the three harmonic cosines in
/// `update_surface_row_simd` share one copy of `cos_x2`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn surf_cos_x2(x: F64x2) -> F64x2 {
    cos_x2(x)
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn update_surface_row_simd(
    w: usize,
    swash_level: f64,
    c: &SurfSimdConsts,
    bed_r: &[f64],
    phase_r: &[f64],
    setup_r: &[f64],
    brk_r: &[f64],
    wh_r: &[f64],
    surf_r: &mut [f64],
    wet_r: &mut [f64],
) {
    let swash_v = F64x2::splat(swash_level);
    let simd_len = w & !1;
    let mut ix = 0;
    while ix < simd_len {
        let bz0 = bed_r[ix];
        let bz1 = bed_r[ix + 1];
        let sh0 = -bz0;
        let sh1 = -bz1;
        if sh0 > 0.05 && sh1 > 0.05 {
            let bed_z = F64x2::new(bz0, bz1);
            let still_h = F64x2::new(sh0, sh1);
            let psi = F64x2::from_array([phase_r[ix], phase_r[ix + 1]]) - c.omega_t_v;
            let b = F64x2::from_array([brk_r[ix], brk_r[ix + 1]]).clamp(c.zero, c.one);
            let skew = (c.k025 + c.k055 * b).clamp(c.zero, c.k090);
            let curl = b * c.plunge_v;

            let c1 = surf_cos_x2(psi);
            let c2 = surf_cos_x2(c.two * psi - c.k065 * (c.k040 + curl));
            let c3 = surf_cos_x2(c.three * psi - c.k115 * curl);

            let wave_shape = (c1 + c.k036 * skew * c2 + c.k014 * skew * skew * c3)
                / (c.one + c.k036 * skew + c.k014 * skew * skew);
            let amp = c.half * F64x2::from_array([wh_r[ix], wh_r[ix + 1]]) * c.grp_mod_v;
            let eta = F64x2::from_array([setup_r[ix], setup_r[ix + 1]]) + amp * wave_shape;
            let ns_base = c.one - (still_h / c.k055).clamp(c.zero, c.one);
            let near_shore = ns_base * ns_base;
            let blended = eta * (c.one - near_shore) + eta.max(swash_v) * near_shore;
            let [s0, s1] = blended.max(bed_z + c.k001).to_array();
            surf_r[ix] = s0;
            surf_r[ix + 1] = s1;
            wet_r[ix] = 1.0;
            wet_r[ix + 1] = 1.0;
        } else if sh0 <= 0.05 && sh1 <= 0.05 {
            let bed_z = F64x2::new(bz0, bz1);
            let prev_w = F64x2::from_array([wet_r[ix], wet_r[ix + 1]]);
            let sheet = swash_v - bed_z;
            let has_sheet = sheet.gt(c.k0012);
            let surf = F64x2::select(has_sheet, bed_z + sheet, bed_z - c.k003);
            let next_w = F64x2::select(
                has_sheet,
                (prev_w + c.k055).min(c.one),
                prev_w * c.dry_decay_v,
            );
            let [s0, s1] = surf.to_array();
            let [w0, w1] = next_w.to_array();
            surf_r[ix] = s0;
            surf_r[ix + 1] = s1;
            wet_r[ix] = w0;
            wet_r[ix + 1] = w1;
        } else {
            for k in ix..ix + 2 {
                let (s, wn) = eval_surface_cell(
                    bed_r[k],
                    phase_r[k],
                    setup_r[k],
                    brk_r[k],
                    wh_r[k],
                    wet_r[k],
                    c.omega_t,
                    c.xi0,
                    c.grp_mod,
                    swash_level,
                    c.dry_decay,
                );
                surf_r[k] = s;
                wet_r[k] = wn;
            }
        }
        ix += 2;
    }

    if simd_len < w {
        let (s, wn) = eval_surface_cell(
            bed_r[simd_len],
            phase_r[simd_len],
            setup_r[simd_len],
            brk_r[simd_len],
            wh_r[simd_len],
            wet_r[simd_len],
            c.omega_t,
            c.xi0,
            c.grp_mod,
            swash_level,
            c.dry_decay,
        );
        surf_r[simd_len] = s;
        wet_r[simd_len] = wn;
    }
}

#[derive(Clone, Copy)]
struct SwashFrameParams {
    xi0: f64,
    dry_decay: f64,
    grp_mod: f64,
    runup_amp: f64,
    omega_t: f64,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn compute_swash_frame_params(sim: &SurfZone, dt: f64) -> SwashFrameParams {
    let omega = angular_frequency_from_period(sim.params.wave_period);
    let xi0 = sim.summary.iribarren;
    let dry_decay = if dt > 0.0 { exp(-dt / 13.0) } else { 1.0 };
    let grp_mod = 0.88
        + 0.16 * sin(0.24 * omega * sim.time + sim.group_phase_a)
        + 0.08 * cos(0.11 * omega * sim.time + sim.group_phase_b);
    let runup_amp =
        (0.26 * sim.params.offshore_height * sqrt(xi0.clamp(0.15, 3.0))).clamp(0.08, 0.75);
    SwashFrameParams {
        xi0,
        dry_decay,
        grp_mod,
        runup_amp,
        omega_t: omega * sim.time,
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn row_swash_level(bed_r: &[f64], phase_r: &[f64], setup_r: &[f64], fp: &SwashFrameParams) -> f64 {
    let mut shore_phase = 0.0_f64;
    let mut shore_setup = 0.0_f64;
    for ix in (0..bed_r.len()).rev() {
        if -bed_r[ix] > 0.08 {
            shore_phase = phase_r[ix];
            shore_setup = setup_r[ix];
            break;
        }
    }
    let swash_cycle = 0.5 + 0.5 * cos(shore_phase - fp.omega_t);
    shore_setup + fp.runup_amp * swash_cycle * fp.grp_mod
}

/// Updates instantaneous shoaling/asymmetric wave surface elevation and
/// swash-zone beach wetness for the current `sim.time`.
pub(crate) fn update_instantaneous_surface(sim: &mut SurfZone, dt: f64) {
    let w = sim.params.width;
    let h = sim.params.height;
    let fp = compute_swash_frame_params(sim, dt);
    let plunge_factor = plunge_factor_for(fp.xi0);

    let c = SurfSimdConsts {
        omega_t: fp.omega_t,
        xi0: fp.xi0,
        grp_mod: fp.grp_mod,
        dry_decay: fp.dry_decay,
        omega_t_v: F64x2::splat(fp.omega_t),
        plunge_v: F64x2::splat(plunge_factor),
        grp_mod_v: F64x2::splat(fp.grp_mod),
        dry_decay_v: F64x2::splat(fp.dry_decay),
        zero: F64x2::splat(0.0),
        one: F64x2::splat(1.0),
        half: F64x2::splat(0.5),
        two: F64x2::splat(2.0),
        three: F64x2::splat(3.0),
        k025: F64x2::splat(0.25),
        k055: F64x2::splat(0.55),
        k090: F64x2::splat(0.9),
        k065: F64x2::splat(0.65),
        k040: F64x2::splat(0.4),
        k115: F64x2::splat(1.15),
        k036: F64x2::splat(0.36),
        k014: F64x2::splat(0.14),
        k001: F64x2::splat(0.01),
        k0012: F64x2::splat(0.012),
        k003: F64x2::splat(0.03),
    };

    for iz in 0..h {
        let row = iz * w;
        let bed_r = &sim.bed[row..row + w];
        let phase_r = &sim.phase[row..row + w];
        let setup_r = &sim.setup[row..row + w];
        let brk_r = &sim.breaker_intensity[row..row + w];
        let wh_r = &sim.wave_height[row..row + w];
        let surf_r = &mut sim.surface_elevation[row..row + w];
        let wet_r = &mut sim.wetness[row..row + w];

        let swash_level = row_swash_level(bed_r, phase_r, setup_r, &fp);

        update_surface_row_simd(
            w,
            swash_level,
            &c,
            bed_r,
            phase_r,
            setup_r,
            brk_r,
            wh_r,
            surf_r,
            wet_r,
        );
    }
}

/// Scalar reference twin of [`update_instantaneous_surface`].
pub(crate) fn update_instantaneous_surface_scalar(sim: &mut SurfZone, dt: f64) {
    let w = sim.params.width;
    let h = sim.params.height;
    let fp = compute_swash_frame_params(sim, dt);

    for iz in 0..h {
        let row = iz * w;
        let swash_level = row_swash_level(
            &sim.bed[row..row + w],
            &sim.phase[row..row + w],
            &sim.setup[row..row + w],
            &fp,
        );

        for ix in 0..w {
            let idx = row + ix;
            let (surf, wet) = eval_surface_cell(
                sim.bed[idx],
                sim.phase[idx],
                sim.setup[idx],
                sim.breaker_intensity[idx],
                sim.wave_height[idx],
                sim.wetness[idx],
                fp.omega_t,
                fp.xi0,
                fp.grp_mod,
                swash_level,
                fp.dry_decay,
            );
            sim.surface_elevation[idx] = surf;
            sim.wetness[idx] = wet;
        }
    }
}

/// Updates only swash-zone beach `wetness` for the current `sim.time` without
/// evaluating wet-cell wave elevation cosines.
///
/// Used during warm-up steps prior to the final frame because neither
/// circulation nor passive tracers read `surface_elevation`, while dry-beach
/// `wetness` accumulates across steps. Produces bit-identical `wetness` to
/// [`update_instantaneous_surface`].
pub(crate) fn update_wetness_only(sim: &mut SurfZone, dt: f64) {
    let w = sim.params.width;
    let h = sim.params.height;
    let fp = compute_swash_frame_params(sim, dt);

    for iz in 0..h {
        let row = iz * w;
        let bed_r = &sim.bed[row..row + w];
        let phase_r = &sim.phase[row..row + w];
        let setup_r = &sim.setup[row..row + w];
        let wet_r = &mut sim.wetness[row..row + w];

        let swash_level = row_swash_level(bed_r, phase_r, setup_r, &fp);

        for ix in 0..w {
            let bed_z = bed_r[ix];
            if -bed_z > 0.05 {
                wet_r[ix] = 1.0;
            } else {
                let sheet = swash_level - bed_z;
                if sheet > 0.012 {
                    wet_r[ix] = (wet_r[ix] + 0.55).min(1.0);
                } else {
                    wet_r[ix] *= fp.dry_decay;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SurfParams;

    /// Verifies `update_wetness_only` updates swash wetness bit-identically to
    /// `update_instantaneous_surface` across wetting and drying beach cells.
    #[test]
    fn update_wetness_only_matches_full_surface_wetness_bit_for_bit() {
        let params = SurfParams {
            width: 24,
            height: 12,
            ..SurfParams::default()
        };
        let mut full = SurfZone::planar(params).expect("planar surf zone");
        let mut fast = full.clone();
        for step in 1..=5 {
            full.time = step as f64 * 0.2;
            fast.time = full.time;
            update_instantaneous_surface(&mut full, 0.2);
            update_wetness_only(&mut fast, 0.2);
            for (a, b) in full.wetness.iter().zip(fast.wetness.iter()) {
                assert_eq!(a.to_bits(), b.to_bits(), "wetness mismatch at step {step}");
            }
        }
    }
}
