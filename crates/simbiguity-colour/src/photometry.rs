//! Photometry: turning radiant power (watts) into visible light (lumens).
//!
//! A spectrum tells you how a source spreads its power across wavelength, but
//! the eye only sees a narrow band around 380–780 nm, peaking in the green at
//! 555 nm. The CIE 1931 photopic luminosity curve `V(λ)` (the `ȳ` column of
//! the standard observer table) weights each wavelength by how bright it
//! looks, and the SI definition of the lumen fixes the peak at **683 lm/W**
//! at 555 nm:
//!
//! ```text
//! K = 683 · ∫(360..830 nm) S(λ) · V(λ) dλ / ∫(100 nm..50 µm) S(λ) dλ
//! ```
//!
//! This module computes luminous efficacy ([`luminous_efficacy`],
//! [`blackbody_efficacy`]), luminous flux ([`luminous_flux`]) and the
//! 8-band spectral power ([`bands_of`]) for any spectral power function
//! `S(λ)` (wavelength in nanometres). It knows nothing about bulbs or
//! circuits; engines feed it their own spectra.
//!
//! References:
//! - CIE 15:2004, *Colorimetry*, 3rd ed. (CIE 1931 2° `ȳ(λ)` = `V(λ)`).
//! - BIPM, *SI Brochure*, 9th ed., 2019 (definition of the candela and
//!   `K_cd = 683 lm/W` at 540 × 10¹² Hz ≈ 555 nm).

use simbiguity_math::float;

use crate::bands::{Bands, BANDS};
use crate::blackbody::planck_relative;
use crate::spectrum::{Spectrum, SAMPLES, START_NM, STEP_NM};
use crate::tables;

/// Maximum possible luminous efficacy of monochromatic light, at 555 nm
/// (540 × 10¹² Hz), in lumens per watt (SI definition).
pub const LUMINOUS_EFFICACY_PEAK: f64 = 683.0;

/// Shortest wavelength integrated for total radiant power, in nanometres.
const RADIANT_MIN_NM: f64 = 100.0;
/// Longest wavelength integrated for total radiant power, in nanometres (50 µm).
const RADIANT_MAX_NM: f64 = 50_000.0;

/// Visible integration bounds, in nanometres, and uniform grid step.
const VISIBLE_MIN_NM: f64 = 360.0;
const VISIBLE_MAX_NM: f64 = 830.0;
const VISIBLE_STEP_NM: f64 = 5.0;
const VISIBLE_STEPS: usize = 94;

/// Log-spaced trapezoid subdivisions for the UV and IR tails.
const UV_STEPS: usize = 40;
const IR_STEPS: usize = 120;

