//! Moist air thermodynamics: adiabatic lapse rates, lifting condensation level,
//! parcel ascent and CAPE, nocturnal dew/frost/radiation fog, and a closed-jar
//! evaporation–condensation box.
//!
//! Clouds, dew and fog all follow from one physical fact: warm air holds far
//! more water vapour than cold air (the Clausius–Clapeyron / Magnus curve in
//! [`crate::derived::saturation_vapour_pressure`]). Cool air below its dew
//! point — whether by lifting a parcel so it expands, letting grass radiate to
//! a clear night sky, or pressing warm vapour against a cold glass lid — and
//! the excess condenses.
//!
//! Every calculation uses only deterministic float math from `simbiguity-math`
//! and a seeded [`simbiguity_core::Rng`], and takes or returns plain numbers
//! so a caller can couple it to `simbiguity-render`, `simbiguity-snow` or
//! other engines without crate dependencies.

mod jar;
mod night;
mod parcel;
mod sounding;

pub use jar::{ClosedJar, ClosedJarConfig, ClosedJarInput, ClosedJarState};
pub use night::{NightSurface, NightSurfaceConfig, NightSurfaceInput, NightSurfaceState};
pub use parcel::{Parcel, ParcelPoint, ParcelResult};
pub use sounding::{Sounding, SoundingLevel};

use simbiguity_math::float::powf;

use crate::derived::saturation_vapour_pressure;

/// Standard gravitational acceleration, m/s².
pub const GRAVITY: f64 = 9.80665;

/// Specific heat of dry air at constant pressure `c_p`, J/(kg·K).
pub const CP_DRY: f64 = 1004.0;

/// Specific gas constant for dry air `R_d`, J/(kg·K).
pub const R_DRY: f64 = 287.05;

/// Specific gas constant for water vapour `R_v`, J/(kg·K).
pub const R_VAPOUR: f64 = 461.5;

/// Ratio of molecular weights of water vapour to dry air (`R_d / R_v ≈ 0.622`).
pub const EPSILON: f64 = R_DRY / R_VAPOUR;

/// Standard sea-level atmospheric pressure, hPa.
pub const STANDARD_PRESSURE_HPA: f64 = 1013.25;

/// Espy's approximation constant: metres of cloud-base altitude per °C of
/// surface temperature–dew-point spread (`T − T_d`).
pub const ESPY_METRES_PER_DEGREE: f64 = 125.0;

/// Kelvin offset at 0 °C.
pub(crate) const KELVIN_OFFSET: f64 = 273.15;

/// Latent heat of vapourisation at 0 °C, J/kg.
const LATENT_HEAT_VAP_0C: f64 = 2.501e6;

/// Latent heat of sublimation (deposition to frost), J/kg.
pub(crate) const LATENT_HEAT_SUBLIMATION: f64 = 2.834e6;

/// Clear-air meteorological visibility cap, m.
pub(crate) const CLEAR_VISIBILITY_M: f64 = 20_000.0;

/// Reference air density near sea level, kg/m³.
pub(crate) const RHO_AIR: f64 = 1.225;

/// Clamps `x` to `[lo, hi]` without dynamic panic formatting in WASM.
pub(crate) fn clamp_range(x: f64, lo: f64, hi: f64) -> f64 {
    if !x.is_finite() || x <= lo {
        lo
    } else if x >= hi {
        hi
    } else {
        x
    }
}

/// Latent heat of vapourisation of water at `temperature_c` °C, J/kg.
///
/// Linear fit `L_v(T) = 2.501×10⁶ − 2370·T` (Rogers & Yau; Stull, *Practical
/// Meteorology*): `2.501 MJ/kg` at 0 °C and `2.454 MJ/kg` at 20 °C.
pub fn latent_heat_vapourisation(temperature_c: f64) -> f64 {
    let t = clamp_range(temperature_c, -60.0, 100.0);
    (LATENT_HEAT_VAP_0C - 2370.0 * t).max(2.0e6)
}

/// Saturation water-vapour mixing ratio `r_s` (kg vapour per kg dry air) at
/// `temperature_c` °C and total pressure `pressure_hpa` hPa.
///
/// Uses `r_s = ε · e_s(T) / (p − e_s(T))` with `e_s` from
/// [`saturation_vapour_pressure`].
pub fn saturation_mixing_ratio(temperature_c: f64, pressure_hpa: f64) -> f64 {
    if !temperature_c.is_finite() || !pressure_hpa.is_finite() {
        return 0.0;
    }
    let p = pressure_hpa.max(1.0);
    let es = saturation_vapour_pressure(clamp_range(temperature_c, -90.0, 80.0)).min(p * 0.99);
    EPSILON * es / (p - es)
}

/// Virtual temperature `T_v` in kelvin for air at `temperature_c` °C with
/// water-vapour mixing ratio `mixing_ratio` (kg/kg).
///
/// Water vapour is lighter than dry air (`ε ≈ 0.622`), so moist air is more
/// buoyant than dry air at the same temperature:
/// `T_v = T · (1 + r/ε) / (1 + r)`.
pub fn virtual_temperature_k(temperature_c: f64, mixing_ratio: f64) -> f64 {
    let tk = (temperature_c + KELVIN_OFFSET).max(120.0);
    let r = if mixing_ratio.is_finite() && mixing_ratio > 0.0 {
        mixing_ratio
    } else {
        0.0
    };
    tk * (1.0 + r / EPSILON) / (1.0 + r)
}

