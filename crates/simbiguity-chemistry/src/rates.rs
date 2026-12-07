//! Rate laws: how fast a change goes, as plain functions.
//!
//! Every reaction here is **first order**: in each moment a fixed share of
//! what is left changes. If the share per second is `k` (the *rate
//! constant*, in 1/s), then after time `t` the unchanged fraction is
//!
//! ```text
//! remaining = e^(−k·t)        progress = 1 − e^(−k·t)
//! ```
//!
//! and the time for half of it to go, the **half-life**, is `t½ = ln 2 / k`.
//! Radium decays like this; so, to a good approximation, do the slow
//! browning and fading reactions in an old house.
//!
//! What changes between reactions is what sets `k`:
//!
//! - **A fixed rate**, given directly or as a half-life ([`RateLaw::FirstOrder`]).
//! - **Temperature**, by the Arrhenius equation `k = A·e^(−Eₐ/RT)`
//!   ([`RateLaw::Arrhenius`]): molecules need a minimum energy `Eₐ` to react,
//!   and the share of them with that much energy grows steeply with
//!   temperature. Ten degrees can double a rate.
//! - **Light**, by the dose received ([`RateLaw::LightDose`]): each photon
//!   absorbed has a chance of breaking a dye molecule, so fading depends on
//!   illuminance × time, the *dose* in lux·hours. 100 lux for 10 hours fades
//!   a dye as much as 1000 lux for 1 hour. That is the reciprocity law of
//!   Bunsen and Roscoe.
//!
//! ## Units
//!
//! Time in seconds, temperature in kelvin, energy in joules per mole,
//! illuminance in lux, light dose in lux·hours.

use core::f64::consts::LN_2;

use simbiguity_math::float::{exp, ln};

/// The molar gas constant `R`, J/(mol·K) (exact in the 2019 SI:
/// Avogadro's constant times Boltzmann's).
pub const GAS_CONSTANT: f64 = 8.314_462_618;

/// Seconds in an hour.
pub const SECONDS_PER_HOUR: f64 = 3600.0;

/// Seconds in a day.
pub const SECONDS_PER_DAY: f64 = 86_400.0;

/// Seconds in a Julian year of 365.25 days, the year half-lives are quoted
/// in.
pub const SECONDS_PER_YEAR: f64 = 365.25 * SECONDS_PER_DAY;

/// 0 °C in kelvin.
pub const ZERO_CELSIUS: f64 = 273.15;

/// Converts °C to kelvin.
pub fn celsius_to_kelvin(celsius: f64) -> f64 {
    celsius + ZERO_CELSIUS
}

/// Converts kelvin to °C.
pub fn kelvin_to_celsius(kelvin: f64) -> f64 {
    kelvin - ZERO_CELSIUS
}

/// The rate constant, 1/s, of a reaction with half-life `half_life` seconds:
/// `k = ln 2 / t½`.
pub fn rate_from_half_life(half_life: f64) -> f64 {
    LN_2 / half_life
}

/// The half-life, s, of a first-order reaction with rate constant `rate`
/// (1/s): `t½ = ln 2 / k`.
pub fn half_life(rate: f64) -> f64 {
    LN_2 / rate
}

/// The fraction left unchanged after `seconds` at constant rate `rate`:
/// `e^(−k·t)`.
pub fn remaining_after(rate: f64, seconds: f64) -> f64 {
    exp(-rate * seconds)
}

/// The Arrhenius rate constant `k = A·e^(−Eₐ/RT)`, in the units of the
/// prefactor `prefactor` (here 1/s), for activation energy
/// `activation_energy` J/mol at `kelvin`.
pub fn arrhenius_rate(prefactor: f64, activation_energy: f64, kelvin: f64) -> f64 {
    prefactor * exp(-activation_energy / (GAS_CONSTANT * kelvin))
}

