//! Fast radial-LUT + trig-identity logarithmic-spiral rainband, cloud-coverage,
//! and 2D field evaluation for [`crate::Storm`].

use core::f64::consts::PI;

use simbiguity_math::{float, Vec2};

use crate::balance::coriolis_parameter;
use crate::storm_types::{StormConfig, StormState, EQUATOR_CORIOLIS_FLOOR};
use crate::vortex::HollandVortex;

/// Radial lookup table size (`128` entries = 5.6 KB, L1-resident power of two
/// so `lut[idx & 127]` eliminates bounds checks in the inner `256 × 256` loop).
pub(crate) const RADIAL_LUT_LEN: usize = 128;

/// Pre-scaled 44-byte `f32` radial LUT entry so the 2D grid loop performs zero
/// transcendentals and zero radial interpolation.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RadialLutEntry {
    pub pressure_hpa: f32,
    pub v_sfc: f32,
    pub trans_x: f32,
    pub trans_y: f32,
    pub eyewall_cov: f32,
    pub outer_cov: f32,
    pub rain_env: f32,
    pub cos2: f32,
    pub sin2: f32,
    pub cos3: f32,
    pub sin3: f32,
}

/// Shared scalar parameters controlling spiral band coherence, eye clarity,
/// and hemisphere winding.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RainbandParams {
    pub has_coriolis: bool,
    pub spin: f64,
    pub intensity_norm: f64,
    pub band_coherence: f64,
    pub eye_clarity: f64,
    pub cov_scale: f64,
    pub cot_pitch: f64,
    pub rm: f64,
    pub phase_rot: f64,
    pub p0: f64,
    pub p1: f64,
}

impl RainbandParams {
    pub(crate) fn from_storm(
        config: &StormConfig,
        state: &StormState,
        band_phases: [f64; 4],
    ) -> Self {
        let f = coriolis_parameter(state.lat_deg);
        let has_coriolis = float::abs(f) >= EQUATOR_CORIOLIS_FLOOR;
        let spin = if f > 0.0 {
            1.0
        } else if f < 0.0 {
            -1.0
        } else {
            0.0
        };
        let pitch_rad = config.band_pitch_deg * (PI / 180.0);
        let (sin_p, cos_p) = float::sin_cos(pitch_rad);
        let cot_pitch = cos_p / sin_p.max(1e-4);

        let intensity_norm = (state.vmax_m_s / 55.0).clamp(0.0, 1.35);
        let eye_fill = if state.over_land {
            1.0 - float::exp(-state.hours_over_land / 18.0)
        } else {
            0.0
        };
        let band_coherence = if !has_coriolis {
            0.18
        } else {
            (1.0 - 0.55 * eye_fill).clamp(0.25, 1.0)
        };
        let eye_clarity = if has_coriolis {
            (intensity_norm * 1.1).clamp(0.0, 1.0) * (1.0 - 0.85 * eye_fill)
        } else {
            0.0
        };
        let cov_scale = (0.35 + 0.65 * intensity_norm.min(1.0)).clamp(0.15, 1.0);

        Self {
            has_coriolis,
            spin,
            intensity_norm,
            band_coherence,
            eye_clarity,
            cov_scale,
            cot_pitch,
            rm: state.rmax_m.max(1000.0),
            phase_rot: state.spiral_phase_rad,
            p0: band_phases[0],
            p1: band_phases[1],
        }
    }
}

/// Mutable slices of the 2D storm output grids populated by [`fill_storm_grids`].
pub(crate) struct StormGridBuffers<'a> {
    pub wind_u: &'a mut [f64],
    pub wind_v: &'a mut [f64],
    pub wind_speed: &'a mut [f64],
    pub pressure_hpa: &'a mut [f64],
    pub rain_rate_mm_h: &'a mut [f64],
    pub cloud_coverage: &'a mut [f64],
}

