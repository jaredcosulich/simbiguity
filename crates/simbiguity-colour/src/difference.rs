//! "Do these two look the same?": CIELAB, ΔE 2000 and the adapted eye.
//!
//! XYZ says what the eye's three signals are, but equal steps in XYZ do
//! not *look* equal: the eye is far more sensitive to a change in a dark
//! grey than in a bright yellow. **CIELAB** ([`Lab`]) re-shapes XYZ so that
//! distances roughly match what people see:
//!
//! - `L*`: lightness, 0 (black) to 100 (the white of the paper);
//! - `a*`: green (negative) to red (positive);
//! - `b*`: blue (negative) to yellow (positive).
//!
//! Lab is always measured against a **white**: the colour a perfect white
//! surface has under the same light. That is the eye's adaptation: a white
//! page looks white by candlelight and by daylight, even though the light
//! from it is orange in one and blue-ish in the other.
//!
//! **ΔE 2000** ([`delta_e_2000`]) is the CIE's best formula for how
//! different two colours look. The usual reading:
//!
//! | ΔE₀₀ | What a person sees |
//! |---|---|
//! | below 1 | no difference |
//! | 1 – 2 | a difference only a trained eye sees side by side |
//! | 2 – 5 | a noticeable difference |
//! | above 5 | obviously different colours |
//!
//! A **chromatic adaptation transform** ([`adapt`]) predicts the colour a
//! surface seen under one light should be shown at on a screen whose white
//! is another, the way the eye re-balances. This crate uses the Bradford
//! transform, the one used by ICC colour management.

use simbiguity_math::float;

use crate::cie::{surface_xyz, white_point, Xyz};
use crate::error::ColourError;
use crate::spectrum::Spectrum;

/// A colour in CIELAB, relative to a white.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lab {
    /// Lightness `L*`, 0 (black) to 100 (the reference white).
    pub l: f64,
    /// Green (−) to red (+), `a*`.
    pub a: f64,
    /// Blue (−) to yellow (+), `b*`.
    pub b: f64,
}

/// `t^(1/3)` above the small threshold, a straight line below it, as the
/// CIE defines CIELAB (so very dark colours do not produce a cliff).
fn lab_f(t: f64) -> f64 {
    const D: f64 = 6.0 / 29.0;
    if t > D * D * D {
        cbrt(t)
    } else {
        t / (3.0 * D * D) + 4.0 / 29.0
    }
}

/// The cube root of a positive number.
fn cbrt(t: f64) -> f64 {
    float::exp(float::ln(t) / 3.0)
}

impl Lab {
    /// A Lab colour from its three numbers.
    pub const fn new(l: f64, a: f64, b: f64) -> Lab {
        Lab { l, a, b }
    }

