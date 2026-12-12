//! The colour of a hot body: why a dim bulb glows orange and a bright one
//! white.
//!
//! Anything hot glows, and the colour depends only on its temperature
//! (for an ideal "black body"). Planck's law gives how much light it gives
//! off at each wavelength; the eye sums that spectrum into three numbers
//! (the CIE 1931 colour-matching functions, giving X, Y, Z), and a fixed
//! matrix turns those into the red, green and blue a screen should show.
//!
//! - Around 1000 K: a dull red (a stove ring).
//! - Around 2000 K: orange (a dimmed filament, a candle).
//! - Around 2800 K: warm yellow-white (a household bulb at full power).
//! - Around 6500 K: white (daylight; the sRGB white point is close to it).
//!
//! References:
//! - Planck's law, OpenStax University Physics Vol. 3, 6.1 Blackbody
//!   Radiation.
//! - J. R. Howell, M. P. Mengüç, K. Daun, R. Siegel, *Thermal Radiation Heat
//!   Transfer*, 7th ed. (CRC Press, 2020), §2.4 (the blackbody fractional
//!   function `F(0 → λT)`).
//! - CODATA 2018 recommended values of the fundamental physical constants
//!   (second radiation constant `c₂` and Wien displacement law constant `b`).
//! - C. Wyman, P.-P. Sloan, P. Shirley, "Simple Analytic Approximations to
//!   the CIE XYZ Color Matching Functions", Journal of Computer Graphics
//!   Techniques 2(2), 2013 (the multi-lobe Gaussian fit used here).
//! - IEC 61966-2-1 (sRGB): the XYZ → linear sRGB matrix.

use simbiguity_math::float;

use crate::error::{positive, ColourError};

/// Planck's constant × speed of light / Boltzmann's constant (the second
/// radiation constant `c₂ = hc/k`), in metre-kelvin (CODATA 2018).
const C2: f64 = 1.438_776_877e-2;

/// Wien's displacement law constant `b = λ_max · T`, in nanometre-kelvin
/// (CODATA 2018: `2.897 771 955 × 10⁻³ m·K`).
///
/// The spectral radiance `B(λ, T)` of a black body at temperature `T` peaks
/// at `λ_max = WIEN_DISPLACEMENT_NM_K / T` nanometres, and the fraction of
/// total emitted power at wavelengths below `λ_max` is `0.250055…` for every
/// temperature.
pub const WIEN_DISPLACEMENT_NM_K: f64 = 2_897_771.955;

/// `15 / π⁴`, the normalisation factor of the Planck blackbody fractional
/// function `F(0 → λT) = (15 / π⁴) ∫_x^∞ t³ / (e^t − 1) dt`.
const FIFTEEN_OVER_PI4: f64 = 15.0
    / (core::f64::consts::PI
        * core::f64::consts::PI
        * core::f64::consts::PI
        * core::f64::consts::PI);

/// Shortest and longest visible wavelengths summed over, in nanometres,
/// and the step between samples.
const LAMBDA_MIN_NM: f64 = 380.0;
const LAMBDA_STEPS: usize = 80;
const LAMBDA_STEP_NM: f64 = 5.0;

/// Relative spectral radiance of a black body at `kelvin`, at a wavelength
/// of `nm` nanometres: Planck's law `B(λ, T) ∝ λ⁻⁵ / (exp(c₂ / λT) − 1)`,
/// up to a constant factor (only the shape of the spectrum sets colour).
pub fn planck_relative(nm: f64, kelvin: f64) -> f64 {
    let lambda = nm * 1e-9;
    let l2 = lambda * lambda;
    1.0 / (l2 * l2 * lambda * (float::exp(C2 / (lambda * kelvin)) - 1.0))
}

