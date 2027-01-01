//! Radiative, convective, and bed-conductive cooling plus surface crust growth.
//!
//! Follows the two-component radiative crust model of Crisp & Baloga (1990) and
//! Dragoni (1989):
//! - Fresh molten lava radiates strongly at core temperature (`q_rad = ε σ (T⁴ - T_amb⁴)`).
//! - As a solidified crust of thickness `δ_c` grows on top, the exposed
//!   incandescent crack fraction decays as `f_open = f_min + (1 - f_min) exp(-δ_c / δ_rad)`
//!   while the crust top cools toward `T_crust`, insulating the molten interior.
//! - Conduction into the underlying ground removes heat at
//!   `q_cond = k (T - T_amb) / max(0.5 h, δ_bed)`.
//! - Surface crust thickening is limited by the smaller of surface heat
//!   extraction (`q_rad + q_conv`) and heat conduction through the existing
//!   crust (`k (T - T_amb) / max(δ_c, δ_min)`), yielding Stefan `√t` crust
//!   growth on stalled sheets (Hon et al. 1994).

use simbiguity_math::float::{clamp_f64, exp};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;

use crate::bingham::H_DRY;
use crate::rheology::{crystal_fraction, crystal_fraction_slope, LavaParams};

/// Stefan–Boltzmann constant `σ` in W/(m²·K⁴) (CODATA 2018 exact).
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// Characteristic crust thickness (m) over which surface radiant crack fraction
/// decays exponentially (Crisp & Baloga 1990).
const CRUST_RAD_SCALE_M: f64 = 0.14;

/// Characteristic crust thickness (m) for conductive temperature drop across
/// the upper basaltic skin.
const CRUST_COND_SCALE_M: f64 = 0.08;

/// Minimum incandescent crack area fraction on an active crusted flow.
const MIN_CRACK_FRACTION: f64 = 0.04;

/// Effective thermal boundary layer thickness (m) for conduction into the bed.
const BED_THERMAL_DEPTH_M: f64 = 0.25;

/// Minimum thermal slab depth (m) to prevent singular cooling rates on wisps.
const MIN_THERMAL_THICKNESS_M: f64 = 0.04;

/// Minimum effective crust thickness (m) for conductive flux through the
/// surface crust (`1 cm`), avoiding division by zero on bare molten lava while
/// transitioning smoothly into the Stefan `1 / δ` conduction regime.
const MIN_CRUST_CONDUCTION_M: f64 = 0.01;

/// Shear-disruption factor (s/m): faster flowing channels churn and slow crust
/// thickening relative to stagnant margins and stalled flow fronts.
const SHEAR_CRUST_DAMPING: f64 = 1.6;

/// Exposed incandescent fraction `f_open ∈ [MIN_CRACK_FRACTION, 1.0]` given
/// surface crust thickness `crust_m`.
#[inline]
pub fn open_crust_fraction(crust_m: f64) -> f64 {
    if crust_m <= 0.0 {
        return 1.0;
    }
    let decay = exp(-crust_m / CRUST_RAD_SCALE_M);
    MIN_CRACK_FRACTION + (1.0 - MIN_CRACK_FRACTION) * decay
}

/// Effective top-of-crust skin temperature in Kelvin for core temperature
/// `core_temp_k` beneath a crust of thickness `crust_m`.
#[inline]
pub fn crust_surface_temp(core_temp_k: f64, crust_m: f64, ambient_temp_k: f64) -> f64 {
    if core_temp_k <= ambient_temp_k {
        return ambient_temp_k;
    }
    let insul = 1.0 + crust_m.max(0.0) / CRUST_COND_SCALE_M;
    ambient_temp_k + (core_temp_k - ambient_temp_k) / insul
}

/// Net upward radiative heat flux `q_rad` in W/m² combining open incandescent
/// cracks (`f_open` at `core_temp_k`) and cooled crust (`1 - f_open` at
/// `T_crust`).
#[inline]
pub fn radiative_heat_flux(core_temp_k: f64, crust_m: f64, params: &LavaParams) -> f64 {
    let t_amb = params.ambient_temp;
    if core_temp_k <= t_amb || params.emissivity <= 0.0 {
        return 0.0;
    }
    let t_amb4 = t_amb * t_amb * t_amb * t_amb;
    let t4 = core_temp_k * core_temp_k * core_temp_k * core_temp_k;
    let t_c = crust_surface_temp(core_temp_k, crust_m, t_amb);
    let t_c4 = t_c * t_c * t_c * t_c;
    let f_open = open_crust_fraction(crust_m);
    let eff_t4 = f_open * t4 + (1.0 - f_open) * t_c4;
    params.emissivity * STEFAN_BOLTZMANN * (eff_t4 - t_amb4).max(0.0)
}