    /// The CIELAB coordinates of `xyz` seen by an eye adapted to `white`
    /// (CIE 15:2004):
    ///
    /// ```text
    /// L* = 116 f(Y/Yn) − 16    a* = 500 (f(X/Xn) − f(Y/Yn))    b* = 200 (f(Y/Yn) − f(Z/Zn))
    /// ```
    pub fn from_xyz(xyz: Xyz, white: Xyz) -> Lab {
        let fx = lab_f(xyz.x / white.x);
        let fy = lab_f(xyz.y / white.y);
        let fz = lab_f(xyz.z / white.z);
        Lab::new(116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
    }

    /// Chroma `C* = √(a*² + b*²)`: how far from grey.
    pub fn chroma(self) -> f64 {
        float::sqrt(self.a * self.a + self.b * self.b)
    }
}

/// How a surface of reflectance `reflectance` looks under `light`, in
/// CIELAB, to an eye adapted to that light (white = a perfect white
/// surface under the same light). Fails with
/// [`ColourError::NoLight`] for a light with no visible light.
pub fn lab_under(reflectance: &Spectrum, light: &Spectrum) -> Result<Lab, ColourError> {
    let white = white_point(light)?;
    Ok(Lab::from_xyz(surface_xyz(reflectance, light)?, white))
}

/// How different two surfaces look side by side under `light`: ΔE₀₀
/// between their [`lab_under`] colours.
pub fn difference_under(
    first: &Spectrum,
    second: &Spectrum,
    light: &Spectrum,
) -> Result<f64, ColourError> {
    Ok(delta_e_2000(
        lab_under(first, light)?,
        lab_under(second, light)?,
    ))
}

/// The hue angle of `(a, b)` in degrees, `0..360` (0 for grey).
fn hue_degrees(b: f64, a: f64) -> f64 {
    if a == 0.0 && b == 0.0 {
        return 0.0;
    }
    let h = float::atan2(b, a).to_degrees();
    if h < 0.0 {
        h + 360.0
    } else {
        h
    }
}

/// `x⁷`, used by the chroma weighting in ΔE 2000.
fn pow7(x: f64) -> f64 {
    let x2 = x * x;
    x2 * x2 * x2 * x
}

/// How different two colours look, by the CIEDE2000 formula (CIE 142-2001),
/// with the standard weights `kL = kC = kH = 1`.
///
/// It is ΔE*ab (straight-line distance in Lab) with corrections that make
/// it match what people actually see: lightness differences matter less
/// in very light and very dark colours, chroma differences less in vivid
/// ones, and blues get a rotation term. The implementation follows
/// Sharma, Wu & Dalal (2005), whose published test pairs are in this
/// module's tests.
pub fn delta_e_2000(first: Lab, second: Lab) -> f64 {
    let (l1, a1, b1) = (first.l, first.a, first.b);
    let (l2, a2, b2) = (second.l, second.a, second.b);
    let c_bar = (float::sqrt(a1 * a1 + b1 * b1) + float::sqrt(a2 * a2 + b2 * b2)) / 2.0;
    let c7 = pow7(c_bar);
    let g = 0.5 * (1.0 - float::sqrt(c7 / (c7 + pow7(25.0))));
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = float::sqrt(a1p * a1p + b1 * b1);
    let c2p = float::sqrt(a2p * a2p + b2 * b2);
    let h1p = hue_degrees(b1, a1p);
    let h2p = hue_degrees(b2, a2p);

    let dl = l2 - l1;
    let dc = c2p - c1p;
    let dh_angle = if c1p * c2p == 0.0 {
        0.0
    } else {
        let d = h2p - h1p;
        if d > 180.0 {
            d - 360.0
        } else if d < -180.0 {
            d + 360.0
        } else {
            d
        }
    };
    let dh = 2.0 * float::sqrt(c1p * c2p) * float::sin((dh_angle / 2.0).to_radians());

    let l_bar = (l1 + l2) / 2.0;
    let cp_bar = (c1p + c2p) / 2.0;
    let h_bar = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if float::abs(h1p - h2p) <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let cos_deg = |d: f64| float::cos(d.to_radians());
    let t = 1.0 - 0.17 * cos_deg(h_bar - 30.0)
        + 0.24 * cos_deg(2.0 * h_bar)
        + 0.32 * cos_deg(3.0 * h_bar + 6.0)
        - 0.20 * cos_deg(4.0 * h_bar - 63.0);
    let x = (h_bar - 275.0) / 25.0;
    let d_theta = 30.0 * float::exp(-(x * x));
    let cp7 = pow7(cp_bar);
    let r_c = 2.0 * float::sqrt(cp7 / (cp7 + pow7(25.0)));
    let l50 = (l_bar - 50.0) * (l_bar - 50.0);
    let s_l = 1.0 + 0.015 * l50 / float::sqrt(20.0 + l50);
    let s_c = 1.0 + 0.045 * cp_bar;
    let s_h = 1.0 + 0.015 * cp_bar * t;
    let r_t = -float::sin((2.0 * d_theta).to_radians()) * r_c;

    let (tl, tc, th) = (dl / s_l, dc / s_c, dh / s_h);
    float::sqrt(tl * tl + tc * tc + th * th + r_t * tc * th)
}

/// The Bradford cone-response matrix (Lam 1985), XYZ → "sharpened" cone
/// signals ρ, γ, β.
const BRADFORD: [[f64; 3]; 3] = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];

/// The inverse of [`BRADFORD`].
const BRADFORD_INV: [[f64; 3]; 3] = [
    [0.986_993, -0.147_054, 0.159_963],
    [0.432_305, 0.518_360, 0.049_291],
    [-0.008_529, 0.040_043, 0.968_487],
];