/// Populates the 256-entry pre-scaled radial profile LUT for `vortex` and `params`.
pub(crate) fn build_radial_lut(
    vortex: &HollandVortex,
    state: &StormState,
    params: &RainbandParams,
    inv_dr: f64,
) -> [RadialLutEntry; RADIAL_LUT_LEN] {
    let mut lut = [RadialLutEntry::default(); RADIAL_LUT_LEN];
    let pc = vortex.central_pressure_hpa;
    let dp_hpa = vortex.pressure_deficit_hpa();
    let dp_pa = dp_hpa * 100.0;
    let b = vortex.b;
    let b_dp_over_rho = (b / vortex.air_density) * dp_pa;
    let f_abs = float::abs(vortex.coriolis_parameter());
    let sfc_red = vortex.surface_reduction;
    let tx_base = state.translation_m_s.x * vortex.translation_factor;
    let ty_base = state.translation_m_s.y * vortex.translation_factor;
    let inv_rm = 1.0 / params.rm;
    let ew_scale = if params.has_coriolis {
        0.62 + 0.38 * params.intensity_norm.min(1.0)
    } else {
        0.0
    };
    let rain_scale = 12.0 + 62.0 * params.intensity_norm;

    for (k, entry) in lut.iter_mut().enumerate() {
        let r = (k as f64) / inv_dr;
        let r_norm = r * inv_rm;
        let eye_taper = r_norm.clamp(0.0, 1.0);

        let (p_hpa, v_sfc, log_term) = if r > 1.0 {
            let ln_r_rm = float::ln(r_norm);
            let exp_arg = -b * ln_r_rm;
            let (p, vg) = if exp_arg > 6.55 {
                (pc, 0.0)
            } else {
                let ratio_b = float::exp(exp_arg);
                let exp_neg = float::exp(-ratio_b);
                let p = pc + dp_hpa * exp_neg;
                let half_rf = 0.5 * r * f_abs;
                let p_term = b_dp_over_rho * ratio_b * exp_neg;
                let vg = if dp_pa > 0.0 {
                    (float::sqrt(p_term + half_rf * half_rf) - half_rf).max(0.0)
                } else {
                    0.0
                };
                (p, vg)
            };
            (p, sfc_red * vg, params.cot_pitch * ln_r_rm)
        } else {
            (pc, 0.0, 0.0)
        };

        let eye_clear = 1.0 - params.eye_clarity * (1.0 - smoothstep(0.52, 0.86, r_norm));
        let ew_inner = smoothstep(0.54, 0.84, r_norm);
        let ew_outer = 1.0 - smoothstep(1.18, 1.88, r_norm);
        let eyewall_cov = ew_inner * ew_outer * ew_scale * eye_clear;

        let outer_in = smoothstep(0.82, 1.40, r_norm);
        let outer_fade = 1.0 - smoothstep(3.8, 6.2, r_norm);
        let outer_env = outer_in * float::exp(-((r_norm - 1.0).max(0.0) / 3.4)) * outer_fade;
        let outer_cov = if params.has_coriolis {
            outer_env * params.cov_scale * eye_clear
        } else {
            outer_env
        };
        let rain_env =
            (ew_inner * float::exp(-((r_norm - 0.95).max(0.0) / 2.2))) * rain_scale * eye_clear;

        let a2 = 2.0 * (log_term - params.phase_rot) + params.p0;
        let a3 = 3.0 * (log_term - 0.72 * params.phase_rot) + params.p1;
        let (sin2, cos2) = float::sin_cos(a2);
        let (sin3, cos3) = float::sin_cos(a3);

        *entry = RadialLutEntry {
            pressure_hpa: p_hpa as f32,
            v_sfc: v_sfc as f32,
            trans_x: (eye_taper * tx_base) as f32,
            trans_y: (eye_taper * ty_base) as f32,
            eyewall_cov: eyewall_cov as f32,
            outer_cov: outer_cov as f32,
            rain_env: rain_env as f32,
            cos2: cos2 as f32,
            sin2: sin2 as f32,
            cos3: cos3 as f32,
            sin3: sin3 as f32,
        };
    }
    lut
}

struct RowEvalCtx {
    x0: f32,
    cell_dx: f32,
    inv_dr: f32,
    sin_in: f32,
    cos_in: f32,
    spin: f32,
    band_coh: f32,
    one_minus_coh_03: f32,
    has_coriolis: bool,
}

/// Evaluates all six 2D output grids using L1-resident LUT lookup and
/// double/triple-angle trig identities (zero transcendentals per pixel).
pub(crate) fn fill_storm_grids(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    grids: &mut StormGridBuffers<'_>,
) {
    let w = config.grid_width;
    let h = config.grid_height;
    let domain = config.domain_size_m as f32;
    let half = 0.5 * domain;
    let cell_dx = domain / w as f32;
    let cell_dy = domain / h as f32;

    let inflow_rad = vortex.inflow_angle_deg * (PI / 180.0);
    let (sin_in_d, cos_in_d) = float::sin_cos(inflow_rad);
    let band_coh = params.band_coherence as f32;

    let ctx = RowEvalCtx {
        x0: -half + 0.5 * cell_dx - state.center_m.x as f32,
        cell_dx,
        inv_dr: inv_dr as f32,
        sin_in: sin_in_d as f32,
        cos_in: cos_in_d as f32,
        spin: params.spin as f32,
        band_coh,
        one_minus_coh_03: 0.30 * (1.0 - band_coh),
        has_coriolis: params.has_coriolis,
    };
    let y0 = -half + 0.5 * cell_dy - state.center_m.y as f32;

    for iy in 0..h {
        let dy = y0 + iy as f32 * cell_dy;
        let row = iy * w;
        if ctx.has_coriolis {
            fill_coriolis_row(&ctx, dy, lut, row, w, grids);
        } else {
            fill_equator_row(&ctx, dy, lut, row, w, grids);
        }
    }
}

