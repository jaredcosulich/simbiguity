//! The physics of a tungsten filament: why a real bulb is not a resistor.
//!
//! An ideal bulb (`Component::Bulb`) has one resistance, `R = V² / P`, at
//! every voltage. A real tungsten filament does not: its resistance climbs
//! as it heats, from about a fifteenth of its working value at room
//! temperature to the full value when it glows white. Three consequences a
//! learner can measure:
//!
//! 1. **Switch-on surge.** A cold filament has a small resistance, so the
//!    first instant after switching on draws many times the normal current.
//!    It falls back as the filament heats, in a tenth of a second or so.
//! 2. **Half voltage is not quarter power.** Halve the voltage and the
//!    filament runs cooler, so its resistance falls too; it draws about a
//!    third of its rated power, not a quarter.
//! 3. **Colour.** A filament is a hot body glowing by its temperature: about
//!    2800 K (yellow-white) at rated voltage, a dull orange-red when dim.
//!
//! ## The model
//!
//! - **Resistance from temperature:** `R(T) = R_hot · (T / T_hot)^1.2`, the
//!   standard empirical power law for tungsten, with `R_hot = V_rated² /
//!   P_rated` and `T_hot = 2800 K` at rated voltage.
//! - **Heat out by radiation:** `P_rad(T) = k · (T⁴ − T₀⁴)` (Stefan–Boltzmann,
//!   with the filament area and emissivity folded into `k`), calibrated so
//!   the filament radiates exactly its rated power at `T_hot`.
//! - **Steady state:** the filament settles where electrical power in equals
//!   radiated power out, `V² / R(T) = P_rad(T)`.
//! - **Warming up:** the filament stores heat, `C · dT/dt = V²/R(T) − P_rad(T)`,
//!   with the heat capacity `C` chosen so the time constant at the working
//!   temperature is [`THERMAL_TIME_CONSTANT`].
//!
//! Every root here is found by bisection on a function that only ever rises
//! with temperature, so there is exactly one answer and the same inputs
//! always give bit-identical results.

use simbiguity_math::float;

use crate::component::BLOW_RATIO;
pub use crate::filament_light::{
    light, lumens, tungsten_efficacy, tungsten_emissivity, FilamentLight, ROOM_KELVIN,
    TUNGSTEN_EMISSIVITY,
};

/// Room temperature, in kelvin (20 °C). A switched-off filament sits here.
pub const AMBIENT_KELVIN: f64 = 293.0;

/// Filament temperature at rated voltage, in kelvin: a typical small
/// incandescent bulb glows at about 2800 K.
pub const HOT_KELVIN: f64 = 2800.0;

/// Exponent of the resistance–temperature law `R ∝ T^1.2` for tungsten.
/// With it, a filament's cold resistance is `(293 / 2800)^1.2 ≈ 1/15` of its
/// hot resistance.
pub const RESISTANCE_EXPONENT: f64 = 1.2;

/// How quickly a small filament heats and cools near its working
/// temperature, in seconds. After one time constant a disturbance has
/// shrunk to about 37 % (1/e) of its size.
pub const THERMAL_TIME_CONSTANT: f64 = 0.1;

/// `x^p` for positive `x`, from `exp(p · ln x)` (the engine has no `powf`).
fn pow(x: f64, p: f64) -> f64 {
    float::exp(p * float::ln(x))
}

/// `T⁴ − T₀⁴`, the temperature term of Stefan–Boltzmann radiation.
fn fourth_power_excess(kelvin: f64) -> f64 {
    let t2 = kelvin * kelvin;
    let a2 = AMBIENT_KELVIN * AMBIENT_KELVIN;
    t2 * t2 - a2 * a2
}

/// The radiation constant `k` in `P_rad = k · (T⁴ − T₀⁴)`, in watts per
/// kelvin⁴, chosen so the filament radiates `rated_power` at [`HOT_KELVIN`].
fn radiation_constant(rated_power: f64) -> f64 {
    rated_power / fourth_power_excess(HOT_KELVIN)
}

/// The filament's resistance at `kelvin`, in ohms:
/// `R(T) = R_hot · (T / T_hot)^1.2` with `R_hot = V_rated² / P_rated`.
pub fn resistance(rated_voltage: f64, rated_power: f64, kelvin: f64) -> f64 {
    let r_hot = rated_voltage * rated_voltage / rated_power;
    r_hot * pow(kelvin / HOT_KELVIN, RESISTANCE_EXPONENT)
}