/// Long-wavelength tail fraction `(15 / π⁴) ∫_0^x t³ / (e^t − 1) dt` for
/// small dimensionless `x = c₂ / (λT)` (`0 ≤ x < 1`), via the Bernoulli
/// power series of `t / (e^t − 1)`.
fn planck_tail_small_x(x: f64) -> f64 {
    // Coefficients B_{2k} / ((2k)! · (2k + 3)) for k = 1..=8.
    const C2_B: f64 = (1.0 / 6.0) / (2.0 * 5.0);
    const C4_B: f64 = (-1.0 / 30.0) / (24.0 * 7.0);
    const C6_B: f64 = (1.0 / 42.0) / (720.0 * 9.0);
    const C8_B: f64 = (-1.0 / 30.0) / (40_320.0 * 11.0);
    const C10_B: f64 = (5.0 / 66.0) / (3_628_800.0 * 13.0);
    const C12_B: f64 = (-691.0 / 2_730.0) / (479_001_600.0 * 15.0);
    const C14_B: f64 = (7.0 / 6.0) / (87_178_291_200.0 * 17.0);
    const C16_B: f64 = (-3_617.0 / 510.0) / (20_922_789_888_000.0 * 19.0);

    let x2 = x * x;
    let even = C2_B
        + x2 * (C4_B
            + x2 * (C6_B + x2 * (C8_B + x2 * (C10_B + x2 * (C12_B + x2 * (C14_B + x2 * C16_B))))));
    let poly = (1.0 / 3.0) - 0.125 * x + x2 * even;
    (FIFTEEN_OVER_PI4 * x * x2 * poly).clamp(0.0, 1.0)
}

/// Short-wavelength cumulative fraction `F(0 → λT) = (15 / π⁴) ∫_x^∞ t³ / (e^t − 1) dt`
/// for `x = c₂ / (λT) ≥ 1`, via the rapidly convergent Planck exponential
/// series `Σ_{n=1}^∞ e^{−nx} ((nx)³ + 3(nx)² + 6(nx) + 6) / n⁴`.
fn planck_cdf_large_x(x: f64) -> f64 {
    if x > 700.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut n = 1u32;
    while n <= 64 {
        let nf = f64::from(n);
        let u = nf * x;
        let n2 = nf * nf;
        let term = float::exp(-u) * (((u + 3.0) * u + 6.0) * u + 6.0) / (n2 * n2);
        sum += term;
        if term <= sum * 1e-17 {
            break;
        }
        n += 1;
    }
    (FIFTEEN_OVER_PI4 * sum).clamp(0.0, 1.0)
}

/// Dimensionless Planck parameter `x = c₂ / (λT)` for wavelength `nm` and
/// temperature `kelvin`.
fn planck_x(nm: f64, kelvin: f64) -> f64 {
    (C2 * 1e9) / (nm * kelvin)
}

/// Validates a blackbody temperature (strictly positive, finite) and cutoff
/// wavelength (non-negative, non-NaN; `+∞` is allowed).
fn validate_cutoff(kelvin: f64, cutoff_nm: f64) -> Result<(f64, f64), ColourError> {
    let t = positive(kelvin, "temperature")?;
    if cutoff_nm.is_nan() || cutoff_nm < 0.0 {
        return Err(ColourError::InvalidParameter("cutoff wavelength"));
    }
    Ok((t, cutoff_nm))
}

/// Fraction of an ideal black body's total emitted radiant power at
/// wavelengths up to `cutoff_nm` (`0..=cutoff_nm`), computed from the
/// closed-form Planck blackbody fractional function `F(0 → λT)`.
///
/// Useful for computing the share of radiation below Wien's peak (`≈ 0.250055`
/// at `λ_max = WIEN_DISPLACEMENT_NM_K / T`) or transmitted by a filter opaque
/// above `cutoff_nm`.
///
/// Refuses non-positive or non-finite `kelvin`, and negative or NaN
/// `cutoff_nm` (infinity yields `1.0`; `0.0` yields `0.0`).
pub fn fraction_below(kelvin: f64, cutoff_nm: f64) -> Result<f64, ColourError> {
    let (t, cutoff_nm) = validate_cutoff(kelvin, cutoff_nm)?;
    if cutoff_nm == 0.0 {
        return Ok(0.0);
    }
    if cutoff_nm.is_infinite() {
        return Ok(1.0);
    }
    let x = planck_x(cutoff_nm, t);
    if !x.is_finite() {
        return Ok(0.0);
    }
    if x < 1.0 {
        Ok((1.0 - planck_tail_small_x(x)).clamp(0.0, 1.0))
    } else {
        Ok(planck_cdf_large_x(x))
    }
}

