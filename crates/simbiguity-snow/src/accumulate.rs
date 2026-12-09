//! Snowfall accumulation by upward exposure and sky visibility, critical-angle
//! slope shedding, wind-drift redistribution, and clear-night hoarfrost.
//!
//! - **Rain–snow threshold**: precipitation falls as snow below
//!   [`RAIN_SNOW_THRESHOLD_C`] (`+1.0 °C`, USACE 1956; Jennings et al. 2018)
//!   and as rain at or above it.
//! - **Upward exposure**: `max(0, n · up)`, so vertical walls (`n · up = 0`)
//!   and overhangs receive strictly zero snowfall.
//! - **Critical slope**: roofs and slopes steeper than
//!   [`CRITICAL_SLOPE_DEGREES`] (`50°`, cited snow angle of repose / shedding
//!   threshold) shed snow rather than retaining it.
//! - **Wind drift**: when wind exceeds the saltation threshold
//!   ([`DRIFT_THRESHOLD_M_S`], `4.0 m/s`, Li & Pomeroy 1997), dry surface snow
//!   erodes from windward elements and deposits on leeward upward-facing
//!   elements while conserving total SWE.

use simbiguity_math::float::{cos, exp, sqrt};
use simbiguity_math::Vec3;

use crate::pack::{fresh_snow_density, MAX_COMPACTED_DENSITY, MIN_SNOW_DENSITY};
use crate::SnowElement;

/// Air temperature threshold (°C) below which precipitation falls as snow
/// rather than rain (USACE 1956; Jennings et al. 2018).
pub const RAIN_SNOW_THRESHOLD_C: f64 = 1.0;

/// Critical slope angle (degrees) above which snow slides off roofs and steep
/// faces rather than holding (snow's angle of repose / shedding angle).
pub const CRITICAL_SLOPE_DEGREES: f64 = 50.0;

/// Cosine of [`CRITICAL_SLOPE_DEGREES`] (`cos(50°) ≈ 0.642788`).
pub const CRITICAL_SLOPE_COS: f64 = 0.642_787_609_686_539_4;

/// Wind speed (m/s) above which loose dry surface snow begins saltating and
/// drifting toward lee slopes (Li & Pomeroy 1997).
pub const DRIFT_THRESHOLD_M_S: f64 = 4.0;

/// Returns `true` when precipitation at `air_temp_c` (°C) falls as snow rather
/// than liquid rain.
#[inline]
pub fn is_snow_temperature(air_temp_c: f64) -> bool {
    air_temp_c < RAIN_SNOW_THRESHOLD_C
}

/// Upward exposure factor `max(0, n · up)` for a surface normal `normal`.
///
/// Vertical walls (`n.y == 0`) and overhangs (`n.y < 0`) return strictly `0.0`.
#[inline]
pub fn upward_exposure(normal: Vec3) -> f64 {
    let len_sq = normal.x * normal.x + normal.y * normal.y + normal.z * normal.z;
    if len_sq <= 0.0 || !len_sq.is_finite() {
        return 0.0;
    }
    let ny = normal.y / sqrt(len_sq);
    if ny > 0.0 {
        ny
    } else {
        0.0
    }
}

/// Fraction `0..=1` of falling snow that a slope with unit-or-unnormalised
/// `normal` can retain without shedding.
///
/// - Flat surfaces up to `35°` retain `1.0`.
/// - Between `35°` and `50°` retention tapers smoothly to `0.0`.
/// - Slopes at or steeper than `50°` (`n·up ≤ cos(50°)`) return strictly `0.0`.
pub fn slope_retention(normal: Vec3) -> f64 {
    let ny = upward_exposure(normal);
    if ny <= CRITICAL_SLOPE_COS {
        return 0.0;
    }
    let cos_flat = cos(35.0_f64.to_radians());
    if ny >= cos_flat {
        return 1.0;
    }
    ((ny - CRITICAL_SLOPE_COS) / (cos_flat - CRITICAL_SLOPE_COS)).clamp(0.0, 1.0)
}

