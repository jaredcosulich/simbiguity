//! Visible light from a hot tungsten filament: lumens, efficacy and spectrum.
//!
//! A real tungsten filament is not a grey body: its spectral emissivity is
//! around 0.45 across the visible range and falls steadily into the infrared,
//! so a bare tungsten filament in vacuum radiates a slightly higher fraction
//! of its power as visible light than an ideal black body at the same
//! temperature.
//!
//! ## Simplifications
//!
//! - **Bare filament in vacuum:** infrared absorption by the glass envelope
//!   and heat lost through the lead wires or fill gas are ignored.
//! - **Fixed emissivity curve:** tungsten's spectral emissivity depends
//!   weakly on temperature; here it is held at its ~2600–2800 K curve across
//!   the model's valid range (1000–3400 K).
//!
//! ## References
//!
//! - J. C. de Vos, "A new determination of the emissivity of tungsten
//!   ribbon", *Physica* 20, 690–714 (1954), Table I (2600–2800 K).
//! - R. D. Larrabee, "Spectral emissivity of tungsten", *Journal of the
//!   Optical Society of America* 49(6), 619–625 (1959), Table II (visible
//!   range, 310–800 nm).

use simbiguity_colour::blackbody::{blackbody_rgb, planck_relative};
use simbiguity_colour::photometry::{bands_of, luminous_efficacy};
use simbiguity_colour::{Bands, BANDS};

use crate::filament::radiated_power;

/// Room temperature (20 °C) in kelvin. At or below this temperature a
/// filament emits no visible light.
pub const ROOM_KELVIN: f64 = 293.15;

/// Normal spectral emissivity `ε(λ)` of tungsten as `(wavelength_nm, ε)`
/// pairs, held at its incandescent (~2600–2800 K) curve.
///
/// Sources:
/// - 300–800 nm: R. D. Larrabee, *JOSA* 49, 619 (1959), Table II, and
///   J. C. de Vos, *Physica* 20, 690 (1954), Table I (~0.47 at 400 nm falling
///   to ~0.40 at 800 nm).
/// - 900–2600 nm: J. C. de Vos, *Physica* 20, 690 (1954), Table I (passing
///   through tungsten's temperature-independent X-point near 1270 nm,
///   `ε ≈ 0.33`).
/// - 3000–50 000 nm: infrared tail following de Vos (1954) and the metallic
///   Hagen–Rubens `λ^(-1/2)` decay into the far infrared.
pub const TUNGSTEN_EMISSIVITY: &[(f64, f64)] = &[
    (100.0, 0.480),
    (300.0, 0.480),
    (350.0, 0.479),
    (400.0, 0.471),
    (450.0, 0.461),
    (500.0, 0.452),
    (550.0, 0.443),
    (600.0, 0.435),
    (650.0, 0.427),
    (700.0, 0.419),
    (750.0, 0.411),
    (800.0, 0.403),
    (900.0, 0.388),
    (1_000.0, 0.372),
    (1_200.0, 0.340),
    (1_270.0, 0.330),
    (1_500.0, 0.295),
    (2_000.0, 0.245),
    (2_500.0, 0.214),
    (3_000.0, 0.193),
    (4_000.0, 0.165),
    (5_000.0, 0.146),
    (7_000.0, 0.120),
    (10_000.0, 0.097),
    (15_000.0, 0.077),
    (20_000.0, 0.066),
    (30_000.0, 0.053),
    (50_000.0, 0.041),
];

/// Visible light emitted by a hot tungsten filament at one temperature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilamentLight {
    /// Luminous flux, in lumens (lm). Zero at room temperature.
    pub lumens: f64,
    /// Luminous efficacy of the radiated power, in lumens per watt (lm/W).
    pub efficacy: f64,
    /// Relative spectral power across `simbiguity-colour`'s 8 render bands,
    /// ready to pass to a spectral light.
    pub bands: Bands,
    /// Linear sRGB glow colour scaled so its brightest channel is `1.0`
    /// (`[0.0; 3]` when dark).
    pub rgb: [f64; 3],
}

