//! Equations of state for fresh water and seawater: density, freezing point,
//! and the temperature of maximum density.
//!
//! - **Fresh water density** uses Tanaka et al. (2001, CIPM) with its maximum
//!   density `999.974950 kg/m³` at `3.983035 °C`.
//! - **Seawater density** uses UNESCO EOS-80 (Millero & Poisson 1981) at
//!   one standard atmosphere.
//! - **Freezing point** uses UNESCO (1983):
//!   `T_f(S, p) = −0.0575 S + 1.710523e-3 S^1.5 − 2.154996e-4 S² − 7.53e-4 p`.
//!
//! Above `S ≈ 24.7 psu`, the temperature of maximum density falls below the
//! freezing point, so seawater does not stratify with a warm `4 °C` bottom
//! layer before freezing.

use simbiguity_math::float::{abs, sqrt};

/// Exact temperature of maximum density of pure water in Tanaka et al. (2001), °C.
pub const FRESH_WATER_MAX_DENSITY_TEMP_C: f64 = 3.983_035;

/// Maximum density of pure air-free water in Tanaka et al. (2001), kg/m³.
pub const FRESH_WATER_MAX_DENSITY_KG_M3: f64 = 999.974_950;

/// Pure-water density at 1 atm from Tanaka et al. (2001, CIPM), kg/m³.
///
/// Valid from `−10 °C` (supercooled) to `+40 °C`. Peaks at `3.983035 °C`.
pub fn fresh_water_density(temp_c: f64) -> f64 {
    const A1: f64 = -3.983_035;
    const A2: f64 = 301.797;
    const A3: f64 = 522_528.9;
    const A4: f64 = 69.348_81;
    const A5: f64 = 999.974_950;

    let t = temp_c.clamp(-10.0, 40.0);
    let d = t + A1;
    A5 * (1.0 - (d * d * (t + A2)) / (A3 * (t + A4)))
}

/// Pure-water SMOW reference density polynomial `ρ_0(T)` from UNESCO EOS-80
/// (Millero & Poisson 1981), kg/m³.
#[inline]
fn eos80_pure_water_density(t: f64) -> f64 {
    999.842_594
        + t * (6.793_952e-2
            + t * (-9.095_290e-3 + t * (1.001_685e-4 + t * (-1.120_083e-6 + t * 6.536_332e-9))))
}

/// First derivative `dρ_0/dT` of the EOS-80 SMOW polynomial, kg/(m³·°C).
#[inline]
fn eos80_pure_water_drho_dt(t: f64) -> f64 {
    6.793_952e-2 + t * (-1.819_058e-2 + t * (3.005_055e-4 + t * (-4.480_332e-6 + t * 3.268_166e-8)))
}

/// Second derivative `d²ρ_0/dT²` of the EOS-80 SMOW polynomial, kg/(m³·°C²).
#[inline]
fn eos80_pure_water_d2rho_dt2(t: f64) -> f64 {
    -1.819_058e-2 + t * (6.010_110e-4 + t * (-1.344_099_6e-5 + t * 1.307_266_4e-7))
}

/// Seawater density at atmospheric pressure (`p = 0 dbar`) from UNESCO EOS-80
/// (Millero & Poisson 1981), kg/m³.
///
/// For `salinity_psu <= 0.0`, delegates to [`fresh_water_density`] (Tanaka et al.
/// 2001) so freshwater calls see the CIPM maximum at `3.983035 °C`.
pub fn seawater_density(temp_c: f64, salinity_psu: f64) -> f64 {
    if salinity_psu <= 0.0 {
        return fresh_water_density(temp_c);
    }
    let t = temp_c.clamp(-10.0, 40.0);
    let s = salinity_psu.clamp(0.0, 45.0);
    let rho0 = eos80_pure_water_density(t);
    let a = 8.244_93e-1 + t * (-4.089_9e-3 + t * (7.643_8e-5 + t * (-8.246_7e-7 + t * 5.387_5e-9)));
    let b = -5.724_66e-3 + t * (1.022_7e-4 - 1.654_6e-6 * t);
    let c = 4.831_4e-4;
    rho0 + a * s + b * s * sqrt(s) + c * s * s
}

/// Freezing point of water `T_f(S, p)` from UNESCO (1983), °C.
///
/// `salinity_psu` is practical salinity (psu, `>= 0`); `pressure_dbar` is
/// hydrostatic pressure in decibars (roughly depth in metres, `>= 0`).
/// At `S = 35 psu`, `p = 0 dbar`, this returns `-1.9223 °C`.
pub fn freezing_point(salinity_psu: f64, pressure_dbar: f64) -> f64 {
    let s = salinity_psu.max(0.0);
    let p = pressure_dbar.max(0.0);
    -0.0575 * s + 1.710_523e-3 * s * sqrt(s) - 2.154_996e-4 * s * s - 7.53e-4 * p
}

/// Temperature of maximum density `T_ρmax(S)` at 1 atm, °C.
///
/// For `salinity_psu <= 0.0`, returns [`FRESH_WATER_MAX_DENSITY_TEMP_C`]
/// (`3.983035 °C`). For positive salinity, solves `∂ρ/∂T = 0` under UNESCO
/// EOS-80 via Newton's method.
pub fn temperature_of_max_density(salinity_psu: f64) -> f64 {
    if salinity_psu <= 0.0 {
        return FRESH_WATER_MAX_DENSITY_TEMP_C;
    }
    let s = salinity_psu.clamp(0.0, 45.0);
    let s32 = s * sqrt(s);
    // Linear seed: T_max ≈ 3.98 - 0.216 * S.
    let mut t = 3.98 - 0.216 * s;
    for _ in 0..12 {
        let da_dt = -4.089_9e-3 + t * (1.528_76e-4 + t * (-2.474_01e-6 + t * 2.155e-8));
        let d2a_dt2 = 1.528_76e-4 + t * (-4.948_02e-6 + t * 6.465e-8);
        let db_dt = 1.022_7e-4 - 3.309_2e-6 * t;
        let d2b_dt2 = -3.309_2e-6;

        let f = eos80_pure_water_drho_dt(t) + da_dt * s + db_dt * s32;
        let df = eos80_pure_water_d2rho_dt2(t) + d2a_dt2 * s + d2b_dt2 * s32;
        if abs(df) < 1e-12 {
            break;
        }
        let step = f / df;
        t -= step;
        if abs(step) < 1e-11 {
            break;
        }
    }
    t
}

/// Returns the transition salinity (psu) at atmospheric pressure where the
/// temperature of maximum density equals the freezing point (`T_ρmax(S) = T_f(S)`).
///
/// Under UNESCO EOS-80 + UNESCO 1983 this is `≈ 24.70 psu`. Below it, cooling
/// water reaches a density maximum above freezing and forms inverse
/// stratification under ice; above it, density rises monotonically to freezing.
pub fn max_density_freezing_crossover_psu() -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 40.0_f64;
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        let diff = temperature_of_max_density(mid) - freezing_point(mid, 0.0);
        if diff > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}