/// How many times faster a reaction with activation energy
/// `activation_energy` J/mol runs at `hot` than at `cold` (both K):
/// `k(hot)/k(cold) = e^((Eₐ/R)·(1/cold − 1/hot))`. The prefactor cancels.
///
/// The old rule of thumb "ten degrees doubles the rate" is this ratio for
/// Eₐ ≈ 50 kJ/mol near room temperature: 20 → 30 °C gives 1.97.
pub fn arrhenius_ratio(activation_energy: f64, cold: f64, hot: f64) -> f64 {
    exp(activation_energy / GAS_CONSTANT * (1.0 / cold - 1.0 / hot))
}

/// The rate constant, 1/s, that takes a fresh reaction to `progress`
/// (0 < progress < 1) in `seconds`: `k = −ln(1 − progress) / t`.
pub fn rate_to_reach(progress: f64, seconds: f64) -> f64 {
    -ln(1.0 - progress) / seconds
}

/// The Arrhenius prefactor `A`, 1/s, that gives rate `rate` (1/s) at
/// `kelvin` for activation energy `activation_energy` J/mol:
/// `A = k·e^(Eₐ/RT)`. This is how a reaction is *fitted* to one observation
/// ("readable after 30 s at 180 °C") once its activation energy is known.
pub fn arrhenius_prefactor(rate: f64, activation_energy: f64, kelvin: f64) -> f64 {
    rate * exp(activation_energy / (GAS_CONSTANT * kelvin))
}

/// The rate constant, 1/s, of a light-driven change with dose constant
/// `dose_constant` lux·hours (the dose that leaves `1/e` unchanged) under
/// `lux`: `k = E / (H_e · 3600)`.
pub fn light_rate(dose_constant: f64, lux: f64) -> f64 {
    lux / (dose_constant * SECONDS_PER_HOUR)
}

/// The dose constant, lux·hours, of a light-driven change that reaches
/// `progress` after a dose of `dose` lux·hours: `H_e = H / −ln(1 − progress)`.
pub fn dose_constant_for(progress: f64, dose: f64) -> f64 {
    dose / -ln(1.0 - progress)
}

/// The light dose, lux·hours, received under `lux` for `seconds`:
/// `H = E·t`. Dose, not brightness or time alone, is what fades a colour.
pub fn light_dose(lux: f64, seconds: f64) -> f64 {
    lux * seconds / SECONDS_PER_HOUR
}

/// Progress after one step: from `progress`, at constant rate `rate` (1/s)
/// for `seconds`, `1 − (1 − progress)·e^(−k·t)`.
///
/// This is the exact answer for a rate that is constant over the step, not
/// an approximation, so a long step is as accurate as many short ones
/// (only the *rate* is sampled once per step). The result is clamped to
/// 0..=1, so progress never runs backwards or past complete.
pub fn advance_progress(progress: f64, rate: f64, seconds: f64) -> f64 {
    let left = (1.0 - progress) * exp(-rate * seconds);
    (1.0 - left).clamp(0.0, 1.0)
}

/// Seconds at constant rate `rate` (1/s) to go from progress `from` to
/// progress `to`: `ln((1 − from)/(1 − to)) / k`. Infinite if the rate is zero
/// or `to` is complete.
pub fn time_between(rate: f64, from: f64, to: f64) -> f64 {
    ln((1.0 - from) / (1.0 - to)) / rate
}

/// The surroundings a reaction sees, which set its rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conditions {
    /// Temperature, K.
    pub kelvin: f64,
    /// Illuminance falling on it, lux.
    pub lux: f64,
}

impl Default for Conditions {
    /// A dark room at 20 °C.
    fn default() -> Self {
        Conditions {
            kelvin: celsius_to_kelvin(20.0),
            lux: 0.0,
        }
    }
}