/// Downward conductive heat flux into the underlying ground `q_cond` in W/m².
#[inline]
pub fn conductive_heat_flux(core_temp_k: f64, thickness_m: f64, params: &LavaParams) -> f64 {
    let dt = core_temp_k - params.ambient_temp;
    if dt <= 0.0 || params.thermal_conductivity <= 0.0 {
        return 0.0;
    }
    let depth = (0.5 * thickness_m).max(BED_THERMAL_DEPTH_M);
    params.thermal_conductivity * dt / depth
}

/// Upward conductive heat flux through the surface crust `q_crust_cond` in W/m².
///
/// Clamps the effective crust thickness at `MIN_CRUST_CONDUCTION_M` (1 cm) on bare
/// molten lava so bare surfaces stay finite while thick crusts follow the
/// Stefan `k (T - T_amb) / δ` conduction law.
#[inline]
pub fn crust_conductive_heat_flux(core_temp_k: f64, crust_m: f64, params: &LavaParams) -> f64 {
    let dt = core_temp_k - params.ambient_temp;
    if dt <= 0.0 || params.thermal_conductivity <= 0.0 {
        return 0.0;
    }
    let depth = crust_m.max(MIN_CRUST_CONDUCTION_M);
    params.thermal_conductivity * dt / depth
}

/// Upward convective heat flux into ambient air `q_conv` in W/m².
#[inline]
pub fn convective_heat_flux(core_temp_k: f64, crust_m: f64, params: &LavaParams) -> f64 {
    if params.convective_coeff <= 0.0 {
        return 0.0;
    }
    let t_surf = crust_surface_temp(core_temp_k, crust_m, params.ambient_temp);
    let dt = t_surf - params.ambient_temp;
    if dt <= 0.0 {
        return 0.0;
    }
    params.convective_coeff * dt
}

/// Total thermal power lost per unit area (`q_rad + q_cond + q_conv`) in W/m².
#[inline]
pub fn total_heat_flux(
    core_temp_k: f64,
    thickness_m: f64,
    crust_m: f64,
    params: &LavaParams,
) -> f64 {
    radiative_heat_flux(core_temp_k, crust_m, params)
        + conductive_heat_flux(core_temp_k, thickness_m, params)
        + convective_heat_flux(core_temp_k, crust_m, params)
}

/// Core cooling and crust-growth implementation taking a pre-evaluated
/// `open_crust_fraction(c_clamped)` so paired SIMD callers can batch `exp`.
#[inline(always)]
pub(crate) fn cool_and_grow_crust_with_open(
    temp_k: f64,
    thickness_m: f64,
    c_clamped: f64,
    f_open: f64,
    speed_m_s: f64,
    dt_s: f64,
    params: &LavaParams,
) -> (f64, f64) {
    let t_amb = params.ambient_temp;
    let dt_amb = temp_k - t_amb;
    let t_c = if dt_amb <= 0.0 {
        t_amb
    } else {
        t_amb + dt_amb / (1.0 + c_clamped.max(0.0) / CRUST_COND_SCALE_M)
    };
    let q_rad = if dt_amb <= 0.0 || params.emissivity <= 0.0 {
        0.0
    } else {
        let t_amb4 = t_amb * t_amb * t_amb * t_amb;
        let t4 = temp_k * temp_k * temp_k * temp_k;
        let t_c4 = t_c * t_c * t_c * t_c;
        let eff_t4 = f_open * t4 + (1.0 - f_open) * t_c4;
        params.emissivity * STEFAN_BOLTZMANN * (eff_t4 - t_amb4).max(0.0)
    };
    let q_cond = if dt_amb <= 0.0 || params.thermal_conductivity <= 0.0 {
        0.0
    } else {
        let depth = (0.5 * thickness_m).max(BED_THERMAL_DEPTH_M);
        params.thermal_conductivity * dt_amb / depth
    };
    let q_conv = if params.convective_coeff <= 0.0 {
        0.0
    } else {
        let dt_srf = t_c - t_amb;
        if dt_srf <= 0.0 {
            0.0
        } else {
            params.convective_coeff * dt_srf
        }
    };
    let q_tot = q_rad + q_cond + q_conv;

    // Effective heat capacity includes latent heat released during crystallisation.
    let dphi_dt = crystal_fraction_slope(temp_k, params);
    let cp_eff = params.specific_heat + params.latent_heat * dphi_dt;
    let h_eff = thickness_m.max(MIN_THERMAL_THICKNESS_M);
    let dtemp = (q_tot * dt_s) / (params.density * cp_eff * h_eff);
    let new_temp = (temp_k - dtemp).max(t_amb);

    let shear_factor = 1.0 / (1.0 + SHEAR_CRUST_DAMPING * speed_m_s.max(0.0));
    let q_crust_cond = if dt_amb <= 0.0 || params.thermal_conductivity <= 0.0 {
        0.0
    } else {
        params.thermal_conductivity * dt_amb / c_clamped.max(MIN_CRUST_CONDUCTION_M)
    };
    let q_crust = (q_rad + q_conv).min(q_crust_cond);
    let sensible_above_sol = params.specific_heat * (temp_k - params.solidus_temp).max(0.0);
    let freeze_enthalpy = params.density * (params.latent_heat + sensible_above_sol).max(1.0e4);
    let d_crust = (q_crust * dt_s / freeze_enthalpy) * shear_factor;

    let rel_phi = crystal_fraction(new_temp, params) / params.max_crystal_fraction;
    let bulk_floor = thickness_m * rel_phi * rel_phi;
    let new_crust = clamp_f64((c_clamped + d_crust).max(bulk_floor), 0.0, thickness_m);

    (new_temp, new_crust)
}

