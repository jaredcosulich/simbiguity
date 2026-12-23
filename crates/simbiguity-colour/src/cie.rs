//! From a spectrum to three numbers: the CIE 1931 standard observer.
//!
//! The eye has three kinds of cone, so any light, however complicated its
//! spectrum, reaches the brain as just three signals. In 1931 the CIE
//! measured how strongly an average observer's colour vision responds to
//! each wavelength and wrote it down as three curves, the
//! **colour-matching functions** x̄, ȳ and z̄. Multiply a spectrum by each
//! curve and add up over all wavelengths, and you get its **tristimulus
//! values** X, Y and Z ([`Xyz`]):
//!
//! ```text
//! X = Σ S(λ)·x̄(λ)·Δλ      Y = Σ S(λ)·ȳ(λ)·Δλ      Z = Σ S(λ)·z̄(λ)·Δλ
//! ```
//!
//! `Y` is brightness as the eye judges it (luminance); `X` and `Z` carry
//! the hue. Two lights with the same X, Y and Z look identical, whatever
//! their spectra.
//!
//! For a surface, the light reaching the eye is the lamp's spectrum times
//! the surface's reflectance. Its XYZ is divided by the lamp's own `Y`, so
//! a perfect white surface has `Y = 1` under any lamp
//! ([`surface_xyz`]).
//!
//! The chromaticity `(x, y) = (X, Y) / (X + Y + Z)` ([`Xyz::chromaticity`])
//! drops brightness and keeps only "which colour": daylight D65 sits at
//! (0.3127, 0.3290), a tungsten bulb at (0.4476, 0.4074).
//!
//! Finally a fixed matrix turns XYZ into the linear red, green and blue a
//! screen mixes ([`Xyz::to_linear_srgb`]), and the sRGB curve encodes that
//! for an 8-bit pixel ([`encode_srgb`]).

use simbiguity_math::float;

use crate::error::ColourError;
use crate::spectrum::{Spectrum, SAMPLES, START_NM, STEP_NM};
use crate::tables;

/// The colour-matching functions `[x̄, ȳ, z̄]` at sample `i` (wavelength
/// [`Spectrum::wavelength`]`(i)`), from the CIE 1931 2° table.
pub fn colour_matching(i: usize) -> [f64; 3] {
    tables::CMF_1931[i.min(SAMPLES - 1)]
}

/// Evaluates the CIE 1931 2° colour-matching functions `[x̄, ȳ, z̄]` at
/// wavelength `nm` by linear interpolation of the 5 nm table (clamped outside
/// 380–780 nm).
pub fn cmf_at(nm: f64) -> [f64; 3] {
    let t = (nm - START_NM) / STEP_NM;
    if t.is_nan() || t <= 0.0 {
        return colour_matching(0);
    }
    let last = SAMPLES - 1;
    if t >= last as f64 {
        return colour_matching(last);
    }
    let i = float::floor(t) as usize;
    let f = t - i as f64;
    let a = colour_matching(i);
    let b = colour_matching(i + 1);
    [
        a[0] * (1.0 - f) + b[0] * f,
        a[1] * (1.0 - f) + b[1] * f,
        a[2] * (1.0 - f) + b[2] * f,
    ]
}

/// CIE tristimulus values: what the standard observer's three colour
/// signals make of a light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xyz {
    /// Mostly "red-ish" response (with a little blue).
    pub x: f64,
    /// Luminance: brightness as the eye sees it.
    pub y: f64,
    /// Mostly "blue" response.
    pub z: f64,
}

impl Xyz {
    /// Tristimulus values from their three numbers.
    pub const fn new(x: f64, y: f64, z: f64) -> Xyz {
        Xyz { x, y, z }
    }

    /// The three numbers as an array `[X, Y, Z]`.
    pub const fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    /// The chromaticity `(x, y)`: the colour with its brightness divided
    /// out. Black has no chromaticity and gives `(0, 0)`.
    pub fn chromaticity(self) -> (f64, f64) {
        let sum = self.x + self.y + self.z;
        if sum > 0.0 && sum.is_finite() {
            (self.x / sum, self.y / sum)
        } else {
            (0.0, 0.0)
        }
    }

    /// Every component divided by `Y`, so this light's brightness is 1.
    /// Black stays black.
    pub fn normalised(self) -> Xyz {
        if self.y > 0.0 && self.y.is_finite() {
            Xyz::new(self.x / self.y, 1.0, self.z / self.y)
        } else {
            Xyz::new(0.0, 0.0, 0.0)
        }
    }

    /// Linear sRGB (D65 white) from XYZ, with the IEC 61966-2-1 matrix.
    /// D65 white with `Y = 1` gives `(1, 1, 1)`. Colours outside what a
    /// screen can show come out below 0 or above 1; they are not clipped
    /// here.
    pub fn to_linear_srgb(self) -> [f64; 3] {
        let Xyz { x, y, z } = self;
        [
            3.2406 * x - 1.5372 * y - 0.4986 * z,
            -0.9689 * x + 1.8758 * y + 0.0415 * z,
            0.0557 * x - 0.2040 * y + 1.0570 * z,
        ]
    }