impl FilamentLight {
    /// No light at all (a cold or broken filament).
    pub const DARK: FilamentLight = FilamentLight {
        lumens: 0.0,
        efficacy: 0.0,
        bands: Bands([0.0; BANDS]),
        rgb: [0.0; 3],
    };
}

/// Spectral normal emissivity of tungsten at wavelength `nm` (nanometres),
/// linearly interpolated from [`TUNGSTEN_EMISSIVITY`]. Values outside the
/// table clamp to the end entries; `NaN` returns `0.0`.
pub fn tungsten_emissivity(nm: f64) -> f64 {
    if !nm.is_finite() {
        return 0.0;
    }
    let first = TUNGSTEN_EMISSIVITY[0];
    if nm <= first.0 {
        return first.1;
    }
    let last = TUNGSTEN_EMISSIVITY[TUNGSTEN_EMISSIVITY.len() - 1];
    if nm >= last.0 {
        return last.1;
    }
    for pair in TUNGSTEN_EMISSIVITY.windows(2) {
        let (l0, e0) = pair[0];
        let (l1, e1) = pair[1];
        if nm <= l1 {
            let t = (nm - l0) / (l1 - l0);
            return e0 + t * (e1 - e0);
        }
    }
    last.1
}

/// Relative spectral radiance of a bare tungsten filament at wavelength `nm`
/// and temperature `kelvin`: tungsten's spectral emissivity times Planck's
/// law.
fn tungsten_radiance(nm: f64, kelvin: f64) -> f64 {
    tungsten_emissivity(nm) * planck_relative(nm, kelvin)
}

/// Radiated power in watts when a filament is warm enough to emit visible
/// light (`kelvin > ROOM_KELVIN` and `rated_power > 0`), or `None` when
/// cold or invalid.
fn active_radiated_watts(rated_power: f64, kelvin: f64) -> Option<f64> {
    if !(rated_power.is_finite() && rated_power > 0.0 && kelvin.is_finite() && kelvin > ROOM_KELVIN)
    {
        return None;
    }
    let watts = radiated_power(rated_power, kelvin).max(0.0);
    (watts > 0.0).then_some(watts)
}

/// Luminous efficacy of a bare tungsten filament at `kelvin`, in lumens per
/// watt of total radiated power.
///
/// Higher than a black body at the same temperature because tungsten emits
/// more strongly in the visible than in the infrared. Returns `0.0` at or
/// below room temperature ([`ROOM_KELVIN`]) or for non-finite temperatures.
pub fn tungsten_efficacy(kelvin: f64) -> f64 {
    if !(kelvin.is_finite() && kelvin > ROOM_KELVIN) {
        return 0.0;
    }
    luminous_efficacy(|nm| tungsten_radiance(nm, kelvin))
}

/// Luminous flux in lumens of a tungsten filament rated `rated_power` watts
/// at [`crate::filament::HOT_KELVIN`], currently at `kelvin`.
///
/// Multiplies [`crate::filament::radiated_power`] by [`tungsten_efficacy`],
/// giving exact `0.0` lumens at or below room temperature ([`ROOM_KELVIN`]).
pub fn lumens(rated_power: f64, kelvin: f64) -> f64 {
    let Some(watts) = active_radiated_watts(rated_power, kelvin) else {
        return 0.0;
    };
    watts * tungsten_efficacy(kelvin)
}