/// Evaluates `cool_and_grow_crust_with_open` for two wet cells in parallel
/// using [`F64x2`] vector divisions, bit-identical per lane.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(crate) fn cool_and_grow_crust_x2(
    temp_v: F64x2,
    thick_v: F64x2,
    crust_v: F64x2,
    f_open_v: F64x2,
    spd_v: F64x2,
    dt_s: f64,
    params: &LavaParams,
) -> (F64x2, F64x2) {
    #[cfg(target_arch = "wasm32")]
    {
        let [t0, t1] = temp_v.to_array();
        let [h0, h1] = thick_v.to_array();
        let [c0, c1] = crust_v.to_array();
        let [fo0, fo1] = f_open_v.to_array();
        let [s0, s1] = spd_v.to_array();
        let (nt0, nc0) = cool_and_grow_crust_with_open(t0, h0, c0, fo0, s0, dt_s, params);
        let (nt1, nc1) = cool_and_grow_crust_with_open(t1, h1, c1, fo1, s1, dt_s, params);
        return (F64x2::new(nt0, nt1), F64x2::new(nc0, nc1));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let t_amb = F64x2::splat(params.ambient_temp);
        let dt_amb = temp_v - t_amb;
        let hot = dt_amb.gt(zero);

        let insul = one + crust_v.max(zero) / F64x2::splat(CRUST_COND_SCALE_M);
        let t_c = F64x2::select(hot, t_amb + dt_amb / insul, t_amb);

        let q_rad = if params.emissivity <= 0.0 {
            zero
        } else {
            let t_amb4 = t_amb * t_amb * t_amb * t_amb;
            let t4 = temp_v * temp_v * temp_v * temp_v;
            let t_c4 = t_c * t_c * t_c * t_c;
            let eff_t4 = f_open_v * t4 + (one - f_open_v) * t_c4;
            let raw = F64x2::splat(params.emissivity)
                * F64x2::splat(STEFAN_BOLTZMANN)
                * (eff_t4 - t_amb4).max(zero);
            F64x2::select(hot, raw, zero)
        };

        let k_v = F64x2::splat(params.thermal_conductivity);
        let q_cond = if params.thermal_conductivity <= 0.0 {
            zero
        } else {
            let depth = (F64x2::splat(0.5) * thick_v).max(F64x2::splat(BED_THERMAL_DEPTH_M));
            F64x2::select(hot, k_v * dt_amb / depth, zero)
        };

        let q_conv = if params.convective_coeff <= 0.0 {
            zero
        } else {
            let dt_srf = t_c - t_amb;
            F64x2::select(
                dt_srf.gt(zero),
                F64x2::splat(params.convective_coeff) * dt_srf,
                zero,
            )
        };
        let q_tot = q_rad + q_cond + q_conv;

        let t_liq = F64x2::splat(params.liquidus_temp);
        let t_sol = F64x2::splat(params.solidus_temp);
        let span = F64x2::splat(params.liquidus_temp - params.solidus_temp);
        let max_phi = F64x2::splat(params.max_crystal_fraction);

        let in_mush = temp_v.lt(t_liq) & temp_v.gt(t_sol);
        let u_slope = ((t_liq - temp_v) / span).max(zero).min(one);
        let dphi_dt = F64x2::select(
            in_mush,
            max_phi * (F64x2::splat(6.0) * u_slope * (one - u_slope)) / span,
            zero,
        );

        let rho_v = F64x2::splat(params.density);
        let cp_v = F64x2::splat(params.specific_heat);
        let lat_v = F64x2::splat(params.latent_heat);
        let cp_eff = cp_v + lat_v * dphi_dt;
        let h_eff = thick_v.max(F64x2::splat(MIN_THERMAL_THICKNESS_M));
        let dt_v = F64x2::splat(dt_s);
        let dtemp = (q_tot * dt_v) / (rho_v * cp_eff * h_eff);
        let new_temp = (temp_v - dtemp).max(t_amb);

        let shear_factor = one / (one + F64x2::splat(SHEAR_CRUST_DAMPING) * spd_v.max(zero));
        let q_crust_cond = if params.thermal_conductivity <= 0.0 {
            zero
        } else {
            let c_depth = crust_v.max(F64x2::splat(MIN_CRUST_CONDUCTION_M));
            F64x2::select(hot, k_v * dt_amb / c_depth, zero)
        };
        let q_crust = (q_rad + q_conv).min(q_crust_cond);
        let sensible_above_sol = cp_v * (temp_v - t_sol).max(zero);
        let freeze_enthalpy = rho_v * (lat_v + sensible_above_sol).max(F64x2::splat(1.0e4));
        let d_crust = (q_crust * dt_v / freeze_enthalpy) * shear_factor;

        let u_new = ((t_liq - new_temp) / span).max(zero).min(one);
        let phi_mid = max_phi * (u_new * u_new * (F64x2::splat(3.0) - F64x2::splat(2.0) * u_new));
        let phi_new = F64x2::select(
            new_temp.ge(t_liq),
            zero,
            F64x2::select(new_temp.le(t_sol), max_phi, phi_mid),
        );
        let rel_phi = phi_new / max_phi;
        let bulk_floor = thick_v * rel_phi * rel_phi;
        let new_crust = (crust_v + d_crust).max(bulk_floor).max(zero).min(thick_v);

        (new_temp, new_crust)
    }
}