/// Dry adiabatic lapse rate `Γ_d = g / c_p`, in K/m (≈ `0.009768 K/m`, or
/// `9.77 K/km` with `g = 9.80665 m/s²` and `c_p = 1004 J/(kg·K)`).
///
/// An unsaturated air parcel rising without exchanging heat expands as
/// pressure drops and cools at this exact rate.
pub fn dry_lapse_rate() -> f64 {
    GRAVITY / CP_DRY
}

/// Saturated pseudo-adiabatic (moist) lapse rate `Γ_m(T, p)`, in K/m, at
/// `temperature_c` °C and `pressure_hpa` hPa.
///
/// ```text
/// Γ_m = g · (1 + L_v · r_s / (R_d · T)) / (c_p + L_v² · r_s · ε / (R_d · T²))
/// ```
///
/// Condensing water releases latent heat `L_v`, slowing the parcel's cooling.
/// At 20 °C and 1000 hPa this is about `4.3 K/km` (`0.0043 K/m`), less than
/// half the dry rate; in freezing upper air where `r_s → 0` it approaches
/// [`dry_lapse_rate`].
pub fn moist_lapse_rate(temperature_c: f64, pressure_hpa: f64) -> f64 {
    if !temperature_c.is_finite() || !pressure_hpa.is_finite() {
        return dry_lapse_rate();
    }
    let t = clamp_range(temperature_c, -90.0, 60.0);
    let tk = t + KELVIN_OFFSET;
    let p = pressure_hpa.max(10.0);
    let rs = saturation_mixing_ratio(t, p);
    let lv = latent_heat_vapourisation(t);
    let num = 1.0 + (lv * rs) / (R_DRY * tk);
    let den = CP_DRY + (lv * lv * rs * EPSILON) / (R_DRY * tk * tk);
    GRAVITY * num / den
}

/// Espy's rule for the lifting condensation level (cloud base height above
/// parcel start), in metres: `125 m × (T − T_d)`.
///
/// Matches the cross-check formula in `simbiguity-render` (`1250 m` at
/// `T = 25 °C`, `T_d = 15 °C`). Saturated air (`T ≤ T_d`) returns `0.0`.
pub fn espy_lcl(temperature_c: f64, dew_point_c: f64) -> f64 {
    if !temperature_c.is_finite() || !dew_point_c.is_finite() {
        return 0.0;
    }
    ESPY_METRES_PER_DEGREE * (temperature_c - dew_point_c).max(0.0)
}

/// Exact iterative lifting condensation level (height above parcel start where
/// a rising dry-adiabatic parcel reaches 100% relative humidity), in metres.
///
/// Solves `e_s(T_0 − Γ_d · z) = e_s(T_{d0}) · (T_K(z) / T_{K0})^(c_p / R_d)`
/// by deterministic bisection. Because both temperature and pressure fall as
/// the parcel ascends, the exact height tracks [`espy_lcl`] closely (within a
/// few metres near 25 °C / 15 °C) and remains accurate across extreme spreads.
/// Returns `0.0` when the parcel is already saturated (`T ≤ T_d`).
pub fn lifting_condensation_level(temperature_c: f64, dew_point_c: f64) -> f64 {
    if !temperature_c.is_finite() || !dew_point_c.is_finite() || temperature_c <= dew_point_c {
        return 0.0;
    }
    let t0 = clamp_range(temperature_c, -80.0, 60.0);
    let td0 = clamp_range(dew_point_c, -90.0, t0);
    let tk0 = t0 + KELVIN_OFFSET;
    let e0 = saturation_vapour_pressure(td0);
    let gamma_d = dry_lapse_rate();
    let cp_over_rd = CP_DRY / R_DRY;

    let diff = |z: f64| -> f64 {
        let tz = t0 - gamma_d * z;
        let tkz = (tk0 - gamma_d * z).max(120.0);
        let p_ratio = powf(tkz / tk0, cp_over_rd);
        saturation_vapour_pressure(tz) - e0 * p_ratio
    };

    let max_z = ((tk0 - 150.0) / gamma_d).max(1.0);
    let mut lo = 0.0;
    let mut hi = (espy_lcl(t0, td0) * 1.5).max(500.0).min(max_z);
    while diff(hi) > 0.0 && hi < max_z {
        hi = (hi * 2.0).min(max_z);
    }
    if diff(hi) > 0.0 {
        return max_z;
    }
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if diff(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Horizontal visibility in metres from fog liquid water content `lwc_g_per_m3`
/// (g/m³), using Kunkel (1984) extinction `β = 144.7 · LWC^0.88` km⁻¹ and
/// Koschmieder's law `V = 3.912 / β` km, capped at 20 km in clear air.
pub fn fog_visibility_m(lwc_g_per_m3: f64) -> f64 {
    if !lwc_g_per_m3.is_finite() || lwc_g_per_m3 <= 1e-5 {
        return CLEAR_VISIBILITY_M;
    }
    let beta_per_km = 144.7 * powf(lwc_g_per_m3, 0.88);
    let vis_m = (3.912 / beta_per_km) * 1000.0;
    clamp_range(vis_m, 15.0, CLEAR_VISIBILITY_M)
}