/// Power the filament radiates (and conducts away) at `kelvin`, in watts.
/// Exactly `rated_power` at [`HOT_KELVIN`]; zero at room temperature.
pub fn radiated_power(rated_power: f64, kelvin: f64) -> f64 {
    radiation_constant(rated_power) * fourth_power_excess(kelvin)
}

/// The filament temperature in kelvin that radiates `power` watts for a
/// filament rated `rated_power` at [`HOT_KELVIN`]: the inverse of
/// [`radiated_power`]. Non-positive power gives [`AMBIENT_KELVIN`].
pub fn kelvin_for_power(rated_power: f64, power: f64) -> f64 {
    if !(rated_power.is_finite() && rated_power > 0.0 && power.is_finite() && power > 0.0) {
        return AMBIENT_KELVIN;
    }
    let a2 = AMBIENT_KELVIN * AMBIENT_KELVIN;
    let t4 = power / radiation_constant(rated_power) + a2 * a2;
    float::sqrt(float::sqrt(t4))
}

/// The filament's heat capacity, in joules per kelvin, set so that near
/// [`HOT_KELVIN`] it warms and cools with time constant
/// [`THERMAL_TIME_CONSTANT`]: `C = τ · dP_rad/dT = τ · 4 k T_hot³`.
pub fn heat_capacity(rated_power: f64) -> f64 {
    let t3 = HOT_KELVIN * HOT_KELVIN * HOT_KELVIN;
    THERMAL_TIME_CONSTANT * 4.0 * radiation_constant(rated_power) * t3
}

/// The temperature above which the filament burns out: where it would
/// radiate [`BLOW_RATIO`] times its rated power (about 3330 K, still below
/// tungsten's 3695 K melting point, as evaporation thins a filament first).
pub fn blow_kelvin(rated_power: f64) -> f64 {
    kelvin_for_power(rated_power, BLOW_RATIO * rated_power)
}