/// Fraction of an ideal black body's total emitted radiant power at
/// wavelengths above `cutoff_nm` (`cutoff_nm..=∞`), i.e. `1 − F(0 → λT)`.
///
/// Directly gives the share of blackbody radiation absorbed by a long-wave
/// absorber opaque above `cutoff_nm` — for example, soda-lime glass opaque
/// above ~2700 nm absorbs about 16 % of a 2800 K tungsten filament's output
/// and over 99.9 % of 300 K room-temperature thermal radiation.
///
/// Refuses non-positive or non-finite `kelvin`, and negative or NaN
/// `cutoff_nm` (`0.0` yields `1.0`; infinity yields `0.0`).
pub fn fraction_above(kelvin: f64, cutoff_nm: f64) -> Result<f64, ColourError> {
    let (t, cutoff_nm) = validate_cutoff(kelvin, cutoff_nm)?;
    if cutoff_nm == 0.0 {
        return Ok(1.0);
    }
    if cutoff_nm.is_infinite() {
        return Ok(0.0);
    }
    let x = planck_x(cutoff_nm, t);
    if !x.is_finite() {
        return Ok(1.0);
    }
    if x < 1.0 {
        Ok(planck_tail_small_x(x))
    } else {
        Ok((1.0 - planck_cdf_large_x(x)).clamp(0.0, 1.0))
    }
}

/// Fraction of an ideal black body's total emitted radiant power lying in the
/// wavelength band `[lo_nm, hi_nm]` (in nanometres), computed from the
/// closed-form Planck blackbody fractional function `F(0 → hi·T) − F(0 → lo·T)`.
///
/// `lo_nm` may be `0.0` (from the short-wavelength limit) and `hi_nm` may be
/// `f64::INFINITY` (to the long-wavelength limit), so any partition of
/// `[0, ∞)` sums to `1.0` to floating-point precision.
///
/// Refuses non-positive or non-finite `kelvin`, negative or non-finite
/// `lo_nm`, NaN `hi_nm`, or reversed bounds (`hi_nm < lo_nm`).
pub fn band_fraction(kelvin: f64, lo_nm: f64, hi_nm: f64) -> Result<f64, ColourError> {
    let t = positive(kelvin, "temperature")?;
    if !lo_nm.is_finite() || lo_nm < 0.0 {
        return Err(ColourError::InvalidParameter("lower wavelength"));
    }
    if hi_nm.is_nan() || hi_nm < lo_nm {
        return Err(ColourError::InvalidParameter("upper wavelength"));
    }
    if lo_nm == hi_nm {
        return Ok(0.0);
    }
    if hi_nm.is_infinite() {
        return fraction_above(t, lo_nm);
    }
    if lo_nm == 0.0 {
        return fraction_below(t, hi_nm);
    }
    let x_lo = planck_x(lo_nm, t);
    let x_hi = planck_x(hi_nm, t);
    if x_lo < 1.0 && x_hi < 1.0 {
        Ok((planck_tail_small_x(x_lo) - planck_tail_small_x(x_hi)).clamp(0.0, 1.0))
    } else {
        let f_lo = fraction_below(t, lo_nm)?;
        let f_hi = fraction_below(t, hi_nm)?;
        Ok((f_hi - f_lo).clamp(0.0, 1.0))
    }
}

/// One asymmetric Gaussian lobe: width `s1` below the peak `mu`, `s2` above.
fn lobe(x: f64, mu: f64, s1: f64, s2: f64) -> f64 {
    let s = if x < mu { s1 } else { s2 };
    let t = (x - mu) / s;
    float::exp(-0.5 * t * t)
}

/// The CIE 1931 2° colour-matching functions `(x̄, ȳ, z̄)` at `nm`, from the
/// Wyman–Sloan–Shirley multi-lobe fit: how strongly each of the three
/// standard observer responses sees light of that wavelength.
pub fn cie_xyz_bar(nm: f64) -> [f64; 3] {
    let x = 1.056 * lobe(nm, 599.8, 37.9, 31.0) + 0.362 * lobe(nm, 442.0, 16.0, 26.7)
        - 0.065 * lobe(nm, 501.1, 20.4, 26.2);
    let y = 0.821 * lobe(nm, 568.8, 46.9, 40.5) + 0.286 * lobe(nm, 530.9, 16.3, 31.1);
    let z = 1.217 * lobe(nm, 437.0, 11.8, 36.0) + 0.681 * lobe(nm, 459.0, 26.0, 13.8);
    [x, y, z]
}

/// CIE XYZ to linear sRGB (D65 white), per IEC 61966-2-1.
pub fn xyz_to_linear_srgb([x, y, z]: [f64; 3]) -> [f64; 3] {
    [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.2040 * y + 1.0570 * z,
    ]
}

