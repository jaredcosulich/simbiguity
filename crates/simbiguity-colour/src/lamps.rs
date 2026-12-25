//! Physical lamp spectra: incandescent filaments, phosphor-converted white
//! LEDs and sooty candle flames.
//!
//! Each constructor returns a relative spectral power distribution ([`Spectrum`])
//! scaled to 100 at 560 nm (the CIE convention), plus analytic continuous power
//! functions ([`white_led_power`], [`candle_power`]) for full-bandwidth
//! luminous efficacy integration over 100 nm – 50 µm via
//! [`crate::photometry::luminous_efficacy`]:
//!
//! - **Incandescent** ([`Spectrum::incandescent`]): Planck's blackbody law at
//!   the bulb's colour temperature (e.g. 2700 K for a domestic tungsten lamp).
//!   Real tungsten has a gentle emissivity slope that shifts CCT by at most
//!   ~1%; full filament physics lives in `simbiguity-circuits::filament_light`.
//! - **Phosphor-converted white LED** ([`Spectrum::white_led`]): Ohno (2005)
//!   two-Gaussian model combining a narrow blue InGaN pump peak (450 nm,
//!   FWHM 20 nm) with a broad YAG:Ce phosphor emission band (FWHM 120 nm).
//!   The phosphor peak wavelength and blue-to-phosphor ratio are solved by
//!   bisection so the lamp lands on the Planckian locus at the requested CCT
//!   (`|Duv| ≤ 0.006`).
//! - **Candle flame** ([`Spectrum::candle`]): incandescent soot particles at
//!   1850 K whose spectral emissivity follows the Hottel–Broughton (1932)
//!   power law `ε(λ) ∝ λ^−1.39` across the visible spectrum.
//!
//! References:
//! - Y. Ohno, *Spectral design considerations for white LED color rendering*,
//!   Optical Engineering 44(11), 111302, 2005.
//! - H. C. Hottel & F. P. Broughton, *Determination of True Temperature and
//!   Total Radiation from Luminous Gas Flames*, Industrial & Engineering
//!   Chemistry Analytical Edition 4(2), 166–175, 1932.

use simbiguity_math::float;

use crate::blackbody::planck_relative;
use crate::cie::light_xyz;
use crate::error::ColourError;
use crate::spectrum::Spectrum;

/// Peak wavelength of the InGaN blue LED pump chip, nanometres (Ohno 2005).
pub const LED_BLUE_PEAK_NM: f64 = 450.0;
/// Full width at half maximum of the InGaN blue LED pump peak, nanometres.
pub const LED_BLUE_FWHM_NM: f64 = 20.0;
/// Full width at half maximum of the YAG:Ce yellow-amber phosphor band, nanometres.
pub const LED_PHOSPHOR_FWHM_NM: f64 = 120.0;
/// Minimum supported CCT for [`Spectrum::white_led`], kelvin.
pub const LED_MIN_CCT_K: f64 = 2_000.0;
/// Maximum supported CCT for [`Spectrum::white_led`], kelvin.
pub const LED_MAX_CCT_K: f64 = 10_000.0;
/// Characteristic luminous soot temperature of a wax candle flame, kelvin.
pub const CANDLE_SOOT_TEMP_K: f64 = 1_850.0;
/// Hottel–Broughton (1932) visible soot emissivity wavelength exponent `α` in
/// `ε(λ) ∝ λ^−α`.
pub const CANDLE_EMISSIVITY_EXPONENT: f64 = 1.39;

/// Evaluates a unit-peak Gaussian centred at `peak_nm` with full width at half
/// maximum `fwhm_nm`: `exp(−4 ln 2 · ((λ − μ) / FWHM)²)`.
fn gaussian_nm(nm: f64, peak_nm: f64, fwhm_nm: f64) -> f64 {
    let u = (nm - peak_nm) / fwhm_nm;
    let arg = -4.0 * core::f64::consts::LN_2 * u * u;
    if arg < -700.0 {
        0.0
    } else {
        float::exp(arg)
    }
}

