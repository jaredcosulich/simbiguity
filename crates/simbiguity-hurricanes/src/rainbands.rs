//! Radial-LUT setup and exact point evaluation of logarithmic-spiral
//! rainbands and cloud coverage for [`crate::Storm`].

use core::f64::consts::PI;

use simbiguity_math::{float, Vec2};

use crate::balance::coriolis_parameter;
pub(crate) use crate::rainbands_grid::{fill_storm_grids, fill_storm_grids_scalar};
use crate::storm_types::{StormConfig, StormState, EQUATOR_CORIOLIS_FLOOR};
use crate::vortex::HollandVortex;

/// Radial lookup table size (`128` entries = 5.6 KB, L1-resident power of two
/// so `lut[idx & 127]` eliminates bounds checks in the inner `256 × 256` loop).
pub(crate) const RADIAL_LUT_LEN: usize = 128;

/// Pre-scaled 44-byte `f32` radial LUT entry (64-byte cache-line aligned so
/// no entry splits across cache lines and indexing compiles to a bit-shift).
#[repr(C, align(64))]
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

/// Populates the 128-entry pre-scaled radial profile LUT for `vortex` and `params`.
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