fn mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// The colour `xyz`, seen by an eye adapted to `from_white`, as it should
/// be shown to an eye adapted to `to_white` (the Bradford transform, a
/// von Kries scaling of sharpened cone signals).
///
/// This is how a photo taken by lamplight is "white balanced": with
/// `from_white` the lamp's white and `to_white` D65, the lamp's white
/// page comes out exactly as the screen's white.
pub fn adapt(xyz: Xyz, from_white: Xyz, to_white: Xyz) -> Xyz {
    let src = mul(&BRADFORD, from_white.to_array());
    let dst = mul(&BRADFORD, to_white.to_array());
    let mut cone = mul(&BRADFORD, xyz.to_array());
    for k in 0..3 {
        cone[k] *= if src[k] != 0.0 { dst[k] / src[k] } else { 1.0 };
    }
    let [x, y, z] = mul(&BRADFORD_INV, cone);
    Xyz::new(x, y, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Published test pairs for CIEDE2000 (Sharma, Wu & Dalal 2005,
    /// Table 1): implementations commonly get the hue-angle wrap wrong,
    /// and these pairs catch it. Each answer to 4 decimal places.
    #[test]
    fn delta_e_2000_matches_the_published_test_pairs() {
        let cases = [
            ((50.0, 2.6772, -79.7751), (50.0, 0.0, -82.7485), 2.0425),
            ((50.0, 3.1571, -77.2803), (50.0, 0.0, -82.7485), 2.8615),
            ((50.0, -1.3802, -84.2814), (50.0, 0.0, -82.7485), 1.0000),
            ((50.0, 2.49, -0.001), (50.0, -2.49, 0.0009), 7.1792),
            ((50.0, 2.5, 0.0), (73.0, 25.0, -18.0), 27.1492),
            ((50.0, 2.5, 0.0), (50.0, 3.1736, 0.5854), 1.0000),
        ];
        for ((l1, a1, b1), (l2, a2, b2), want) in cases {
            let got = delta_e_2000(Lab::new(l1, a1, b1), Lab::new(l2, a2, b2));
            assert!((got - want).abs() < 1e-4, "{got} vs {want}");
        }
    }

    /// A colour is no different from itself, and the difference is the
    /// same whichever way round you ask.
    #[test]
    fn delta_e_2000_is_zero_for_a_match_and_symmetric() {
        let a = Lab::new(40.0, 20.0, -10.0);
        let b = Lab::new(45.0, 15.0, -5.0);
        assert_eq!(delta_e_2000(a, a), 0.0);
        assert!((delta_e_2000(a, b) - delta_e_2000(b, a)).abs() < 1e-12);
    }

    /// The reference white itself is L* = 100, a* = b* = 0, under any
    /// light; and a surface reflecting 18 % (the photographer's grey card)
    /// is L* ≈ 49.5, close to "middle grey".
    #[test]
    fn lab_of_white_and_grey() {
        let white = white_point(&Spectrum::d65()).unwrap();
        let lab = Lab::from_xyz(white, white);
        assert!((lab.l - 100.0).abs() < 1e-9 && lab.a.abs() < 1e-9 && lab.b.abs() < 1e-9);
        let grey = Xyz::new(0.18 * white.x, 0.18, 0.18 * white.z);
        let g = Lab::from_xyz(grey, white);
        assert!((g.l - 49.496).abs() < 1e-3, "{}", g.l);
        assert!(g.chroma() < 1e-9);
    }

    /// Adapting the tungsten bulb's white to daylight's gives daylight's
    /// white exactly (to 1e-4): an adapted eye sees a white page as white.
    #[test]
    fn bradford_maps_white_to_white() {
        let a = white_point(&Spectrum::illuminant_a()).unwrap();
        let d = white_point(&Spectrum::d65()).unwrap();
        let out = adapt(a, a, d);
        for (got, want) in out.to_array().iter().zip(d.to_array()) {
            assert!((got - want).abs() < 1e-4, "{out:?} vs {d:?}");
        }
    }

    /// The Bradford matrix and its printed inverse multiply to the
    /// identity (to 1e-5).
    #[test]
    fn bradford_inverse_is_the_inverse() {
        for col in 0..3 {
            let mut e = [0.0; 3];
            e[col] = 1.0;
            let back = mul(&BRADFORD_INV, mul(&BRADFORD, e));
            for row in 0..3 {
                assert!((back[row] - e[row]).abs() < 1e-5, "{back:?}");
            }
        }
    }
}