/// Evaluates the unnormalised Ohno (2005) two-Gaussian phosphor-white LED
/// spectral power at wavelength `nm` (nanometres) for blue-to-phosphor peak
/// ratio `blue_ratio` and YAG:Ce phosphor peak `phosphor_peak_nm`.
///
/// Intended for full-bandwidth luminous efficacy integration via
/// [`crate::photometry::luminous_efficacy`] because the Gaussian wings decay
/// naturally to zero in the UV and IR instead of clamping at 380/780 nm.
pub fn white_led_power(nm: f64, blue_ratio: f64, phosphor_peak_nm: f64) -> f64 {
    if !(nm.is_finite() && nm > 0.0) {
        return 0.0;
    }
    let blue = gaussian_nm(nm, LED_BLUE_PEAK_NM, LED_BLUE_FWHM_NM);
    let phosphor = gaussian_nm(nm, phosphor_peak_nm, LED_PHOSPHOR_FWHM_NM);
    blue_ratio * blue + phosphor
}

/// Solves `(blue_ratio, phosphor_peak_nm)` for an Ohno (2005) phosphor-white
/// LED so its CIE 1931 chromaticity matches the Planckian locus at `cct` K.
///
/// The 450 nm blue pump and the YAG:Ce phosphor band span a chord in `(x, y)`
/// chromaticity space; 1D bisection finds the phosphor peak `λ_p` whose chord
/// passes through the target Planckian chromaticity `(x_t, y_t)`, and the
/// exact blue-to-phosphor amplitude ratio follows analytically in closed form.
///
/// Fails with [`ColourError::InvalidParameter`] if `cct` is non-finite or
/// outside `[LED_MIN_CCT_K, LED_MAX_CCT_K]`.
pub fn white_led_params(cct: f64) -> Result<(f64, f64), ColourError> {
    if !cct.is_finite() || !(LED_MIN_CCT_K..=LED_MAX_CCT_K).contains(&cct) {
        return Err(ColourError::InvalidParameter("cct"));
    }

    let target_spec = Spectrum::blackbody(cct)?;
    let (xt, yt) = light_xyz(&target_spec).chromaticity();

    let blue_spec = Spectrum::from_fn(|nm| gaussian_nm(nm, LED_BLUE_PEAK_NM, LED_BLUE_FWHM_NM));
    let blue_xyz = light_xyz(&blue_spec);
    let (xb, yb) = blue_xyz.chromaticity();
    let blue_sum = blue_xyz.x + blue_xyz.y + blue_xyz.z;

    let phosphor_xyz_at = |peak_nm: f64| {
        let s = Spectrum::from_fn(|nm| gaussian_nm(nm, peak_nm, LED_PHOSPHOR_FWHM_NM));
        light_xyz(&s)
    };

    // Signed 2D cross product (P_target − P_blue) × (P_phosphor(λ_p) − P_blue).
    // As λ_p moves from green-yellow (540 nm) to orange-red (640 nm),
    // P_phosphor sweeps monotonically from above the chord to below it.
    let chord_cross = |peak_nm: f64| -> f64 {
        let (xp, yp) = phosphor_xyz_at(peak_nm).chromaticity();
        (xt - xb) * (yp - yb) - (yt - yb) * (xp - xb)
    };

    let mut lo = 535.0;
    let mut hi = 645.0;
    let f_lo = chord_cross(lo);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        let f_mid = chord_cross(mid);
        if (f_lo >= 0.0 && f_mid >= 0.0) || (f_lo < 0.0 && f_mid < 0.0) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let phosphor_peak_nm = 0.5 * (lo + hi);
    let p_xyz = phosphor_xyz_at(phosphor_peak_nm);
    let p_sum = p_xyz.x + p_xyz.y + p_xyz.z;

    // Solve xt = (r * X_b + X_p) / (r * S_b + S_p) for r = blue_ratio.
    let denom = xt * blue_sum - blue_xyz.x;
    let blue_ratio = if float::abs(denom) > 1e-12 {
        ((p_xyz.x - xt * p_sum) / denom).max(0.0)
    } else {
        0.0
    };
    Ok((blue_ratio, phosphor_peak_nm))
}