/// Evaluates `open_crust_fraction` for a pair of crust thicknesses in parallel
/// using 2-lane SIMD `exp_x2`.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn open_crust_fraction_x2(c0: f64, c1: f64) -> (f64, f64) {
    if c0 <= 0.0 && c1 <= 0.0 {
        return (1.0, 1.0);
    }
    if c0 <= 0.0 {
        return (1.0, open_crust_fraction(c1));
    }
    if c1 <= 0.0 {
        return (open_crust_fraction(c0), 1.0);
    }
    let (d0, d1) = crate::fast_exp::exp_x2(-c0 / CRUST_RAD_SCALE_M, -c1 / CRUST_RAD_SCALE_M);
    (
        MIN_CRACK_FRACTION + (1.0 - MIN_CRACK_FRACTION) * d0,
        MIN_CRACK_FRACTION + (1.0 - MIN_CRACK_FRACTION) * d1,
    )
}

/// Evaluates `open_crust_fraction` for four positive crust thicknesses in
/// parallel using 4-lane overlapped `exp_x4`.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn open_crust_fraction_x4(c0: f64, c1: f64, c2: f64, c3: f64) -> [f64; 4] {
    let inv = -1.0 / CRUST_RAD_SCALE_M;
    let _ = inv;
    let [d0, d1, d2, d3] = crate::fast_exp::exp_x4(
        if c0 > 0.0 {
            -c0 / CRUST_RAD_SCALE_M
        } else {
            0.0
        },
        if c1 > 0.0 {
            -c1 / CRUST_RAD_SCALE_M
        } else {
            0.0
        },
        if c2 > 0.0 {
            -c2 / CRUST_RAD_SCALE_M
        } else {
            0.0
        },
        if c3 > 0.0 {
            -c3 / CRUST_RAD_SCALE_M
        } else {
            0.0
        },
    );
    let scale = 1.0 - MIN_CRACK_FRACTION;
    [
        if c0 <= 0.0 {
            1.0
        } else {
            MIN_CRACK_FRACTION + scale * d0
        },
        if c1 <= 0.0 {
            1.0
        } else {
            MIN_CRACK_FRACTION + scale * d1
        },
        if c2 <= 0.0 {
            1.0
        } else {
            MIN_CRACK_FRACTION + scale * d2
        },
        if c3 <= 0.0 {
            1.0
        } else {
            MIN_CRACK_FRACTION + scale * d3
        },
    ]
}

/// Advances one cell's core temperature `temp_k` and surface crust thickness
/// `crust_m` over `dt_s` seconds, given current lava `thickness_m` and flow
/// `speed_m_s`. Returns `(new_temp_k, new_crust_m)`.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn cool_and_grow_crust(
    temp_k: f64,
    thickness_m: f64,
    crust_m: f64,
    speed_m_s: f64,
    dt_s: f64,
    params: &LavaParams,
) -> (f64, f64) {
    if thickness_m <= H_DRY || dt_s <= 0.0 {
        return (params.ambient_temp, 0.0);
    }
    if !params.cooling_enabled {
        return (temp_k, clamp_f64(crust_m, 0.0, thickness_m));
    }
    let c_clamped = clamp_f64(crust_m, 0.0, thickness_m);
    let f_open = open_crust_fraction(c_clamped);
    cool_and_grow_crust_with_open(
        temp_k,
        thickness_m,
        c_clamped,
        f_open,
        speed_m_s,
        dt_s,
        params,
    )
}