/// The colour of a black body at `kelvin`, as linear sRGB scaled so its
/// brightest channel is `1.0`. This is colour only, not brightness: scale
/// it by how much light the source gives off.
///
/// Colours a screen cannot show (the deep red of a cool body needs
/// "negative" blue) are clipped at zero. A non-positive or non-finite
/// temperature gives black.
pub fn blackbody_rgb(kelvin: f64) -> [f64; 3] {
    if !(kelvin.is_finite() && kelvin > 0.0) {
        return [0.0; 3];
    }
    let rgb = xyz_to_linear_srgb(integrate_xyz(kelvin)).map(|c| c.max(0.0));
    normalise_to_peak(rgb)
}

/// The colour a black body at `kelvin` stimulates in the eye, as CIE XYZ:
/// its spectrum ([`planck_relative`]) weighted by each colour-matching
/// function ([`cie_xyz_bar`]) and summed across the visible range,
/// 380–780 nm in 5 nm steps. Only the ratios between X, Y and Z mean
/// anything; the overall scale is arbitrary.
pub fn integrate_xyz(kelvin: f64) -> [f64; 3] {
    let mut xyz = [0.0; 3];
    for i in 0..=LAMBDA_STEPS {
        let nm = LAMBDA_MIN_NM + LAMBDA_STEP_NM * i as f64;
        let b = planck_relative(nm, kelvin);
        let bar = cie_xyz_bar(nm);
        for (sum, w) in xyz.iter_mut().zip(bar) {
            *sum += b * w;
        }
    }
    xyz
}