/// Luminous flux, efficacy, 8-band spectrum and glow colour of a tungsten
/// filament rated `rated_power` watts at `rated_voltage` volts, currently at
/// `kelvin`.
///
/// Multiplies [`crate::filament::radiated_power`] at `kelvin` by
/// [`tungsten_efficacy`], so light output stays consistent with the thermal
/// model and follows [`crate::filament::step_kelvin`] with no extra state.
/// A filament at or below room temperature ([`ROOM_KELVIN`], 293.15 K) gives
/// [`FilamentLight::DARK`] (exact `0.0` lumens).
pub fn light(rated_voltage: f64, rated_power: f64, kelvin: f64) -> FilamentLight {
    if !(rated_voltage.is_finite() && rated_voltage > 0.0) {
        return FilamentLight::DARK;
    }
    let Some(watts) = active_radiated_watts(rated_power, kelvin) else {
        return FilamentLight::DARK;
    };
    let spectral = |nm: f64| tungsten_radiance(nm, kelvin);
    let efficacy = luminous_efficacy(spectral);
    let lumens = watts * efficacy;
    let bands = bands_of(spectral);
    let rgb = blackbody_rgb(kelvin);
    FilamentLight {
        lumens,
        efficacy,
        bands,
        rgb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filament::{step_kelvin, AMBIENT_KELVIN, HOT_KELVIN};
    use simbiguity_colour::photometry::blackbody_efficacy;

    /// A dimmed filament at 2000 K gives roughly a tenth as many lumens per
    /// watt as a full-brightness filament at 2800 K: the ideal blackbody
    /// ratio matches the plan's 0.107 ±10% blackbody estimate (1.58 / 14.8),
    /// and a bare tungsten filament using de Vos (1954) emissivity sits at
    /// 0.1284 ±0.005 (higher than blackbody because tungsten's falling IR
    /// emissivity suppresses the cooler 2000 K tail even more strongly than
    /// at 2800 K).
    #[test]
    fn dim_filament_gives_a_tenth_the_light_per_watt() {
        let bb_ratio = blackbody_efficacy(2000.0) / blackbody_efficacy(2800.0);
        assert!(
            (bb_ratio - 0.107).abs() <= 0.107 * 0.10,
            "blackbody efficacy 2000 K / 2800 K = {bb_ratio} (expected 0.107 ±10%)"
        );
        let w_ratio = tungsten_efficacy(2000.0) / tungsten_efficacy(2800.0);
        assert!(
            w_ratio > bb_ratio && (w_ratio - 0.1284).abs() <= 0.005,
            "tungsten efficacy 2000 K / 2800 K = {w_ratio} (expected 0.1284 ±0.005, > {bb_ratio})"
        );
    }

    /// Tungsten's emissivity is ~0.45 in the visible and drops into the
    /// infrared, so a bare tungsten filament beats an ideal black body in
    /// lumens per watt at 2800 K.
    #[test]
    fn tungsten_beats_a_blackbody_at_the_same_temperature() {
        let ratio = tungsten_efficacy(2800.0) / blackbody_efficacy(2800.0);
        assert!(
            ratio > 1.0,
            "tungsten / blackbody efficacy at 2800 K = {ratio} (expected > 1.0)"
        );
    }

    /// A cold filament at room temperature (293.15 K or AMBIENT_KELVIN 293 K)
    /// emits exact 0.0 lumens and `FilamentLight::DARK`.
    #[test]
    fn cold_filament_gives_no_light() {
        assert_eq!(light(120.0, 60.0, ROOM_KELVIN), FilamentLight::DARK);
        assert_eq!(light(120.0, 60.0, AMBIENT_KELVIN), FilamentLight::DARK);
        assert_eq!(lumens(60.0, ROOM_KELVIN), 0.0);
        assert_eq!(lumens(60.0, AMBIENT_KELVIN), 0.0);
    }

    /// Along a thermal warm-up driven by `step_kelvin` from cold switch-on,
    /// filament lumens rise strictly monotonically at every step (indicator = 1).
    #[test]
    fn lumens_follow_the_warm_up() {
        let mut kelvin = AMBIENT_KELVIN;
        let mut prev_lm = light(120.0, 60.0, kelvin).lumens;
        assert_eq!(prev_lm, 0.0);
        let mut all_rising = true;
        for _ in 0..40 {
            kelvin = step_kelvin(120.0, 60.0, 120.0, kelvin, 0.005);
            let next_lm = light(120.0, 60.0, kelvin).lumens;
            if next_lm <= prev_lm {
                all_rising = false;
            }
            assert!(
                next_lm > prev_lm,
                "lumens did not rise at T={kelvin}: {prev_lm} -> {next_lm}"
            );
            prev_lm = next_lm;
        }
        let monotonic = i32::from(all_rising);
        assert_eq!(monotonic, 1);
        assert!(prev_lm > 500.0, "warmed 60 W bulb lumens = {prev_lm}");
    }

    /// Tungsten's spectral emissivity matches published table landmarks
    /// (~0.443 at 550 nm, 0.330 at the 1270 nm X-point, decaying into the
    /// infrared), interpolates smoothly between entries, clamps outside the
    /// table bounds, and returns 0 on NaN.
    #[test]
    fn tungsten_emissivity_interpolates_and_clamps_monotonically() {
        assert!((tungsten_emissivity(550.0) - 0.443).abs() < 1e-9);
        assert!((tungsten_emissivity(1_270.0) - 0.330).abs() < 1e-9);
        let mid = tungsten_emissivity(525.0);
        assert!((mid - 0.5 * (0.452 + 0.443)).abs() < 1e-9);
        assert!(tungsten_emissivity(500.0) > tungsten_emissivity(2_000.0));
        assert!(tungsten_emissivity(2_000.0) > tungsten_emissivity(10_000.0));
        assert_eq!(tungsten_emissivity(50.0), TUNGSTEN_EMISSIVITY[0].1);
        assert_eq!(
            tungsten_emissivity(100_000.0),
            TUNGSTEN_EMISSIVITY[TUNGSTEN_EMISSIVITY.len() - 1].1
        );
        assert_eq!(tungsten_emissivity(f64::NAN), 0.0);
    }

    /// `tungsten_efficacy` returns exact 0 at or below room temperature and
    /// for non-finite inputs.
    #[test]
    fn tungsten_efficacy_rejects_cold_and_non_finite() {
        assert_eq!(tungsten_efficacy(ROOM_KELVIN), 0.0);
        assert_eq!(tungsten_efficacy(0.0), 0.0);
        assert_eq!(tungsten_efficacy(-10.0), 0.0);
        assert_eq!(tungsten_efficacy(f64::NAN), 0.0);
        assert_eq!(tungsten_efficacy(f64::INFINITY), 0.0);
    }

    /// `light` and `lumens` agree on flux and efficacy, populate peak-1.0
    /// render bands and glow RGB, and return `DARK` / `0.0` for invalid
    /// ratings.
    #[test]
    fn lumens_and_light_agree_and_populate_bands_and_rgb() {
        let fl = light(12.0, 6.0, HOT_KELVIN);
        assert!((fl.lumens - lumens(6.0, HOT_KELVIN)).abs() < 1e-9);
        assert!((fl.efficacy - tungsten_efficacy(HOT_KELVIN)).abs() < 1e-9);
        assert!((fl.lumens - 6.0 * fl.efficacy).abs() < 1e-9);
        let band_peak = fl.bands.0.iter().copied().fold(0.0_f64, f64::max);
        assert!((band_peak - 1.0).abs() < 1e-12);
        assert_eq!(fl.rgb, blackbody_rgb(HOT_KELVIN));

        assert_eq!(light(0.0, 6.0, HOT_KELVIN), FilamentLight::DARK);
        assert_eq!(light(12.0, -6.0, HOT_KELVIN), FilamentLight::DARK);
        assert_eq!(light(f64::NAN, 6.0, HOT_KELVIN), FilamentLight::DARK);
        assert_eq!(lumens(0.0, HOT_KELVIN), 0.0);
        assert_eq!(lumens(f64::NAN, HOT_KELVIN), 0.0);
    }
}