/// What sets a reaction's rate constant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateLaw {
    /// A fixed rate, 1/s, whatever the conditions (radioactive decay).
    FirstOrder {
        /// Rate constant `k`, 1/s.
        rate: f64,
    },
    /// The Arrhenius equation `k = A·e^(−Eₐ/RT)`: set by temperature.
    Arrhenius {
        /// Prefactor `A`, 1/s.
        prefactor: f64,
        /// Activation energy `Eₐ`, J/mol.
        activation_energy: f64,
    },
    /// Light-driven, with reciprocity: set by illuminance,
    /// `k = E / (H_e · 3600)`.
    LightDose {
        /// Dose constant `H_e`, lux·hours: the dose after which `1/e` (37 %)
        /// is left unchanged.
        dose_constant: f64,
    },
}

impl RateLaw {
    /// A fixed-rate law from a half-life in seconds.
    pub fn from_half_life(half_life: f64) -> RateLaw {
        RateLaw::FirstOrder {
            rate: rate_from_half_life(half_life),
        }
    }

    /// The rate constant, 1/s, under `conditions`.
    pub fn rate(&self, conditions: Conditions) -> f64 {
        match *self {
            RateLaw::FirstOrder { rate } => rate,
            RateLaw::Arrhenius {
                prefactor,
                activation_energy,
            } => arrhenius_rate(prefactor, activation_energy, conditions.kelvin),
            RateLaw::LightDose { dose_constant } => light_rate(dose_constant, conditions.lux),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule of thumb "ten degrees doubles the rate", worked by hand:
    /// Eₐ/R = 50 000 / 8.3145 = 6013.6 K, and 1/293.15 − 1/303.15 =
    /// 1.1253e-4 /K, so the ratio is e^0.6767 = 1.967. Close to two, not
    /// exactly two: the rule only holds for Eₐ near 50 kJ/mol.
    #[test]
    fn arrhenius_ten_degrees_nearly_doubles_the_rate() {
        let ratio = arrhenius_ratio(50_000.0, celsius_to_kelvin(20.0), celsius_to_kelvin(30.0));
        assert!((ratio - 1.967).abs() < 0.005, "ratio {ratio}");
    }

    /// The ratio from `arrhenius_ratio` matches dividing two full Arrhenius
    /// rates: the prefactor A cancels, so it can be anything.
    #[test]
    fn arrhenius_ratio_matches_two_rates() {
        let (cold, hot) = (celsius_to_kelvin(20.0), celsius_to_kelvin(80.0));
        let direct = arrhenius_rate(3.0e9, 80_000.0, hot) / arrhenius_rate(3.0e9, 80_000.0, cold);
        let ratio = arrhenius_ratio(80_000.0, cold, hot);
        assert!((direct / ratio - 1.0).abs() < 1e-12);
    }

    /// Fitting a prefactor to one observation and evaluating the law there
    /// gives back the observed rate: `A = k·e^(Eₐ/RT)` undoes `k = A·e^(−Eₐ/RT)`.
    #[test]
    fn arrhenius_prefactor_round_trips() {
        let kelvin = celsius_to_kelvin(180.0);
        let k = rate_to_reach(0.5, 30.0);
        let a = arrhenius_prefactor(k, 100_000.0, kelvin);
        assert!((arrhenius_rate(a, 100_000.0, kelvin) / k - 1.0).abs() < 1e-12);
    }

    /// Reciprocity (Bunsen–Roscoe): 100 lux for 10 hours and 1000 lux for
    /// 1 hour are both a dose of 1000 lux·hours, so they fade a colour by
    /// the same amount.
    #[test]
    fn same_light_dose_same_fading() {
        let dose_constant = 1.0e5;
        let dim = advance_progress(
            0.0,
            light_rate(dose_constant, 100.0),
            10.0 * SECONDS_PER_HOUR,
        );
        let bright = advance_progress(0.0, light_rate(dose_constant, 1000.0), SECONDS_PER_HOUR);
        assert!((dim - bright).abs() < 1e-12, "{dim} vs {bright}");
    }

    /// The dose is illuminance × hours: 1000 lux for two hours (7200 s) is
    /// 2000 lux·hours, and darkness gives no dose however long.
    #[test]
    fn light_dose_is_lux_times_hours() {
        assert_eq!(light_dose(1000.0, 7200.0), 2000.0);
        assert_eq!(light_dose(0.0, 1.0e9), 0.0);
    }

    /// After the dose constant H_e, 1/e (36.8 %) is left: that is what the
    /// constant means. And a dose constant fitted to reach 10 % at a dose
    /// reaches exactly 10 % at that dose.
    #[test]
    fn dose_constant_means_one_over_e_left() {
        let h = 5.0e5;
        let p = advance_progress(0.0, light_rate(h, 1000.0), h / 1000.0 * SECONDS_PER_HOUR);
        assert!((1.0 - p - (-1.0f64).exp()).abs() < 1e-12);
        let fitted = dose_constant_for(0.1, 1.0e6);
        let q = advance_progress(0.0, light_rate(fitted, 1000.0), 1000.0 * SECONDS_PER_HOUR);
        assert!((q - 0.1).abs() < 1e-12);
    }

    /// Half-life and rate constant are two views of one number: k = ln 2 / t½
    /// and back, and after one half-life half is left.
    #[test]
    fn half_life_and_rate_are_inverse() {
        let k = rate_from_half_life(100.0);
        assert!((half_life(k) - 100.0).abs() < 1e-12);
        assert!((remaining_after(k, 100.0) - 0.5).abs() < 1e-12);
    }

    /// One long step lands exactly where many short steps do, because the
    /// update is the exact solution for a steady rate, not an estimate.
    #[test]
    fn one_long_step_equals_many_short_ones() {
        let k = 0.01;
        let mut p = 0.0;
        for _ in 0..100 {
            p = advance_progress(p, k, 1.0);
        }
        assert!((p - advance_progress(0.0, k, 100.0)).abs() < 1e-12);
    }

    /// Progress is clamped: a negative rate cannot run it backwards past
    /// zero, and a huge rate stops at complete.
    #[test]
    fn advance_progress_stays_between_zero_and_one() {
        assert_eq!(advance_progress(0.0, -5.0, 10.0), 0.0);
        assert_eq!(advance_progress(0.3, 1.0e6, 10.0), 1.0);
    }

    /// The time to go from 10 % to 50 % at a steady rate, then stepping
    /// that long from 10 %, arrives at 50 %; with no rate it never arrives.
    #[test]
    fn time_between_inverts_advance() {
        let k = 0.02;
        let t = time_between(k, 0.1, 0.5);
        assert!((advance_progress(0.1, k, t) - 0.5).abs() < 1e-12);
        assert!(time_between(0.0, 0.1, 0.5).is_infinite());
    }

    /// Each law reads only the condition it depends on: decay ignores heat
    /// and light, Arrhenius only temperature, light-dose only illuminance.
    #[test]
    fn rate_law_reads_its_own_condition() {
        let hot_dark = Conditions {
            kelvin: 500.0,
            lux: 0.0,
        };
        let cold_lit = Conditions {
            kelvin: 250.0,
            lux: 1000.0,
        };
        let decay = RateLaw::from_half_life(10.0);
        assert_eq!(decay.rate(hot_dark), decay.rate(cold_lit));
        let heat = RateLaw::Arrhenius {
            prefactor: 1.0e10,
            activation_energy: 80_000.0,
        };
        assert!(heat.rate(hot_dark) > heat.rate(cold_lit));
        let light = RateLaw::LightDose {
            dose_constant: 1.0e6,
        };
        assert_eq!(light.rate(hot_dark), 0.0);
        assert!(light.rate(cold_lit) > 0.0);
    }

    /// 0 °C is 273.15 K, and converting there and back changes nothing.
    #[test]
    fn celsius_and_kelvin_convert() {
        assert_eq!(celsius_to_kelvin(0.0), 273.15);
        assert!((kelvin_to_celsius(celsius_to_kelvin(37.0)) - 37.0).abs() < 1e-12);
    }
}