/// Evaluates the unnormalised candle-flame soot spectral power at wavelength
/// `nm` (nanometres): Planckian radiance at [`CANDLE_SOOT_TEMP_K`] (1850 K)
/// multiplied by Hottel–Broughton (1932) soot emissivity
/// `(nm / 560 nm)^−1.39`.
pub fn candle_power(nm: f64) -> f64 {
    if !(nm.is_finite() && nm > 0.0) {
        return 0.0;
    }
    let emissivity = float::exp(-CANDLE_EMISSIVITY_EXPONENT * float::ln(nm / 560.0));
    emissivity * planck_relative(nm, CANDLE_SOOT_TEMP_K)
}

impl Spectrum {
    /// Spectrum of an incandescent filament lamp at colour temperature `kelvin`
    /// (typically 2700 K for a domestic tungsten bulb), scaled to 100 at 560 nm.
    ///
    /// Uses Planck's blackbody law ([`Spectrum::blackbody`]). Tungsten's slight
    /// emissivity slope across the visible band (modelled in
    /// `simbiguity-circuits::filament_light`) shifts CCT by at most ~1%.
    #[inline(never)]
    pub fn incandescent(kelvin: f64) -> Result<Spectrum, ColourError> {
        Spectrum::blackbody(kelvin)
    }

    /// Spectrum of a phosphor-converted white LED at correlated colour
    /// temperature `cct` kelvin (`2000..=10000 K`), scaled to 100 at 560 nm.
    ///
    /// Follows Ohno (2005): a narrow blue InGaN Gaussian (450 nm, FWHM 20 nm)
    /// plus a broad YAG:Ce phosphor Gaussian (FWHM 120 nm) whose peak and
    /// amplitude ratio are solved by [`white_led_params`] to sit on the
    /// Planckian locus (`|Duv| ≤ 0.006`).
    #[inline(never)]
    pub fn white_led(cct: f64) -> Result<Spectrum, ColourError> {
        let (blue_ratio, phosphor_peak_nm) = white_led_params(cct)?;
        let ref_val = white_led_power(560.0, blue_ratio, phosphor_peak_nm).max(1e-12);
        Ok(Spectrum::from_fn(|nm| {
            100.0 * white_led_power(nm, blue_ratio, phosphor_peak_nm) / ref_val
        }))
    }