    /// XYZ from linear sRGB: the inverse of [`Xyz::to_linear_srgb`]
    /// (IEC 61966-2-1).
    pub fn from_linear_srgb([r, g, b]: [f64; 3]) -> Xyz {
        Xyz::new(
            0.4124 * r + 0.3576 * g + 0.1805 * b,
            0.2126 * r + 0.7152 * g + 0.0722 * b,
            0.0193 * r + 0.1192 * g + 0.9505 * b,
        )
    }
}

/// The tristimulus values of a light with spectrum `light`: each
/// colour-matching function weighted by the light and summed over
/// 380–780 nm in 5 nm steps. The scale follows the spectrum's own units.
pub fn light_xyz(light: &Spectrum) -> Xyz {
    let mut xyz = [0.0; 3];
    for (i, s) in light.values.iter().enumerate() {
        let bar = tables::CMF_1931[i];
        for (sum, w) in xyz.iter_mut().zip(bar) {
            *sum += s * w;
        }
    }
    Xyz::new(xyz[0], xyz[1], xyz[2])
}

/// The colour of a surface with reflectance `reflectance` lit by `light`,
/// scaled so a perfect white reflector has `Y = 1` under the same light.
/// Fails with [`ColourError::NoLight`] when the light has no visible light.
pub fn surface_xyz(reflectance: &Spectrum, light: &Spectrum) -> Result<Xyz, ColourError> {
    let white = light_xyz(light).y;
    if !(white > 0.0 && white.is_finite()) {
        return Err(ColourError::NoLight);
    }
    let c = light_xyz(&light.product(reflectance));
    Ok(Xyz::new(c.x / white, c.y / white, c.z / white))
}

/// The white of a light: the colour of a perfect white surface under it,
/// with `Y = 1`. This is the reference CIELAB measures against.
pub fn white_point(light: &Spectrum) -> Result<Xyz, ColourError> {
    surface_xyz(&Spectrum::constant(1.0), light)
}

/// Encodes one linear channel with the sRGB transfer curve (IEC 61966-2-1)
/// for display: a straight line near black, then a 1/2.4 power. Input is
/// clamped to `0..=1`.
pub fn encode_srgb(linear: f64) -> f64 {
    let c = if linear.is_nan() {
        0.0
    } else {
        linear.clamp(0.0, 1.0)
    };
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::exp(float::ln(c) / 2.4) - 0.055
    }
}

/// Decodes one sRGB-encoded channel (`0..=1`) back to linear light: the
/// inverse of [`encode_srgb`].
pub fn decode_srgb(encoded: f64) -> f64 {
    let c = if encoded.is_nan() {
        0.0
    } else {
        encoded.clamp(0.0, 1.0)
    };
    if c <= 0.040_45 {
        c / 12.92
    } else {
        float::exp(2.4 * float::ln((c + 0.055) / 1.055))
    }
}

/// A linear sRGB colour as the three 8-bit numbers a web page or image
/// file stores: clipped to the screen's range, sRGB-encoded and rounded.
pub fn to_srgb8(linear: [f64; 3]) -> [u8; 3] {
    linear.map(|c| float::round(encode_srgb(c) * 255.0) as u8)
}

pub use crate::cct::{cct_mccamy, duv};

#[cfg(test)]
mod tests {
    use super::*;

    /// The CIE white point of daylight: D65's chromaticity is
    /// x = 0.3127 (to ±0.0005), as printed in every colour-science text.
    #[test]
    fn d65_white_point_x() {
        let (x, _) = light_xyz(&Spectrum::d65()).chromaticity();
        assert!((x - 0.3127).abs() <= 0.0005, "x = {x}");
    }

    /// …and y = 0.3290: the two numbers that define "white" on an sRGB
    /// screen.
    #[test]
    fn d65_white_point_y() {
        let (_, y) = light_xyz(&Spectrum::d65()).chromaticity();
        assert!((y - 0.3290).abs() <= 0.0005, "y = {y}");
    }

    /// CIE 15:2004 illuminant D50 (horizon daylight, 5003 K, ICC PCS white)
    /// matches the published chromaticity x = 0.3457, y = 0.3585 within
    /// ±0.0005 and is normalised to 100 at 560 nm.
    #[test]
    fn d50_spectrum_chromaticity_matches_cie() {
        let d50 = Spectrum::d50();
        assert!(
            (d50.values[36] - 100.0).abs() < 1e-9,
            "560 nm = {}",
            d50.values[36]
        );
        let (x, y) = light_xyz(&d50).chromaticity();
        assert!(
            (x - 0.3457).abs() <= 0.0005,
            "D50 x = {x} (expected 0.3457 ± 0.0005)"
        );
        assert!(
            (y - 0.3585).abs() <= 0.0005,
            "D50 y = {y} (expected 0.3585 ± 0.0005)"
        );
    }