/// Scales a colour so its brightest channel is exactly `1.0`, keeping the
/// hue and dropping the brightness. All-zero (or non-finite) input gives
/// black rather than dividing by zero.
pub fn normalise_to_peak(rgb: [f64; 3]) -> [f64; 3] {
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    if peak > 0.0 && peak.is_finite() {
        rgb.map(|c| c / peak)
    } else {
        [0.0; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 6500 K black body is close to the white a screen shows (sRGB's
    /// white point, D65, is daylight at about 6500 K), so red, green and
    /// blue, each divided by their average, come out within 5 % of equal.
    /// (Not exactly equal: D65 sits slightly off the black-body curve, so a
    /// true 6500 K glow is a touch magenta, with green about 5 % low.)
    #[test]
    fn blackbody_6500k_is_near_white() {
        let rgb = blackbody_rgb(6500.0);
        let mean = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
        for c in rgb {
            assert!((c / mean - 1.0).abs() <= 0.05, "{rgb:?}");
        }
    }

    /// Cooler bodies are redder: at a bulb's 2800 K red is the strongest
    /// channel and blue the weakest, and at 1600 K there is even less blue
    /// and green relative to red.
    #[test]
    fn cooler_is_redder() {
        let warm = blackbody_rgb(2800.0);
        let dull = blackbody_rgb(1600.0);
        assert_eq!(warm[0], 1.0);
        assert!(warm[1] < 1.0 && warm[2] < warm[1]);
        assert!(dull[1] < warm[1] && dull[2] < warm[2]);
    }

    /// Nonsense temperatures give black rather than NaN.
    #[test]
    fn non_physical_temperatures_are_black() {
        assert_eq!(blackbody_rgb(0.0), [0.0; 3]);
        assert_eq!(blackbody_rgb(f64::NAN), [0.0; 3]);
    }

    /// A hotter body is brighter at every wavelength, so its XYZ sum grows
    /// on all three axes; and a hotter body's light is bluer, so Z (roughly
    /// "blue") grows relative to X (roughly "red").
    #[test]
    fn integrate_xyz_grows_and_blues_with_temperature() {
        let cool = integrate_xyz(2000.0);
        let hot = integrate_xyz(4000.0);
        for k in 0..3 {
            assert!(cool[k] > 0.0 && hot[k] > cool[k], "{cool:?} {hot:?}");
        }
        assert!(hot[2] / hot[0] > cool[2] / cool[0]);
    }

    /// Normalising keeps the ratios and makes the brightest channel 1:
    /// (2, 1, 0.5) becomes (1, 0.5, 0.25).
    #[test]
    fn normalise_to_peak_scales_brightest_to_one() {
        assert_eq!(normalise_to_peak([2.0, 1.0, 0.5]), [1.0, 0.5, 0.25]);
        assert_eq!(normalise_to_peak([0.1, 0.4, 0.2]), [0.25, 1.0, 0.5]);
    }

    /// Black, or a colour with an infinite channel, normalises to black
    /// instead of producing NaN.
    #[test]
    fn normalise_to_peak_handles_black_and_infinity() {
        assert_eq!(normalise_to_peak([0.0; 3]), [0.0; 3]);
        assert_eq!(normalise_to_peak([f64::INFINITY, 1.0, 0.0]), [0.0; 3]);
    }

    /// Wien's displacement law: a black body's spectrum peaks at
    /// `λ = 2.898e-3 m·K / T`, so a 5000 K body peaks near 580 nm, brighter
    /// there than 40 nm either side. A hotter body is brighter everywhere.
    #[test]
    fn planck_relative_peaks_where_wien_says() {
        let peak = planck_relative(580.0, 5000.0);
        assert!(peak > planck_relative(540.0, 5000.0));
        assert!(peak > planck_relative(620.0, 5000.0));
        assert!(planck_relative(580.0, 6000.0) > peak);
    }

    /// The eye's brightness response ȳ peaks at about 1.0 near 555 nm
    /// (green); blue's z̄ is nearly zero in the red at 650 nm; and red's x̄
    /// peaks at about 1.06 near 600 nm.
    #[test]
    fn cie_xyz_bar_matches_the_standard_observer() {
        let [_, y, _] = cie_xyz_bar(555.0);
        assert!((y - 1.0).abs() < 0.01, "y = {y}");
        let [_, _, z] = cie_xyz_bar(650.0);
        assert!(z < 0.01, "z = {z}");
        let [x, _, _] = cie_xyz_bar(600.0);
        assert!((x - 1.06).abs() < 0.02, "x = {x}");
    }

    /// sRGB's white point is D65, whose XYZ is (0.9505, 1.0, 1.089): the
    /// matrix maps it to equal red, green and blue of 1.0 (to 1e-3).
    #[test]
    fn xyz_to_linear_srgb_maps_d65_to_white() {
        let rgb = xyz_to_linear_srgb([0.9505, 1.0, 1.089]);
        for c in rgb {
            assert!((c - 1.0).abs() < 1e-3, "{rgb:?}");
        }
        assert_eq!(xyz_to_linear_srgb([0.0; 3]), [0.0; 3]);
    }

    /// Band fractions over any partition of `[0, ∞)` must sum to `1.0` within
    /// `±1e-6`, and `fraction_below + fraction_above` must sum to `1.0` at
    /// every wavelength and temperature.
    #[test]
    fn band_fractions_sum_to_one() {
        let edges = [0.0, 380.0, 780.0, 2700.0, 10_000.0, 50_000.0, f64::INFINITY];
        for kelvin in [300.0, 1900.0, 2800.0, 5778.0, 12_000.0] {
            let mut total = 0.0;
            for pair in edges.windows(2) {
                let frac = band_fraction(kelvin, pair[0], pair[1]).unwrap();
                assert!(
                    (0.0..=1.0).contains(&frac),
                    "T={kelvin}, band {:?} gave {frac}",
                    pair
                );
                total += frac;
            }
            assert!(
                (total - 1.0).abs() <= 1e-6,
                "T={kelvin}: partition summed to {total}"
            );

            for cutoff in [380.0, 780.0, 2700.0, 25_000.0] {
                let below = fraction_below(kelvin, cutoff).unwrap();
                let above = fraction_above(kelvin, cutoff).unwrap();
                assert!(
                    (below + above - 1.0).abs() <= 1e-12,
                    "T={kelvin}, λ={cutoff}: {below} + {above}"
                );
            }
        }
    }

    /// The fraction of total emitted blackbody power below Wien's peak
    /// wavelength `λ_max = WIEN_DISPLACEMENT_NM_K / T` is the universal
    /// constant `0.250055 ± 0.001` at every temperature.
    #[test]
    fn band_fraction_below_wien_peak() {
        for kelvin in [300.0, 1900.0, 2800.0, 5778.0, 15_000.0] {
            let lambda_max = WIEN_DISPLACEMENT_NM_K / kelvin;
            let below = fraction_below(kelvin, lambda_max).unwrap();
            let band = band_fraction(kelvin, 0.0, lambda_max).unwrap();
            assert!(
                (below - 0.250_055).abs() <= 0.001,
                "T={kelvin}: below Wien peak was {below}"
            );
            assert!(
                (band - below).abs() <= 1e-12,
                "T={kelvin}: band_fraction(0, λ_max)={band} != fraction_below={below}"
            );
        }
    }

    /// Long-wave absorber examples from the doc comment: soda-lime glass opaque
    /// above 2700 nm absorbs about 16 % of a 2800 K tungsten filament's output
    /// and over 99.9 % of 300 K room-temperature thermal radiation; small-x and
    /// large-x series agree smoothly across `x = 1`, and long-wave bands avoid
    /// cancellation.
    #[test]
    fn fraction_above_matches_glass_absorber_examples() {
        let tungsten_absorbed = fraction_above(2800.0, 2700.0).unwrap();
        assert!(
            (tungsten_absorbed - 0.163).abs() <= 0.01,
            "2800 K above 2700 nm expected ~16 %, got {tungsten_absorbed}"
        );
        let room_absorbed = fraction_above(300.0, 2700.0).unwrap();
        assert!(
            room_absorbed > 0.999,
            "300 K above 2700 nm expected > 99.9 %, got {room_absorbed}"
        );

        // Continuity across the x = 1 branch boundary between Bernoulli and
        // exponential series.
        let tail_at_one = planck_tail_small_x(1.0);
        let cdf_at_one = planck_cdf_large_x(1.0);
        assert!(
            (tail_at_one + cdf_at_one - 1.0).abs() <= 1e-12,
            "x=1 branch mismatch: {tail_at_one} + {cdf_at_one}"
        );

        // Both endpoints in the x < 1 long-wavelength tail (e.g. 5000 K, 5000..10000 nm).
        let ir_band = band_fraction(5000.0, 5000.0, 10_000.0).unwrap();
        let ir_diff =
            fraction_above(5000.0, 5000.0).unwrap() - fraction_above(5000.0, 10_000.0).unwrap();
        assert!(ir_band > 0.0 && (ir_band - ir_diff).abs() <= 1e-14);
    }

    /// Invalid temperatures or wavelengths return `ColourError::InvalidParameter`
    /// rather than NaN, while boundary inputs (`0.0`, `f64::INFINITY`, equal
    /// bounds, and tiny wavelengths) return exact finite limits.
    #[test]
    fn band_fraction_refuses_invalid_inputs() {
        for bad_t in [0.0, -300.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                fraction_below(bad_t, 550.0),
                Err(ColourError::InvalidParameter("temperature"))
            );
            assert_eq!(
                fraction_above(bad_t, 550.0),
                Err(ColourError::InvalidParameter("temperature"))
            );
            assert_eq!(
                band_fraction(bad_t, 380.0, 780.0),
                Err(ColourError::InvalidParameter("temperature"))
            );
        }
        for bad_cutoff in [-1.0, f64::NAN, f64::NEG_INFINITY] {
            assert_eq!(
                fraction_below(2800.0, bad_cutoff),
                Err(ColourError::InvalidParameter("cutoff wavelength"))
            );
            assert_eq!(
                fraction_above(2800.0, bad_cutoff),
                Err(ColourError::InvalidParameter("cutoff wavelength"))
            );
        }
        for bad_lo in [-10.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                band_fraction(2800.0, bad_lo, 780.0),
                Err(ColourError::InvalidParameter("lower wavelength"))
            );
        }
        assert_eq!(
            band_fraction(2800.0, 780.0, 380.0),
            Err(ColourError::InvalidParameter("upper wavelength"))
        );
        assert_eq!(
            band_fraction(2800.0, 380.0, f64::NAN),
            Err(ColourError::InvalidParameter("upper wavelength"))
        );

        assert_eq!(fraction_below(2800.0, 0.0), Ok(0.0));
        assert_eq!(fraction_below(2800.0, f64::INFINITY), Ok(1.0));
        assert_eq!(fraction_above(2800.0, 0.0), Ok(1.0));
        assert_eq!(fraction_above(2800.0, f64::INFINITY), Ok(0.0));
        assert_eq!(band_fraction(2800.0, 500.0, 500.0), Ok(0.0));
        assert_eq!(fraction_below(2800.0, 1e-300), Ok(0.0));
        assert_eq!(fraction_above(2800.0, 1e-300), Ok(1.0));
    }
}