/// Applies snowfall (or liquid rain if `air_temp_c >= RAIN_SNOW_THRESHOLD_C`),
/// slope shedding, and clear-night hoarfrost to a single surface element.
///
/// Returns `(added_swe_kg_m2, shed_swe_kg_m2, rain_kg_m2)`.
pub fn accumulate_element(
    elem: &mut SnowElement,
    air_temp_c: f64,
    precip_mm_per_h: f64,
    cloud_cover: f64,
    relative_humidity: f64,
    dt_s: f64,
) -> (f64, f64, f64) {
    if dt_s <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let exp_up = upward_exposure(elem.normal);
    let sky = elem.sky_visibility.clamp(0.0, 1.0);
    let retention = slope_retention(elem.normal);
    let mut added_swe = 0.0;
    let mut shed_swe = 0.0;
    let mut rain_kg_m2 = 0.0;

    // 1. Shed any pre-existing snow sitting on a slope steeper than 50° (or
    //    above the slope's stability capacity).
    if elem.depth_m > 0.0 && retention <= 0.0 {
        let swe_before = elem.swe_kg_m2();
        // Steep roofs slide clear with a 15-minute characteristic shedding time.
        let keep = exp(-dt_s / 900.0);
        let swe_after = if keep < 1e-4 { 0.0 } else { swe_before * keep };
        shed_swe += swe_before - swe_after;
        if swe_after <= 1e-9 {
            elem.clear_snow();
        } else {
            elem.depth_m = swe_after / elem.density_kg_m3;
        }
    }

    // 2. Precipitation: snow below +1 °C, rain at or above +1 °C.
    let precip_rate = precip_mm_per_h.max(0.0);
    if precip_rate > 0.0 && exp_up > 0.0 && sky > 0.0 {
        // 1 mm/h of water equivalent = 1 kg/(m^2 · h).
        let incoming_kg_m2 = precip_rate * (dt_s / 3600.0) * exp_up * sky;
        if is_snow_temperature(air_temp_c) {
            let kept = incoming_kg_m2 * retention;
            shed_swe += incoming_kg_m2 - kept;
            if kept > 0.0 {
                let fresh_rho = fresh_snow_density(air_temp_c);
                deposit_fresh_snow(elem, kept, fresh_rho, air_temp_c.min(0.0));
                added_swe += kept;
            }
        } else {
            rain_kg_m2 = incoming_kg_m2;
            // Warm rain wets any existing snowpack (capped later by melt drainage).
            if elem.depth_m > 0.0 {
                elem.liquid_water_kg_m2 += rain_kg_m2;
            }
        }
    }

    // 3. Clear-night hoarfrost deposition: radiative sky cooling below freezing
    //    with humid air deposits thin frost on exposed upward surfaces.
    let clear = (1.0 - cloud_cover.clamp(0.0, 1.0)).max(0.0);
    let rh = relative_humidity.clamp(0.0, 1.0);
    if air_temp_c < -0.5
        && precip_rate <= 0.0
        && clear > 0.5
        && rh > 0.78
        && exp_up > 0.0
        && sky > 0.0
    {
        let frost_rate_mm_h =
            0.03 * clear * ((rh - 0.78) / 0.22) * ((-air_temp_c).min(15.0) / 15.0);
        let frost_swe = frost_rate_mm_h * (dt_s / 3600.0) * exp_up * sky * retention;
        if frost_swe > 0.0 {
            deposit_fresh_snow(elem, frost_swe, 90.0, air_temp_c.min(0.0));
            elem.frost_kg_m2 += frost_swe;
            added_swe += frost_swe;
        }
    }

    (added_swe, shed_swe, rain_kg_m2)
}

/// Mixes `swe_kg_m2` of newly fallen snow at `fresh_rho` (kg/m³) and
/// `fresh_temp_c` (°C) onto `elem`, updating depth, bulk density, age, and
/// temperature by mass-weighted conservation.
pub(crate) fn deposit_fresh_snow(
    elem: &mut SnowElement,
    swe_kg_m2: f64,
    fresh_rho: f64,
    fresh_temp_c: f64,
) {
    if swe_kg_m2 <= 0.0 {
        return;
    }
    let rho_new = fresh_rho.clamp(MIN_SNOW_DENSITY, MAX_COMPACTED_DENSITY);
    let old_swe = elem.swe_kg_m2();
    let total_swe = old_swe + swe_kg_m2;
    let total_depth = elem.depth_m + swe_kg_m2 / rho_new;
    elem.depth_m = total_depth;
    elem.density_kg_m3 = (total_swe / total_depth).clamp(MIN_SNOW_DENSITY, MAX_COMPACTED_DENSITY);
    // Fresh snow resets surface age proportionally to its mass fraction.
    elem.age_s = if total_swe > 0.0 {
        elem.age_s * (old_swe / total_swe)
    } else {
        0.0
    };
    elem.temperature_c = if total_swe > 0.0 {
        ((elem.temperature_c * old_swe + fresh_temp_c.min(0.0) * swe_kg_m2) / total_swe).min(0.0)
    } else {
        fresh_temp_c.min(0.0)
    };
}