/// The single root of an increasing function `f` between `lo` (where
/// `f < 0`) and `hi` (where `f ≥ 0`), by bisection to the last bit.
fn bisect(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if f(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

/// A temperature at or above which `f` (increasing) is non-negative:
/// doubles from `start` until it is.
fn upper_bracket(f: &impl Fn(f64) -> f64, start: f64) -> f64 {
    let mut hi = start;
    for _ in 0..64 {
        if f(hi) >= 0.0 {
            break;
        }
        hi *= 2.0;
    }
    hi
}

/// The temperature a filament settles at with `volts` across it, in kelvin:
/// the root of `P_rad(T) = V² / R(T)`. At rated voltage this is
/// [`HOT_KELVIN`]; with no voltage it is [`AMBIENT_KELVIN`].
pub fn steady_kelvin(rated_voltage: f64, rated_power: f64, volts: f64) -> f64 {
    let v2 = volts * volts;
    if v2 == 0.0 {
        return AMBIENT_KELVIN;
    }
    let f =
        |t: f64| radiated_power(rated_power, t) - v2 / resistance(rated_voltage, rated_power, t);
    let hi = upper_bracket(&f, HOT_KELVIN);
    bisect(f, 0.5 * AMBIENT_KELVIN, hi)
}

/// The filament's temperature `dt` seconds after it was at `kelvin`, with
/// `volts` held across it. Solves the heat balance implicitly (backward
/// Euler), `C · (T − T_prev) / dt = V² / R(T) − P_rad(T)`, which is stable
/// for any step: as `dt` grows the answer approaches [`steady_kelvin`].
pub fn step_kelvin(rated_voltage: f64, rated_power: f64, volts: f64, kelvin: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        return kelvin;
    }
    let c_over_dt = heat_capacity(rated_power) / dt;
    let v2 = volts * volts;
    let f = |t: f64| {
        c_over_dt * (t - kelvin) + radiated_power(rated_power, t)
            - v2 / resistance(rated_voltage, rated_power, t)
    };
    let lo = 0.5 * kelvin.min(AMBIENT_KELVIN);
    let hi = upper_bracket(&f, kelvin.max(HOT_KELVIN));
    bisect(f, lo, hi)
}

/// The steady-state current through the filament with `volts` across it and
/// its slope `dI/dV`, for Newton–Raphson: `(I, g)`.
///
/// `I = V / R(T)` where `T` is [`steady_kelvin`]. Differentiating the heat
/// balance `P_rad(T) · R(T) = V²` gives `dT/dV = 2V / (P_rad′ R + P_rad R′)`,
/// and then `g = 1/R − (V / R²) · R′ · dT/dV`, with `R′ = 1.2 R / T`.
pub fn steady_current_and_slope(rated_voltage: f64, rated_power: f64, volts: f64) -> (f64, f64) {
    let t = steady_kelvin(rated_voltage, rated_power, volts);
    let r = resistance(rated_voltage, rated_power, t);
    let k = radiation_constant(rated_power);
    let p_rad = radiated_power(rated_power, t);
    let dr_dt = RESISTANCE_EXPONENT * r / t;
    let dprad_dt = 4.0 * k * t * t * t;
    let dt_dv = 2.0 * volts / (dprad_dt * r + p_rad * dr_dt);
    let g = 1.0 / r - (volts / (r * r)) * dr_dt * dt_dv;
    (volts / r, g)
}

/// The filament's temperature after a solve with `volts` across it: where it
/// settles for a DC solve (`dt = None`), or where it is `dt` seconds on from
/// `kelvin` for a time step. A `blown` filament is broken and cold, so it
/// sits at [`AMBIENT_KELVIN`] whatever the voltage.
pub fn kelvin_after(
    rated_voltage: f64,
    rated_power: f64,
    volts: f64,
    kelvin: f64,
    blown: bool,
    dt: Option<f64>,
) -> f64 {
    if blown {
        return AMBIENT_KELVIN;
    }
    match dt {
        None => steady_kelvin(rated_voltage, rated_power, volts),
        Some(dt) => step_kelvin(rated_voltage, rated_power, volts, kelvin, dt),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At room temperature the resistance law gives the cold resistance:
    /// `R_hot · (293 / 2800)^1.2`, which is about a fifteenth of the hot
    /// value. For a 12 V, 6 W bulb (`R_hot = 24 Ω`) that is about 1.6 Ω.
    #[test]
    fn cold_resistance_is_about_a_fifteenth() {
        let hot = resistance(12.0, 6.0, HOT_KELVIN);
        let cold = resistance(12.0, 6.0, AMBIENT_KELVIN);
        assert!((hot - 24.0).abs() < 1e-9, "hot = {hot}");
        assert!((hot / cold - 15.0).abs() < 0.1, "ratio = {}", hot / cold);
    }

    /// The radiation law is calibrated so a filament at its working
    /// temperature radiates exactly its rated power, and nothing at room
    /// temperature.
    #[test]
    fn radiation_matches_the_rating() {
        assert!((radiated_power(60.0, HOT_KELVIN) - 60.0).abs() < 1e-9);
        assert_eq!(radiated_power(60.0, AMBIENT_KELVIN), 0.0);
    }

    /// At rated voltage the filament settles at exactly its working
    /// temperature; with no voltage it stays at room temperature.
    #[test]
    fn steady_temperature_at_rated_and_zero_volts() {
        let t = steady_kelvin(120.0, 60.0, 120.0);
        assert!((t - HOT_KELVIN).abs() < 1e-6, "t = {t}");
        assert_eq!(steady_kelvin(120.0, 60.0, 0.0), AMBIENT_KELVIN);
    }

    /// The slope `dI/dV` from the formula matches a numerical derivative,
    /// so Newton–Raphson gets the right tangent.
    #[test]
    fn slope_matches_a_finite_difference() {
        let h = 1e-4;
        let (_, g) = steady_current_and_slope(12.0, 6.0, 6.0);
        let (ip, _) = steady_current_and_slope(12.0, 6.0, 6.0 + h);
        let (im, _) = steady_current_and_slope(12.0, 6.0, 6.0 - h);
        let numeric = (ip - im) / (2.0 * h);
        assert!(
            (g - numeric).abs() < 1e-6 * numeric.abs(),
            "{g} vs {numeric}"
        );
    }

    /// A very long time step lands on the steady temperature: the implicit
    /// heat balance is stable however large the step.
    #[test]
    fn long_step_reaches_steady_state() {
        let t = step_kelvin(12.0, 6.0, 12.0, AMBIENT_KELVIN, 1e6);
        assert!((t - HOT_KELVIN).abs() < 1.0, "t = {t}");
    }

    /// The burn-out temperature is where the filament would radiate twice
    /// its rated power: about 3330 K.
    #[test]
    fn blow_temperature_is_twice_rated_power() {
        let t = blow_kelvin(6.0);
        assert!((radiated_power(6.0, t) - 12.0).abs() < 1e-9);
        assert!((t - 3330.0).abs() < 5.0, "t = {t}");
    }

    /// The heat capacity sets a 0.1 s time constant at working temperature:
    /// `C / (dP_rad/dT) = 0.1 s`, checked against a numerical derivative.
    /// For a 60 W bulb `C = 0.1 · 4 · 60 · 2800³ / (2800⁴ − 293⁴) ≈ 8.57 mJ/K`.
    #[test]
    fn heat_capacity_gives_the_time_constant() {
        let c = heat_capacity(60.0);
        assert!((c - 0.008_572_5).abs() < 1e-6, "c = {c}");
        let h = 1e-3;
        let slope = (radiated_power(60.0, HOT_KELVIN + h) - radiated_power(60.0, HOT_KELVIN - h))
            / (2.0 * h);
        let tau = c / slope;
        assert!((tau - THERMAL_TIME_CONSTANT).abs() < 1e-6, "tau = {tau}");
    }

    /// A DC solve (no time step) puts the filament at its steady
    /// temperature whatever it was before: 120 V on a 120 V bulb is 2800 K.
    #[test]
    fn kelvin_after_dc_is_the_steady_temperature() {
        let t = kelvin_after(120.0, 60.0, 120.0, AMBIENT_KELVIN, false, None);
        assert_eq!(t, steady_kelvin(120.0, 60.0, 120.0));
        assert!((t - HOT_KELVIN).abs() < 1e-6, "t = {t}");
    }

    /// A time step moves the filament part of the way from its stored
    /// temperature: one millisecond after switch-on (a hundredth of its
    /// 0.1 s time constant) it has warmed, but is far from 2800 K.
    #[test]
    fn kelvin_after_a_step_follows_the_heat_balance() {
        let t = kelvin_after(120.0, 60.0, 120.0, AMBIENT_KELVIN, false, Some(0.001));
        assert_eq!(t, step_kelvin(120.0, 60.0, 120.0, AMBIENT_KELVIN, 0.001));
        assert!(t > AMBIENT_KELVIN && t < 0.5 * HOT_KELVIN, "t = {t}");
    }

    /// A blown filament is cold, in a DC solve and a time step alike, even
    /// with full voltage across the gap where it broke.
    #[test]
    fn kelvin_after_blown_is_ambient() {
        assert_eq!(
            kelvin_after(120.0, 60.0, 120.0, 2800.0, true, None),
            AMBIENT_KELVIN
        );
        assert_eq!(
            kelvin_after(120.0, 60.0, 120.0, 2800.0, true, Some(0.01)),
            AMBIENT_KELVIN
        );
    }

    /// With no voltage, a DC solve leaves the filament at room temperature,
    /// while a time step lets a hot one cool only partway (heat takes time
    /// to leave).
    #[test]
    fn kelvin_after_zero_volts() {
        assert_eq!(
            kelvin_after(12.0, 6.0, 0.0, 2800.0, false, None),
            AMBIENT_KELVIN
        );
        let t = kelvin_after(12.0, 6.0, 0.0, 2800.0, false, Some(0.001));
        assert!(t < 2800.0 && t > 2000.0, "t = {t}");
    }

    /// `kelvin_for_power` is the exact inverse of `radiated_power`: rated
    /// power maps back to `HOT_KELVIN`, fractional power round-trips, and
    /// non-positive or non-finite inputs fall back to `AMBIENT_KELVIN`.
    #[test]
    fn kelvin_for_power_inverts_radiated_power() {
        assert!((kelvin_for_power(60.0, 60.0) - HOT_KELVIN).abs() < 1e-9);
        let mid_p = radiated_power(6.0, 2000.0);
        assert!((kelvin_for_power(6.0, mid_p) - 2000.0).abs() < 1e-9);
        assert_eq!(kelvin_for_power(6.0, 0.0), AMBIENT_KELVIN);
        assert_eq!(kelvin_for_power(6.0, -1.0), AMBIENT_KELVIN);
        assert_eq!(kelvin_for_power(0.0, 6.0), AMBIENT_KELVIN);
        assert_eq!(kelvin_for_power(6.0, f64::NAN), AMBIENT_KELVIN);
    }
}
