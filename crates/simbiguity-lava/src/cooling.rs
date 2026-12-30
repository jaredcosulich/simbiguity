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

/// Advances one cell's core temperature `temp_k` and surface crust thickness
/// `crust_m` over `dt_s` seconds, given current lava `thickness_m` and flow
/// `speed_m_s`. Returns `(new_temp_k, new_crust_m)`.
#[inline]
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
    let q_rad = radiative_heat_flux(temp_k, c_clamped, params);
    let q_cond = conductive_heat_flux(temp_k, thickness_m, params);
    let q_conv = convective_heat_flux(temp_k, c_clamped, params);
    let q_tot = q_rad + q_cond + q_conv;

    // Effective heat capacity includes latent heat released during crystallisation.
    let dphi_dt = crystal_fraction_slope(temp_k, params);
    let cp_eff = params.specific_heat + params.latent_heat * dphi_dt;
    let h_eff = thickness_m.max(MIN_THERMAL_THICKNESS_M);
    let dtemp = (q_tot * dt_s) / (params.density * cp_eff * h_eff);
    let new_temp = (temp_k - dtemp).max(params.ambient_temp);

    // Crust growth is limited by the smaller of surface radiative+convective
    // heat extraction and conduction through the existing crust (Stefan law),
    // moderated by channel shear (fast lava tears its crust; stagnant margins
    // and stalled sheets thicken as `√t`).
    let shear_factor = 1.0 / (1.0 + SHEAR_CRUST_DAMPING * speed_m_s.max(0.0));
    let q_crust_cond = crust_conductive_heat_flux(temp_k, c_clamped, params);
    let q_crust = (q_rad + q_conv).min(q_crust_cond);
    let sensible_above_sol = params.specific_heat * (temp_k - params.solidus_temp).max(0.0);
    let freeze_enthalpy = params.density * (params.latent_heat + sensible_above_sol).max(1.0e4);
    let d_crust = (q_crust * dt_s / freeze_enthalpy) * shear_factor;

    // Bulk solidification floor: as temperature drops toward solidus, the whole
    // thickness progressively locks into solid crust.
    let rel_phi = crystal_fraction(new_temp, params) / params.max_crystal_fraction;
    let bulk_floor = thickness_m * rel_phi * rel_phi;
    let new_crust = clamp_f64((c_clamped + d_crust).max(bulk_floor), 0.0, thickness_m);

    (new_temp, new_crust)
}