#[inline]
fn fill_coriolis_row(
    ctx: &RowEvalCtx,
    dy: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    row: usize,
    w: usize,
    grids: &mut StormGridBuffers<'_>,
) {
    const MAX_LUT_IDX: usize = RADIAL_LUT_LEN - 1;
    const INV_SPIRAL_SPAN: f32 = 1.0 / (0.76 - 0.14);
    let u_row = &mut grids.wind_u[row..row + w];
    let v_row = &mut grids.wind_v[row..row + w];
    let s_row = &mut grids.wind_speed[row..row + w];
    let p_row = &mut grids.pressure_hpa[row..row + w];
    let r_row = &mut grids.rain_rate_mm_h[row..row + w];
    let c_row = &mut grids.cloud_coverage[row..row + w];

    let dy2 = dy * dy + 1e-6;
    let mut dx = ctx.x0;
    let cell_dx = ctx.cell_dx;
    let inv_dr = ctx.inv_dr;
    let spin = ctx.spin;
    let cos_in = ctx.cos_in;
    let sin_in = ctx.sin_in;
    let band_coh = ctx.band_coh;
    let one_minus_coh_03 = ctx.one_minus_coh_03;

    for ix in 0..w {
        let r2 = dx * dx + dy2;
        let inv_r = fast_inv_sqrt_f32(r2);
        let r = r2 * inv_r;
        let idx = ((r * inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
        let e = &lut[idx];

        let rx = dx * inv_r;
        let ry = dy * inv_r;
        let tx = -spin * ry;
        let ty = spin * rx;
        let ux = e.v_sfc * (cos_in * tx - sin_in * rx) + e.trans_x;
        let vy = e.v_sfc * (cos_in * ty - sin_in * ry) + e.trans_y;
        let s2 = ux * ux + vy * vy + 1e-12;
        let spd = s2 * fast_inv_sqrt_f32(s2);

        let cos2t = rx * rx - ry * ry;
        let sin2t = 2.0 * ry * rx;
        let cos3t = cos2t * rx - sin2t * ry;
        let sin3t = sin2t * rx + cos2t * ry;

        let band2 = 0.5 + 0.5 * (cos2t * e.cos2 - spin * sin2t * e.sin2);
        let band3 = 0.5 + 0.5 * (cos3t * e.cos3 - spin * sin3t * e.sin3);
        let principal = band2 * band2 * band2;
        let secondary = band3 * band3;

        let spiral_raw = 0.68 * principal + 0.32 * secondary;
        let st = float::clamp_f32((spiral_raw - 0.14) * INV_SPIRAL_SPAN, 0.0, 1.0);
        let spiral_signal = st * st * (3.0 - 2.0 * st) * band_coh + spiral_raw * one_minus_coh_03;
        let cov = float::clamp_f32(
            e.eyewall_cov + e.outer_cov * (0.09 + 0.95 * spiral_signal),
            0.0,
            1.0,
        );
        let rain_mult = (0.35_f32 + 0.95 * (e.eyewall_cov + 0.65 * principal)).min(1.3);
        let rain = (e.rain_env * rain_mult).max(0.0);

        u_row[ix] = f64::from(ux);
        v_row[ix] = f64::from(vy);
        s_row[ix] = f64::from(spd);
        p_row[ix] = f64::from(e.pressure_hpa);
        r_row[ix] = f64::from(rain);
        c_row[ix] = f64::from(cov);
        dx += cell_dx;
    }
}

#[inline]
fn fill_equator_row(
    ctx: &RowEvalCtx,
    dy: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    row: usize,
    w: usize,
    grids: &mut StormGridBuffers<'_>,
) {
    const MAX_LUT_IDX: usize = RADIAL_LUT_LEN - 1;
    let u_row = &mut grids.wind_u[row..row + w];
    let v_row = &mut grids.wind_v[row..row + w];
    let s_row = &mut grids.wind_speed[row..row + w];
    let p_row = &mut grids.pressure_hpa[row..row + w];
    let r_row = &mut grids.rain_rate_mm_h[row..row + w];
    let c_row = &mut grids.cloud_coverage[row..row + w];
    let dy2 = dy * dy + 1e-6;
    let mut dx = ctx.x0;

    for ix in 0..w {
        let r2 = dx * dx + dy2;
        let inv_r = fast_inv_sqrt_f32(r2);
        let r = r2 * inv_r;
        let idx = ((r * ctx.inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
        let e = &lut[idx];

        let rx = dx * inv_r;
        let ry = dy * inv_r;
        let ux = -e.v_sfc * ctx.sin_in * rx + e.trans_x;
        let vy = -e.v_sfc * ctx.sin_in * ry + e.trans_y;
        let s2 = ux * ux + vy * vy + 1e-12;
        let spd = s2 * fast_inv_sqrt_f32(s2);

        let cos2t = rx * rx - ry * ry;
        let sin2t = 2.0 * ry * rx;
        let cos3t = cos2t * rx - sin2t * ry;
        let band3 = 0.5 + 0.5 * (cos3t * e.cos3);
        let secondary = band3 * band3;

        u_row[ix] = f64::from(ux);
        v_row[ix] = f64::from(vy);
        s_row[ix] = f64::from(spd);
        p_row[ix] = f64::from(e.pressure_hpa);
        r_row[ix] = f64::from((e.rain_env * 0.15 * secondary).max(0.0));
        c_row[ix] = f64::from(float::clamp_f32(
            e.outer_cov * (0.08 + 0.36 * secondary),
            0.0,
            1.0,
        ));
        dx += ctx.cell_dx;
    }
}

/// Exact analytical point evaluation of `(cloud_coverage, rain_rate_mm_h)` at `pos_m`.
pub(crate) fn eval_cloud_and_rain_at(
    config: &StormConfig,
    state: &StormState,
    band_phases: [f64; 4],
    pos_m: Vec2,
) -> (f64, f64) {
    let params = RainbandParams::from_storm(config, state, band_phases);
    let rel = pos_m - state.center_m;
    let r = float::sqrt(rel.x * rel.x + rel.y * rel.y);
    let r_norm = r / params.rm;

    let eye_wall_rise = smoothstep(0.52, 0.86, r_norm);
    let eye_clear = 1.0 - params.eye_clarity * (1.0 - eye_wall_rise);
    let ew_inner = smoothstep(0.54, 0.84, r_norm);
    let ew_outer = 1.0 - smoothstep(1.18, 1.88, r_norm);
    let eyewall_cov = if params.has_coriolis {
        ew_inner * ew_outer * (0.62 + 0.38 * params.intensity_norm.min(1.0))
    } else {
        0.0
    };

    let outer_in = smoothstep(0.82, 1.40, r_norm);
    let outer_fade = 1.0 - smoothstep(3.8, 6.2, r_norm);
    let outer_out = float::exp(-((r_norm - 1.0).max(0.0) / 3.4)) * outer_fade;
    let outer_env = outer_in * outer_out;
    let rain_env = (ew_inner * float::exp(-((r_norm - 0.95).max(0.0) / 2.2)))
        * (12.0 + 62.0 * params.intensity_norm);

    let theta = if r > 1e-6 {
        float::atan2(rel.y, rel.x)
    } else {
        0.0
    };
    let log_term = if r > 1.0 {
        params.cot_pitch * float::ln(r / params.rm)
    } else {
        0.0
    };
    let phase2 = 2.0 * (params.spin * theta + log_term - params.phase_rot) + params.p0;
    let phase3 = 3.0 * (params.spin * theta + log_term - 0.72 * params.phase_rot) + params.p1;
    let band2 = 0.5 + 0.5 * float::cos(phase2);
    let band3 = 0.5 + 0.5 * float::cos(phase3);

    combine_cloud_and_rain(
        &params,
        eyewall_cov,
        outer_env,
        eye_clear,
        rain_env,
        band2,
        band3,
    )
}

#[inline]
fn combine_cloud_and_rain(
    params: &RainbandParams,
    eyewall_cov: f64,
    outer_env: f64,
    eye_clear: f64,
    rain_env: f64,
    band2: f64,
    band3: f64,
) -> (f64, f64) {
    let principal = band2 * band2 * band2;
    let secondary = band3 * band3;
    let spiral_raw = 0.68 * principal + 0.32 * secondary;
    let spiral_signal = smoothstep(0.14, 0.76, spiral_raw) * params.band_coherence
        + 0.30 * spiral_raw * (1.0 - params.band_coherence);

    let cov = if params.has_coriolis {
        (eyewall_cov + outer_env * (0.09 + 0.95 * spiral_signal) * params.cov_scale) * eye_clear
    } else {
        outer_env * (0.08 + 0.36 * secondary)
    }
    .clamp(0.0, 1.0);

    let rain = if params.has_coriolis {
        rain_env * (0.35 + 0.95 * (eyewall_cov + 0.65 * principal)).min(1.3) * eye_clear
    } else {
        rain_env * 0.15 * secondary
    }
    .max(0.0);

    (cov, rain)
}

pub(crate) fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
fn fast_inv_sqrt_f32(x: f32) -> f32 {
    let half = 0.5 * x;
    let y = f32::from_bits(0x5f37_5a86 - (x.to_bits() >> 1));
    y * (1.5 - half * y * y)
}
