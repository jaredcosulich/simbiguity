//! First-order coastal storm-surge estimator: inverse barometer plus steady
//! onshore wind setup over a continental shelf.
//!
//! This is a transparent first-order diagnostic estimate suitable for teaching
//! and live readouts — **not** a full 2D shallow-water surge model (callers
//! needing full wave/bathymetry surge dynamics can feed the engine's wind
//! stress and pressure slices into `simbiguity-rivers`).
//!
//! References:
//! - M. D. Powell, P. J. Vickery & T. A. Reinhold (2003), *Reduced drag
//!   coefficient for high wind speeds in tropical cyclones*, Nature 422,
//!   279–283 (high-wind surface drag cap `C_d <= 2.5 × 10⁻³`).

use crate::balance::DEFAULT_GRAVITY;

/// Nominal tropical seawater density `ρ_w`, in `kg/m³`.
pub const SEAWATER_DENSITY: f64 = 1025.0;

/// Surface marine air density `ρ_a` used for wind stress, in `kg/m³`.
pub const SURGE_AIR_DENSITY: f64 = 1.2;

/// High-wind air–sea drag coefficient cap `C_d,max = 2.5 × 10⁻³`
/// (Powell et al. 2003).
pub const DRAG_CAP_POWELL: f64 = 2.5e-3;

/// First-order coastal storm-surge breakdown at a coast point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurgeBreakdown {
    /// Static sea-level rise from reduced atmospheric pressure, metres.
    pub inverse_barometer_m: f64,
    /// Steady wind-stress pile-up across the continental shelf, metres
    /// (positive for onshore wind, negative for offshore setdown).
    pub wind_setup_m: f64,
    /// Combined first-order storm surge `max(0, inverse_barometer + wind_setup)`,
    /// metres.
    pub total_m: f64,
    /// Effective air–sea drag coefficient `C_d` (capped at `2.5 × 10⁻³`).
    pub drag_coefficient: f64,
    /// Surface wind stress magnitude `τ = ρ_a C_d U²`, in `Pa`.
    pub wind_stress_pa: f64,
}

/// Surface air–sea drag coefficient `C_d` for 10 m wind speed `wind_m_s`,
/// following Large & Pond (1981) at moderate winds and capped at `2.5 × 10⁻³`
/// in hurricane-force winds (Powell et al. 2003).
pub fn surface_drag_coefficient(wind_m_s: f64) -> f64 {
    if !wind_m_s.is_finite() {
        return 1.2e-3;
    }
    let u = wind_m_s.abs();
    if u <= 11.0 {
        1.2e-3
    } else {
        ((0.49 + 0.065 * u) * 1.0e-3).min(DRAG_CAP_POWELL)
    }
}

/// Surface wind stress magnitude `τ = ρ_a C_d(U) U²` (`Pa`) for 10 m wind speed
/// `wind_m_s` (`m/s`).
pub fn wind_stress(wind_m_s: f64) -> f64 {
    if !wind_m_s.is_finite() {
        return 0.0;
    }
    let u = wind_m_s.abs();
    SURGE_AIR_DENSITY * surface_drag_coefficient(u) * u * u
}

/// Static inverse-barometer sea-level rise `Δη_ib = Δp / (ρ_w g)` (metres) for
/// local atmospheric pressure drop `pressure_drop_hpa` (`hPa`, positive for
/// low pressure).
pub fn inverse_barometer(pressure_drop_hpa: f64) -> f64 {
    if !pressure_drop_hpa.is_finite() || pressure_drop_hpa <= 0.0 {
        return 0.0;
    }
    let dp_pa = pressure_drop_hpa * 100.0;
    dp_pa / (SEAWATER_DENSITY * DEFAULT_GRAVITY)
}

/// Steady wind setup `Δη_w = τ L / (ρ_w g h)` (metres) over a continental shelf
/// of width `shelf_width_m` (`m`) and mean depth `shelf_depth_m` (`m`), driven
/// by onshore wind component `onshore_wind_m_s` (`m/s`, positive onshore,
/// negative offshore).
pub fn wind_setup(onshore_wind_m_s: f64, shelf_width_m: f64, shelf_depth_m: f64) -> f64 {
    if !onshore_wind_m_s.is_finite()
        || !shelf_width_m.is_finite()
        || !shelf_depth_m.is_finite()
        || shelf_width_m <= 0.0
        || shelf_depth_m <= 0.0
    {
        return 0.0;
    }
    let tau = wind_stress(onshore_wind_m_s);
    let sign = if onshore_wind_m_s >= 0.0 { 1.0 } else { -1.0 };
    sign * (tau * shelf_width_m) / (SEAWATER_DENSITY * DEFAULT_GRAVITY * shelf_depth_m)
}

/// Combined first-order storm surge estimate at a coastal location:
/// inverse barometer plus steady onshore wind setup over a shelf of width
/// `shelf_width_m` and depth `shelf_depth_m`.
pub fn surge_estimate(
    pressure_drop_hpa: f64,
    onshore_wind_m_s: f64,
    shelf_width_m: f64,
    shelf_depth_m: f64,
) -> SurgeBreakdown {
    let ib = inverse_barometer(pressure_drop_hpa);
    let cd = surface_drag_coefficient(onshore_wind_m_s);
    let tau = wind_stress(onshore_wind_m_s);
    let ws = wind_setup(onshore_wind_m_s, shelf_width_m, shelf_depth_m);
    SurgeBreakdown {
        inverse_barometer_m: ib,
        wind_setup_m: ws,
        total_m: (ib + ws).max(0.0),
        drag_coefficient: cd,
        wind_stress_pa: tau,
    }
}