    /// Spectrum of a luminous wax candle flame, scaled to 100 at 560 nm.
    ///
    /// Models incandescent carbon soot at [`CANDLE_SOOT_TEMP_K`] (1850 K)
    /// modulated by Hottel–Broughton (1932) spectral emissivity
    /// `ε(λ) ∝ λ^−1.39`, giving a visibly redder, deeper-amber light than a
    /// 2700 K household bulb.
    #[inline(never)]
    pub fn candle() -> Spectrum {
        let ref_val = candle_power(560.0).max(1e-12);
        Spectrum::from_fn(|nm| 100.0 * candle_power(nm) / ref_val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cie::{cct_mccamy, duv};
    use crate::photometry::{blackbody_efficacy, luminous_efficacy};

    /// Acceptance test (`required`, 2700 ± 20 K): Planck 2700 K incandescent
    /// bulb spectrum reads 2700 K through McCamy's CCT formula.
    #[test]
    fn incandescent_2700_reads_2700() {
        let spec = Spectrum::incandescent(2700.0).expect("2700 K incandescent");
        let (x, y) = light_xyz(&spec).chromaticity();
        let cct = cct_mccamy(x, y);
        assert!(
            (cct - 2700.0).abs() <= 20.0,
            "expected incandescent 2700 ± 20 K, got {cct:.2} K"
        );
    }

    /// Acceptance test (`target`, ±50 K and |Duv| ≤ 0.006): Ohno phosphor-white
    /// LED hits the requested CCT on the Planckian locus at both 2700 K and
    /// 4000 K.
    #[test]
    fn white_led_hits_requested_cct_on_locus() {
        for target_cct in [2700.0, 4000.0] {
            let spec = Spectrum::white_led(target_cct).expect("white LED");
            let (x, y) = light_xyz(&spec).chromaticity();
            let cct = cct_mccamy(x, y);
            let d = duv(x, y);
            assert!(
                (cct - target_cct).abs() <= 50.0,
                "target {target_cct} K LED read {cct:.2} K"
            );
            assert!(
                d.abs() <= 0.006,
                "target {target_cct} K LED Duv = {d:.6} exceeds 0.006"
            );
        }
    }

    /// Acceptance test (`target`, 1900 ± 150 K): 1850 K soot candle flame with
    /// Hottel–Broughton `λ^-1.39` emissivity has a lower CCT and redder
    /// chromaticity than a 2700 K household bulb.
    #[test]
    fn candle_spectrum_is_redder_than_bulb() {
        let candle = Spectrum::candle();
        let bulb = Spectrum::incandescent(2700.0).expect("2700 K bulb");
        let (cx, cy) = light_xyz(&candle).chromaticity();
        let (bx, _) = light_xyz(&bulb).chromaticity();
        let candle_cct = cct_mccamy(cx, cy);
        assert!(
            (candle_cct - 1900.0).abs() <= 150.0,
            "expected candle CCT 1900 ± 150 K, got {candle_cct:.2} K"
        );
        assert!(
            cx > bx + 0.04,
            "expected candle x={cx:.4} to be noticeably redder than bulb x={bx:.4}"
        );
    }

    /// Acceptance test (`target`, ratio ≥ 15): a 2700 K phosphor-white LED
    /// spends far fewer watts of radiant power per lumen than a 2700 K Planck
    /// incandescent radiator because almost none of its emission falls in the
    /// infrared.
    #[test]
    fn white_led_efficacy_far_above_incandescent() {
        let (blue_ratio, phosphor_peak) = white_led_params(2700.0).expect("2700 K LED params");
        let led_ler = luminous_efficacy(|nm| white_led_power(nm, blue_ratio, phosphor_peak));
        let inc_ler = blackbody_efficacy(2700.0);
        let ratio = led_ler / inc_ler;
        assert!(
            ratio >= 15.0,
            "expected LER(LED)/LER(Planck) >= 15, got {ratio:.2} (LED={led_ler:.1} lm/W, inc={inc_ler:.2} lm/W)"
        );
    }

    /// Lamp spectrum constructors normalize to 100 at 560 nm, reject out-of-range
    /// or non-finite CCTs, and return zero power on invalid wavelengths.
    #[test]
    fn lamp_constructors_validate_bounds_and_normalize() {
        assert!(Spectrum::incandescent(0.0).is_err());
        assert!(Spectrum::incandescent(f64::NAN).is_err());
        assert!(Spectrum::white_led(1500.0).is_err());
        assert!(Spectrum::white_led(12000.0).is_err());
        assert!(Spectrum::white_led(f64::INFINITY).is_err());
        assert_eq!(white_led_power(0.0, 0.5, 580.0), 0.0);
        assert_eq!(white_led_power(f64::NAN, 0.5, 580.0), 0.0);
        assert_eq!(candle_power(-10.0), 0.0);
        assert_eq!(candle_power(f64::NAN), 0.0);

        let led = Spectrum::white_led(3000.0).expect("3000 K LED");
        let candle = Spectrum::candle();
        assert!((led.at(560.0) - 100.0).abs() < 1e-9);
        assert!((candle.at(560.0) - 100.0).abs() < 1e-9);
    }
}
