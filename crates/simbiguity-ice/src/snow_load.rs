//! Buoyancy, freeboard, snow-load flooding threshold, and snow-ice formation.
//!
//! Floating ice stays above the waterline only while its upward buoyancy
//! `(ρ_w − ρ_i) · h_i` exceeds the weight `ρ_s · h_s` of snow resting on top.
//! When `h_s > h_i · (ρ_w − ρ_i) / ρ_s`, the ice surface sinks below the
//! waterline (negative freeboard), lake or sea water floods the base of the
//! snowpack, and the saturated slush refreezes into opaque white **snow ice**.

/// Ice-surface freeboard (metres above waterline) for a floating ice sheet of
/// thickness `ice_thickness_m` carrying `snow_depth_m` of snow.
///
/// Positive means the ice top is dry and above water; negative means the snow
/// load has pushed the ice below the waterline (flooding regime).
pub fn freeboard_m(
    ice_thickness_m: f64,
    snow_depth_m: f64,
    rho_water: f64,
    rho_ice: f64,
    rho_snow: f64,
) -> f64 {
    if rho_water <= 0.0 || !rho_water.is_finite() {
        return 0.0;
    }
    let h_i = ice_thickness_m.max(0.0);
    let h_s = snow_depth_m.max(0.0);
    ((rho_water - rho_ice) * h_i - rho_snow * h_s) / rho_water
}

/// Snow depth (metres) that depresses floating ice of thickness
/// `ice_thickness_m` exactly to the waterline (`freeboard = 0`):
///
/// `h_s,flood = h_i · (ρ_w − ρ_i) / ρ_s`
///
/// For `h_i = 0.30 m`, `ρ_w = 1000`, `ρ_i = 917`, `ρ_s = 300`, returns `0.083 m`.
pub fn snow_flooding_threshold_m(
    ice_thickness_m: f64,
    rho_water: f64,
    rho_ice: f64,
    rho_snow: f64,
) -> f64 {
    if ice_thickness_m <= 0.0 || rho_snow <= 0.0 || rho_water <= rho_ice {
        return 0.0;
    }
    ice_thickness_m * (rho_water - rho_ice) / rho_snow
}

/// Computes the thickness of white snow-ice (`m`) and remaining dry snow (`m`)
/// after negative freeboard floods the base of the snowpack and refreezes it
/// back to neutral freeboard (Leppäranta 1983).
///
/// Returns `(added_snow_ice_m, remaining_snow_m)`.
pub fn flood_snow_to_snow_ice(
    ice_thickness_m: f64,
    snow_depth_m: f64,
    rho_water: f64,
    rho_ice: f64,
    rho_snow: f64,
    rho_snow_ice: f64,
) -> (f64, f64) {
    let fb = freeboard_m(ice_thickness_m, snow_depth_m, rho_water, rho_ice, rho_snow);
    if fb >= 0.0 || snow_depth_m <= 0.0 {
        return (0.0, snow_depth_m.max(0.0));
    }
    // Converting Δh_s of snow into Δh_si = Δh_s of snow-ice (same thickness,
    // pores filled by lake/sea water) adds buoyancy (ρ_w - ρ_si + ρ_s) · Δh_si.
    // To bring freeboard back to 0:
    //   (ρ_w - ρ_i)·h_i + (ρ_w - ρ_si)·Δh_si = ρ_s·(h_s - Δh_si)
    //   ⇒ Δh_si = (ρ_s·h_s - (ρ_w - ρ_i)·h_i) / (ρ_w - ρ_si + ρ_s)
    let denom = rho_water - rho_snow_ice + rho_snow;
    if denom <= 1e-6 {
        return (0.0, snow_depth_m.max(0.0));
    }
    let deficit = rho_snow * snow_depth_m - (rho_water - rho_ice) * ice_thickness_m.max(0.0);
    let dh = (deficit / denom).clamp(0.0, snow_depth_m);
    (dh, (snow_depth_m - dh).max(0.0))
}