/// Clamps negative or non-finite spectral samples to zero.
fn sanitize(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// CIE 1931 2° photopic luminosity function `V(λ) = ȳ(λ)` at `nm`, read from
/// the crate's 5 nm CIE table by linear interpolation (`0.0` outside
/// 380–780 nm).
pub fn photopic_sensitivity(nm: f64) -> f64 {
    let end_nm = START_NM + STEP_NM * (SAMPLES - 1) as f64;
    if !nm.is_finite() || nm < START_NM || nm > end_nm {
        return 0.0;
    }
    let t = (nm - START_NM) / STEP_NM;
    let i = float::floor(t) as usize;
    if i >= SAMPLES - 1 {
        return tables::CMF_1931[SAMPLES - 1][1];
    }
    let f = t - i as f64;
    tables::CMF_1931[i][1] * (1.0 - f) + tables::CMF_1931[i + 1][1] * f
}

/// Integrates a non-negative function `f(nm)` over `[lo, hi]` with `steps`
/// logarithmically spaced trapezoid intervals (dense at short wavelengths,
/// wide in the far infrared).
fn integrate_log(f: &impl Fn(f64) -> f64, lo: f64, hi: f64, steps: usize) -> f64 {
    let ln_ratio = float::ln(hi / lo) / steps as f64;
    let mut prev_nm = lo;
    let mut prev_val = sanitize(f(lo));
    let mut area = 0.0;
    for i in 1..=steps {
        let nm = if i == steps {
            hi
        } else {
            lo * float::exp(ln_ratio * i as f64)
        };
        let val = sanitize(f(nm));
        area += 0.5 * (prev_val + val) * (nm - prev_nm);
        prev_nm = nm;
        prev_val = val;
    }
    area
}

/// Integrates both the photopically weighted visible luminous power and the
/// unweighted visible-band radiant power over 360–830 nm on a 5 nm trapezoid
/// grid, returning `(visible_luminous, total_visible_band)`.
fn integrate_visible(spectral: &impl Fn(f64) -> f64) -> (f64, f64) {
    let mut visible = 0.0;
    let mut total_visible_band = 0.0;
    for i in 0..=VISIBLE_STEPS {
        let nm = VISIBLE_MIN_NM + VISIBLE_STEP_NM * i as f64;
        let weight = if i == 0 || i == VISIBLE_STEPS {
            0.5 * VISIBLE_STEP_NM
        } else {
            VISIBLE_STEP_NM
        };
        let s = sanitize(spectral(nm));
        total_visible_band += weight * s;
        visible += weight * s * photopic_sensitivity(nm);
    }
    (visible, total_visible_band)
}

/// Scales an 8-band spectrum so its brightest band is `1.0`, returning all
/// zeros when no positive finite band exists.
fn normalise_bands_to_peak(raw: Bands) -> Bands {
    let peak = raw.0.iter().copied().fold(0.0_f64, f64::max);
    if peak > 0.0 && peak.is_finite() {
        let mut out = [0.0; BANDS];
        for (dst, src) in out.iter_mut().zip(raw.0) {
            *dst = src / peak;
        }
        Bands(out)
    } else {
        Bands([0.0; BANDS])
    }
}

/// Luminous efficacy of radiation for a spectral power distribution
/// `spectral(nm)`, in lumens per watt of total radiant power.
///
/// Integrates visible luminous power over 360–830 nm weighted by CIE 1931
/// `ȳ(λ)` (5 nm steps) and total radiant power over 100 nm – 50 µm, scaling
/// the ratio by [`LUMINOUS_EFFICACY_PEAK`] (683 lm/W). Only the *shape* of
/// `spectral` matters; any positive constant factor cancels. Returns `0.0`
/// if the spectrum carries no radiant power.
pub fn luminous_efficacy(spectral: impl Fn(f64) -> f64) -> f64 {
    let (visible, total_visible_band) = integrate_visible(&spectral);
    let uv = integrate_log(&spectral, RADIANT_MIN_NM, VISIBLE_MIN_NM, UV_STEPS);
    let ir = integrate_log(&spectral, VISIBLE_MAX_NM, RADIANT_MAX_NM, IR_STEPS);
    let total = uv + total_visible_band + ir;

    if total > 0.0 && total.is_finite() {
        LUMINOUS_EFFICACY_PEAK * (visible / total)
    } else {
        0.0
    }
}

/// Luminous flux in lumens from `radiant_watts` of total radiated power
/// distributed according to `spectral(nm)`.
///
/// Returns `0.0` for non-positive or non-finite power.
pub fn luminous_flux(radiant_watts: f64, spectral: impl Fn(f64) -> f64) -> f64 {
    if !(radiant_watts.is_finite() && radiant_watts > 0.0) {
        return 0.0;
    }
    radiant_watts * luminous_efficacy(spectral)
}

/// Luminous efficacy of an ideal black body at `kelvin`, in lumens per watt
/// of total radiated power.
///
/// Peaks near 6600 K at about 93–95 lm/W and falls sharply at cooler
/// temperatures as most emission shifts into the infrared (~15 lm/W at
/// 2800 K, ~1.6 lm/W at 2000 K). Non-positive or non-finite temperatures
/// give `0.0`.
pub fn blackbody_efficacy(kelvin: f64) -> f64 {
    if !(kelvin.is_finite() && kelvin > 0.0) {
        return 0.0;
    }
    luminous_efficacy(|nm| planck_relative(nm, kelvin))
}

/// Relative spectral power of `spectral(nm)` across the 8 render bands
/// ([`Bands`]), scaled so the brightest band is `1.0` (`[0.0; 8]` when no
/// visible light is emitted).
pub fn bands_of(spectral: impl Fn(f64) -> f64) -> Bands {
    let spectrum = Spectrum::from_fn(|nm| sanitize(spectral(nm)));
    normalise_bands_to_peak(Bands::from_spectrum(&spectrum))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The textbook maximum luminous efficacy of an ideal black body is about
    /// 95 lm/W (reached near 6600 K, where Wien's peak sits in the visible
    /// range), and temperatures well below or above 6600 K have lower efficacy.
    #[test]
    fn blackbody_efficacy_peaks_near_6600_k() {
        let peak = blackbody_efficacy(6600.0);
        assert!(
            (peak - 95.0).abs() <= 95.0 * 0.03,
            "6600 K blackbody efficacy = {peak} lm/W (expected 95 ±3%)"
        );
        assert!(peak > blackbody_efficacy(5000.0));
        assert!(peak > blackbody_efficacy(9000.0));
    }

    /// At a household filament's 2800 K working temperature, an ideal black
    /// body radiates about 14.8 lm/W (±5% tolerance against the CIE 1931 ȳ
    /// table).
    #[test]
    fn blackbody_efficacy_at_2800_k() {
        let eff = blackbody_efficacy(2800.0);
        assert!(
            (eff - 14.8).abs() <= 14.8 * 0.05,
            "2800 K blackbody efficacy = {eff} lm/W (expected 14.8 ±5%)"
        );
    }

    /// At 2000 K (a dimmed bulb or candle), most radiation has shifted into
    /// the infrared and blackbody efficacy falls to about 1.58 lm/W (±8%).
    #[test]
    fn blackbody_efficacy_at_2000_k() {
        let eff = blackbody_efficacy(2000.0);
        assert!(
            (eff - 1.58).abs() <= 1.58 * 0.08,
            "2000 K blackbody efficacy = {eff} lm/W (expected 1.58 ±8%)"
        );
    }

    /// CIE 1931 photopic sensitivity V(λ) peaks at exactly 1.0 at 555 nm,
    /// interpolates linearly between 5 nm table entries, and is zero outside
    /// 380–780 nm or on non-finite wavelengths.
    #[test]
    fn photopic_sensitivity_peaks_at_555_nm_and_zeros_outside_visible() {
        assert!((photopic_sensitivity(555.0) - 1.0).abs() < 1e-12);
        let mid = photopic_sensitivity(552.5);
        let expected_mid = 0.5 * (photopic_sensitivity(550.0) + photopic_sensitivity(555.0));
        assert!((mid - expected_mid).abs() < 1e-12);
        assert_eq!(photopic_sensitivity(300.0), 0.0);
        assert_eq!(photopic_sensitivity(900.0), 0.0);
        assert_eq!(photopic_sensitivity(f64::NAN), 0.0);
        assert_eq!(photopic_sensitivity(f64::INFINITY), 0.0);
    }

    /// Luminous efficacy depends only on spectral shape (invariant under
    /// constant scaling), approaches 683 lm/W for monochromatic 555 nm light,
    /// and returns 0 for pure infrared, empty, or non-finite spectra.
    #[test]
    fn luminous_efficacy_is_scale_invariant_and_bounded_by_683() {
        let base = luminous_efficacy(|nm| planck_relative(nm, 3000.0));
        let scaled = luminous_efficacy(|nm| 42.5 * planck_relative(nm, 3000.0));
        assert!((base - scaled).abs() < 1e-12, "{base} vs {scaled}");

        let green_spike = luminous_efficacy(|nm| if (nm - 555.0).abs() < 1e-6 { 1.0 } else { 0.0 });
        assert!(
            (green_spike - LUMINOUS_EFFICACY_PEAK).abs() < 1e-9,
            "555 nm spike = {green_spike}"
        );

        let pure_ir = luminous_efficacy(|nm| if nm >= 2000.0 { 1.0 } else { 0.0 });
        assert_eq!(pure_ir, 0.0);
        assert_eq!(luminous_efficacy(|_| 0.0), 0.0);
        assert_eq!(luminous_efficacy(|_| -1.0), 0.0);
        assert_eq!(luminous_efficacy(|_| f64::NAN), 0.0);
    }

    /// Luminous flux equals radiant watts times luminous efficacy and returns
    /// exact 0 for non-positive or non-finite wattages.
    #[test]
    fn luminous_flux_scales_with_watts_and_rejects_non_positive() {
        let eff = blackbody_efficacy(2800.0);
        let lm = luminous_flux(60.0, |nm| planck_relative(nm, 2800.0));
        assert!((lm - 60.0 * eff).abs() < 1e-9);
        assert_eq!(luminous_flux(0.0, |nm| planck_relative(nm, 2800.0)), 0.0);
        assert_eq!(luminous_flux(-5.0, |nm| planck_relative(nm, 2800.0)), 0.0);
        assert_eq!(
            luminous_flux(f64::NAN, |nm| planck_relative(nm, 2800.0)),
            0.0
        );
        assert_eq!(
            luminous_flux(f64::INFINITY, |nm| planck_relative(nm, 2800.0)),
            0.0
        );
    }

    /// Non-physical temperatures return 0 lm/W rather than NaN or panic.
    #[test]
    fn blackbody_efficacy_rejects_non_positive_temperatures() {
        assert_eq!(blackbody_efficacy(0.0), 0.0);
        assert_eq!(blackbody_efficacy(-100.0), 0.0);
        assert_eq!(blackbody_efficacy(f64::NAN), 0.0);
        assert_eq!(blackbody_efficacy(f64::INFINITY), 0.0);
    }

    /// `bands_of` peak-normalises the 8 render bands to 1.0, returns all zeros
    /// for dark or negative spectra, and shifts spectral weight from red to
    /// blue as temperature rises.
    #[test]
    fn bands_of_normalises_peak_and_shifts_blue_when_hotter() {
        let cool = bands_of(|nm| planck_relative(nm, 2000.0));
        let hot = bands_of(|nm| planck_relative(nm, 6500.0));
        let cool_peak = cool.0.iter().copied().fold(0.0_f64, f64::max);
        let hot_peak = hot.0.iter().copied().fold(0.0_f64, f64::max);
        assert!((cool_peak - 1.0).abs() < 1e-12);
        assert!((hot_peak - 1.0).abs() < 1e-12);
        assert!(hot.0[1] / hot.0[6] > cool.0[1] / cool.0[6]);
        assert_eq!(bands_of(|_| 0.0), Bands([0.0; BANDS]));
        assert_eq!(bands_of(|_| f64::NAN), Bands([0.0; BANDS]));
    }
}