    /// A tungsten bulb (CIE illuminant A) sits at x = 0.4476: far towards
    /// orange from daylight's 0.3127.
    #[test]
    fn illuminant_a_x() {
        let (x, _) = light_xyz(&Spectrum::illuminant_a()).chromaticity();
        assert!((x - 0.4476).abs() <= 0.0005, "x = {x}");
    }

    /// …and y = 0.4074.
    #[test]
    fn illuminant_a_y() {
        let (_, y) = light_xyz(&Spectrum::illuminant_a()).chromaticity();
        assert!((y - 0.4074).abs() <= 0.0005, "y = {y}");
    }

    /// Illuminant A *is* a 2856 K black body: computing Planck's law with
    /// today's constants at 2856 K lands within 0.001 of A's
    /// chromaticity. (The CIE wrote 2848 K in 1931 with an older value of
    /// c₂; the curve is the same.)
    #[test]
    fn blackbody_2856_k_matches_illuminant_a() {
        let (ax, ay) = light_xyz(&Spectrum::illuminant_a()).chromaticity();
        let (bx, by) = light_xyz(&Spectrum::blackbody(2856.0).unwrap()).chromaticity();
        let d = float::sqrt((ax - bx) * (ax - bx) + (ay - by) * (ay - by));
        let expected = 0.0;
        assert!((d - expected).abs() <= 0.001, "distance {d}");
    }

    /// sRGB is built on D65: a perfect white page in daylight comes out
    /// as linear red = green = blue = 1 (each within 0.005).
    #[test]
    fn d65_white_is_srgb_white() {
        let rgb = white_point(&Spectrum::d65()).unwrap().to_linear_srgb();
        for c in rgb {
            assert!((c - 1.0).abs() <= 0.005, "{rgb:?}");
        }
    }

    /// The matrices to and from linear sRGB undo each other (to 1e-3, the
    /// precision of the printed coefficients), and sRGB white has Y = 1.
    #[test]
    fn srgb_matrices_round_trip() {
        let xyz = Xyz::from_linear_srgb([0.2, 0.5, 0.8]);
        let back = xyz.to_linear_srgb();
        for (a, b) in back.iter().zip([0.2, 0.5, 0.8]) {
            assert!((a - b).abs() < 1e-3, "{back:?}");
        }
        assert!((Xyz::from_linear_srgb([1.0; 3]).y - 1.0).abs() < 1e-9);
    }

    /// A surface reflecting 20 % of every wavelength is a neutral grey
    /// with Y = 0.2 under any light: the lamp's colour divides out.
    #[test]
    fn a_grey_surface_has_its_reflectance_as_luminance() {
        for light in [Spectrum::d65(), Spectrum::illuminant_a()] {
            let xyz = surface_xyz(&Spectrum::constant(0.2), &light).unwrap();
            assert!((xyz.y - 0.2).abs() < 1e-12);
        }
        let dark = Spectrum::constant(0.0);
        assert_eq!(
            surface_xyz(&Spectrum::constant(0.5), &dark),
            Err(ColourError::NoLight)
        );
    }

    /// The sRGB curve: linear 0.5 is stored as about 0.735 (188 of 255),
    /// 18 % grey as about 0.46; decoding gives the linear value back.
    #[test]
    fn srgb_encoding_round_trips() {
        assert!((encode_srgb(0.5) - 0.7354).abs() < 1e-3);
        assert_eq!(to_srgb8([0.5, 0.0, 1.0]), [188, 0, 255]);
        assert_eq!(to_srgb8([2.0, -1.0, f64::NAN]), [255, 0, 0]);
        for v in [0.001, 0.18, 0.5, 0.9] {
            assert!((decode_srgb(encode_srgb(v)) - v).abs() < 1e-9);
        }
    }

    /// Chromaticity divides brightness out: a light twice as bright has
    /// the same (x, y). Black has none and reports (0, 0).
    #[test]
    fn chromaticity_ignores_brightness() {
        let a = light_xyz(&Spectrum::d65());
        let b = light_xyz(&Spectrum::d65().scaled(2.0));
        let (ax, ay) = a.chromaticity();
        let (bx, by) = b.chromaticity();
        assert!((ax - bx).abs() < 1e-12 && (ay - by).abs() < 1e-12);
        assert_eq!(Xyz::new(0.0, 0.0, 0.0).chromaticity(), (0.0, 0.0));
        assert_eq!(a.normalised().y, 1.0);
    }

    /// The eye's brightness curve ȳ peaks at exactly 1.0 at 555 nm in the
    /// CIE table (sample 35).
    #[test]
    fn luminosity_curve_peaks_at_555_nm() {
        assert_eq!(colour_matching(35)[1], 1.0);
    }
}