/// Redistributes loose dry snow from windward elements to leeward upward-facing
/// elements when wind speed exceeds [`DRIFT_THRESHOLD_M_S`], strictly
/// conserving total SWE across `elements`.
///
/// `wind` is the horizontal wind velocity vector (m/s) in world space (the
/// direction the air moves toward).
pub fn redistribute_wind_drift(elements: &mut [SnowElement], wind: Vec3, dt_s: f64) {
    if elements.len() < 2 || dt_s <= 0.0 {
        return;
    }
    let speed = sqrt(wind.x * wind.x + wind.z * wind.z);
    if speed <= DRIFT_THRESHOLD_M_S {
        return;
    }
    let wx = wind.x / speed;
    let wz = wind.z / speed;

    // Transport intensity scales with excess wind speed above threshold.
    let excess = (speed - DRIFT_THRESHOLD_M_S).min(20.0);
    let drift_frac = (1.0 - exp(-0.00015 * excess * dt_s)).clamp(0.0, 0.35);

    // Measure total leeward receiving weight (only stable upward surfaces).
    let mut lee_weight_sum = 0.0;
    for e in elements.iter() {
        let ret = slope_retention(e.normal);
        if ret <= 0.0 {
            continue;
        }
        // Leeward surface has horizontal normal aligned with wind direction
        // (or sheltered low-slope face behind an obstacle).
        let horiz_dot = e.normal.x * wx + e.normal.z * wz;
        let w = (horiz_dot.max(0.0) + 0.15 * (1.0 - e.sky_visibility.clamp(0.0, 1.0)))
            * ret
            * e.area_m2;
        lee_weight_sum += w;
    }
    if lee_weight_sum <= 1e-12 {
        return;
    }

    // Erode dry snow from exposed windward faces (normal points into wind).
    let mut eroded_mass_kg = 0.0;
    let mut eroded_rho_weighted = 0.0;
    let mut eroded_temp_weighted = 0.0;
    for e in elements.iter_mut() {
        if e.depth_m <= 0.0 || e.liquid_water_kg_m2 > 0.05 * e.swe_kg_m2() {
            continue; // wet snow resists wind erosion
        }
        let horiz_dot = e.normal.x * wx + e.normal.z * wz;
        if horiz_dot < -0.05 {
            let factor = (-horiz_dot) * e.sky_visibility.clamp(0.0, 1.0) * drift_frac;
            let swe = e.swe_kg_m2();
            let loss_swe = swe * factor;
            let loss_mass = loss_swe * e.area_m2;
            if loss_mass > 0.0 {
                let rem_swe = (swe - loss_swe).max(0.0);
                e.depth_m = if rem_swe > 0.0 {
                    rem_swe / e.density_kg_m3
                } else {
                    0.0
                };
                eroded_mass_kg += loss_mass;
                eroded_rho_weighted += loss_mass * e.density_kg_m3;
                eroded_temp_weighted += loss_mass * e.temperature_c;
            }
        }
    }

    if eroded_mass_kg <= 0.0 {
        return;
    }
    let avg_rho =
        (eroded_rho_weighted / eroded_mass_kg).clamp(MIN_SNOW_DENSITY, MAX_COMPACTED_DENSITY);
    let avg_temp = (eroded_temp_weighted / eroded_mass_kg).min(0.0);

    // Deposit exact conserved mass onto leeward receiving faces.
    for e in elements.iter_mut() {
        let ret = slope_retention(e.normal);
        if ret <= 0.0 || e.area_m2 <= 0.0 {
            continue;
        }
        let horiz_dot = e.normal.x * wx + e.normal.z * wz;
        let w = (horiz_dot.max(0.0) + 0.15 * (1.0 - e.sky_visibility.clamp(0.0, 1.0)))
            * ret
            * e.area_m2;
        if w > 0.0 {
            let gain_mass = eroded_mass_kg * (w / lee_weight_sum);
            let gain_swe = gain_mass / e.area_m2;
            deposit_fresh_snow(e, gain_swe, avg_rho, avg_temp);
        }
    }
}
