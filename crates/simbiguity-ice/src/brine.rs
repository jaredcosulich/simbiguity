//! Sea-ice bulk salinity, brine-volume fraction, permeability ("rule of fives"),
//! and salt rejection into the underlying water column.
//!
//! - **Bulk ice salinity** follows Cox & Weeks (1988) growth-rate segregation
//!   `k_eff(v)`.
//! - **Brine-volume fraction** follows Frankenstein & Garner (1967):
//!   `ν_b = S_i · (49.185 / |T| + 0.532)` in parts per thousand (`‰`).
//! - **Permeability threshold** follows Golden et al. (1998) "rule of fives":
//!   at `S_i = 5 ‰` and `T = −5 °C`, `ν_b ≈ 51.85 ‰ ≈ 5%`, above which brine
//!   channels connect and gravity drainage accelerates.

use simbiguity_math::float::{abs, exp, ln};

/// Golden et al. (1998) brine-volume percolation threshold in parts per
/// thousand (`50 ‰ = 5%` liquid brine volume).
pub const BRINE_PERMEABILITY_THRESHOLD_PPT: f64 = 50.0;

/// Frankenstein & Garner (1967) brine-volume fraction in parts per thousand
/// (`‰`, i.e., `10×` percentage) for sea ice of bulk salinity `ice_salinity_psu`
/// at temperature `ice_temp_c` (`°C`, `< 0`).
///
/// Formula: `ν_b = S_i · (49.185 / |T| + 0.532)`.
/// At `S_i = 5 ‰`, `T = −5 °C`, returns `51.845 ‰` (`≈ 51.85 ‰`).
pub fn brine_volume_ppt(ice_salinity_psu: f64, ice_temp_c: f64) -> f64 {
    if ice_salinity_psu <= 0.0 || !ice_salinity_psu.is_finite() || !ice_temp_c.is_finite() {
        return 0.0;
    }
    if ice_temp_c >= 0.0 {
        return 1000.0;
    }
    let abs_t = abs(ice_temp_c).max(0.5);
    (ice_salinity_psu * (49.185 / abs_t + 0.532)).clamp(0.0, 1000.0)
}

/// Returns `true` when brine channels connect and allow gravity drainage
/// (`ν_b >= 50 ‰`, Golden's "rule of fives").
#[inline]
pub fn is_brine_permeable(brine_vol_ppt: f64) -> bool {
    brine_vol_ppt >= BRINE_PERMEABILITY_THRESHOLD_PPT
}

/// Effective salt segregation coefficient `k_eff(v)` from Cox & Weeks (1975,
/// 1988) as a function of ice growth velocity `growth_rate_m_s` (m/s).
///
/// Faster freezing traps more brine (`k_eff → 0.26..0.5+`); slower freezing
/// allows more salt to reject (`k_eff → 0.12`).
pub fn cox_weeks_segregation(growth_rate_m_s: f64) -> f64 {
    if !growth_rate_m_s.is_finite() || growth_rate_m_s <= 0.0 {
        return 0.12;
    }
    let v_cm_s = growth_rate_m_s * 100.0;
    if v_cm_s > 3.6e-5 {
        let e = exp((-7243.0 * v_cm_s).max(-60.0));
        (0.26 / (0.26 + 0.74 * e)).clamp(0.12, 0.90)
    } else if v_cm_s >= 2.0e-6 {
        (0.8925 + 0.0568 * ln(v_cm_s)).clamp(0.12, 0.35)
    } else {
        0.12
    }
}

/// Bulk salinity (`psu` / `‰`) of newly frozen sea ice growing at
/// `growth_rate_m_s` (m/s) from seawater of salinity `water_salinity_psu`.
pub fn bulk_ice_salinity_psu(water_salinity_psu: f64, growth_rate_m_s: f64) -> f64 {
    if water_salinity_psu <= 0.0 || !water_salinity_psu.is_finite() {
        return 0.0;
    }
    (water_salinity_psu * cox_weeks_segregation(growth_rate_m_s)).min(water_salinity_psu)
}

/// Salt rejected (`g/m²`) when `delta_h_m` metres of ice (density `rho_ice`,
/// bulk salinity `ice_salinity_psu`) freezes from water of salinity
/// `water_salinity_psu`.
pub fn rejected_salt_g_m2(
    delta_h_m: f64,
    rho_ice: f64,
    water_salinity_psu: f64,
    ice_salinity_psu: f64,
) -> f64 {
    if delta_h_m <= 0.0 || water_salinity_psu <= ice_salinity_psu {
        return 0.0;
    }
    rho_ice * delta_h_m * (water_salinity_psu - ice_salinity_psu)
}
