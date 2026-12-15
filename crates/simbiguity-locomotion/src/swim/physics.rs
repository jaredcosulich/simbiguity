//! Pure Lighthill elongated-body hydrodynamic formulas and midline wave evaluation.

use core::f64::consts::{PI, TAU};

use simbiguity_math::float::{clamp_f64, sin};
use simbiguity_math::Vec2;

use super::plan::{SwimmerPlan, MIDLINE_POINTS};

/// Dimensionless Strouhal number $\mathrm{St} = f A / U$ (Taylor, Nudds & Thomas 2003).
///
/// Returns `0.0` when `speed_m_s <= 1e-9` or any input is non-positive / non-finite.
pub fn strouhal_number(freq_hz: f64, peak_to_peak_amp_m: f64, speed_m_s: f64) -> f64 {
    if !freq_hz.is_finite()
        || !peak_to_peak_amp_m.is_finite()
        || !speed_m_s.is_finite()
        || freq_hz <= 0.0
        || peak_to_peak_amp_m <= 0.0
        || speed_m_s <= 1e-9
    {
        return 0.0;
    }
    (freq_hz * peak_to_peak_amp_m) / speed_m_s
}

/// Lighthill's (1960, 1971) elongated-body mean reactive thrust in newtons:
///
/// $$\bar{T} = \frac{1}{4} m_a (\pi f A)^2 \left(1 - \frac{U^2}{(f \lambda)^2}\right).$$
///
/// Returns exact `0.0` whenever `freq_hz <= 0.0` or `peak_to_peak_amp_m <= 0.0`.
pub fn lighthill_thrust(
    added_mass_per_m: f64,
    freq_hz: f64,
    peak_to_peak_amp_m: f64,
    wavelength_m: f64,
    speed_m_s: f64,
) -> f64 {
    if !added_mass_per_m.is_finite()
        || !freq_hz.is_finite()
        || !peak_to_peak_amp_m.is_finite()
        || !wavelength_m.is_finite()
        || !speed_m_s.is_finite()
        || added_mass_per_m <= 0.0
        || freq_hz <= 0.0
        || peak_to_peak_amp_m <= 0.0
        || wavelength_m <= 0.0
    {
        return 0.0;
    }
    let w_tail = PI * freq_hz * peak_to_peak_amp_m; // omega * a_tail = 2*pi*f * (A/2)
    let wave_speed = freq_hz * wavelength_m;
    let slip = speed_m_s / wave_speed;
    0.25 * added_mass_per_m * w_tail * w_tail * (1.0 - slip * slip)
}

/// Lighthill's (1960) total mean hydrodynamic power expended by the tail in watts.
///
/// At steady cruise ($U > 0$), $\bar{P} = \frac{1}{2} m_a U (\pi f A)^2 (1 - U/c)$
/// so the Froude propulsive efficiency is $\eta = \bar{T} U / \bar{P} = \frac{1}{2}(1 + U/c)$.
/// Near rest ($U < 0.5 c$), an effective wake convection speed $0.5 c$ keeps power
/// physically positive while accelerating water from rest.
pub fn lighthill_power(
    added_mass_per_m: f64,
    freq_hz: f64,
    peak_to_peak_amp_m: f64,
    wavelength_m: f64,
    speed_m_s: f64,
) -> f64 {
    if !added_mass_per_m.is_finite()
        || !freq_hz.is_finite()
        || !peak_to_peak_amp_m.is_finite()
        || !wavelength_m.is_finite()
        || !speed_m_s.is_finite()
        || added_mass_per_m <= 0.0
        || freq_hz <= 0.0
        || peak_to_peak_amp_m <= 0.0
        || wavelength_m <= 0.0
    {
        return 0.0;
    }
    let w_tail = PI * freq_hz * peak_to_peak_amp_m;
    let wave_speed = freq_hz * wavelength_m;
    let u_pos = if speed_m_s > 0.0 { speed_m_s } else { 0.0 };
    let u_conv = if u_pos > 0.5 * wave_speed {
        u_pos
    } else {
        0.5 * wave_speed
    };
    let factor = clamp_f64(1.0 - u_pos / wave_speed, 0.0, 1.0);
    0.5 * added_mass_per_m * u_conv * w_tail * w_tail * factor
}

/// Quadratic active hydrodynamic body drag $D = \frac{1}{2} \rho_w S_w C_d U^2$ in newtons.
pub fn hydrodynamic_drag(
    water_density: f64,
    wetted_area_m2: f64,
    drag_coeff: f64,
    speed_m_s: f64,
) -> f64 {
    if !water_density.is_finite()
        || !wetted_area_m2.is_finite()
        || !drag_coeff.is_finite()
        || !speed_m_s.is_finite()
        || water_density <= 0.0
        || wetted_area_m2 <= 0.0
        || drag_coeff <= 0.0
        || speed_m_s <= 0.0
    {
        return 0.0;
    }
    0.5 * water_density * wetted_area_m2 * drag_coeff * speed_m_s * speed_m_s
}

pub(crate) fn compute_midline(
    plan: &SwimmerPlan,
    peak_to_peak_amp_m: f64,
    phase_rad: f64,
) -> [Vec2; MIDLINE_POINTS] {
    let mut pts = [Vec2::ZERO; MIDLINE_POINTS];
    let k = TAU / plan.wavelength_m();
    let half_amp = 0.5 * peak_to_peak_amp_m;
    let denom = (MIDLINE_POINTS - 1) as f64;
    for (i, pt) in pts.iter_mut().enumerate() {
        let xi = (i as f64) / denom;
        let x = xi * plan.length_m;
        let y = half_amp * plan.envelope(xi) * sin(k * x - phase_rad);
        *pt = Vec2::new(x, y);
    }
    pts
}

pub(crate) fn wrap_tau(angle: f64) -> f64 {
    let cycles = (angle / TAU) as i64 as f64;
    let mut r = angle - cycles * TAU;
    if r < 0.0 {
        r += TAU;
    }
    r
}
