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
//! - C. Wyman, P.-P. Sloan, P. Shirley, "Simple Analytic Approximations to
//!   the CIE XYZ Color Matching Functions", Journal of Computer Graphics
//!   Techniques 2(2), 2013 (the multi-lobe Gaussian fit used here).
//! - IEC 61966-2-1 (sRGB): the XYZ → linear sRGB matrix.

use simbiguity_math::float;

/// Planck's constant × speed of light / Boltzmann's constant (the second
/// radiation constant `c₂ = hc/k`), in metre-kelvin.
const C2: f64 = 1.438_776_877e-2;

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
}
