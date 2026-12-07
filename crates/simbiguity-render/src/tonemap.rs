//! From light to pixels: a physical camera's exposure and a filmic tone
//! curve.
//!
//! A real room spans a huge range of brightness. A sunlit window can be ten
//! thousand times brighter than a corner lit by one bulb, but a screen pixel
//! only goes from 0 to 1. A camera solves this in two steps, and so does
//! this module:
//!
//! 1. **Exposure** picks which slice of the range to keep. A photographer
//!    sets three dials: the aperture `N` (the f-number: how wide the lens
//!    opens), the shutter time `t` in seconds, and the sensor sensitivity
//!    ISO `S`. Together they make one number, the exposure value
//!    `EV₁₀₀ = log₂(N²/t · 100/S)` ([`ev100`]). Each +1 EV halves the light
//!    that reaches the sensor. [`crate::brdf::exposure`] turns EV₁₀₀ into
//!    the multiplier from luminance (cd/m²) to a pixel value.
//! 2. **Tone mapping** squeezes the exposed values, which can still be far
//!    above 1, into the screen's 0..1, the way film does. Shadows roll off
//!    gently (the *toe*), mid-tones stay put and highlights approach white
//!    without ever clipping hard (the *shoulder*) ([`tonemap`]).
//!
//! The tone curve is mirrored line for line in GLSL in
//! `site/js/shaders/composite.frag`; these `f64` versions are the tested
//! reference.

use simbiguity_math::float;

pub use crate::brdf::exposure;

/// The exposure value at ISO 100 for a lens at f-number `aperture`, a
/// shutter open for `shutter` seconds and a sensor at sensitivity `iso`:
/// `EV₁₀₀ = log₂(N² / t · 100 / S)`.
///
/// Worked example, the photographer's "sunny 16" rule: in bright sun,
/// f/16 at a shutter of 1/ISO seconds is a good exposure. At ISO 100 that
/// is f/16 at 1/100 s: `log₂(256 · 100) = 14.64`. Each doubling of the
/// shutter time, each doubling of the ISO and each step of √2 in the
/// f-number moves EV₁₀₀ by exactly one stop.
pub fn ev100(aperture: f64, shutter: f64, iso: f64) -> f64 {
    log2(aperture * aperture / shutter * 100.0 / iso)
}

/// `log₂ x`, from the natural logarithm.
fn log2(x: f64) -> f64 {
    float::ln(x) / core::f64::consts::LN_2
}

/// `xᵃ` for `x > 0`, and `0` for `x ≤ 0`.
fn pow(x: f64, a: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        float::exp(a * float::ln(x))
    }
}

/// How steep the tone curve is through the mid-tones. Above 1, so dark
/// tones are pushed darker (contrast) and bright ones compressed.
pub const CONTRAST: f64 = 1.5;

/// The scene value that stays where it is: 18 % grey, the photographer's
/// "middle grey", maps to 18 % on screen.
pub const MIDDLE_GREY: f64 = 0.18;

/// The point where the curve reaches one half: chosen so that
/// `filmic_curve(MIDDLE_GREY) = MIDDLE_GREY`. Solving
/// `g^c / (g^c + k^c) = g` gives `k = g · (1/g − 1)^(1/c)`.
pub fn curve_pivot() -> f64 {
    MIDDLE_GREY * pow(1.0 / MIDDLE_GREY - 1.0, 1.0 / CONTRAST)
}

/// The film-like S-curve, one channel: `x^c / (x^c + k^c)`.
///
/// It is a smooth step in *log* brightness, which is how film responds and
/// how eyes judge brightness: equal ratios of light look like equal steps.
/// It is strictly increasing (a brighter input never comes out darker), `0`
/// stays exactly `0`, and it approaches 1 without reaching it, so the
/// brightest highlights still differ a little rather than clipping flat.
pub fn filmic_curve(x: f64) -> f64 {
    let xc = pow(x, CONTRAST);
    if xc == 0.0 {
        return 0.0;
    }
    xc / (xc + pow(curve_pivot(), CONTRAST))
}

/// The AgX "inset" matrix (Troy Sobotka's AgX, as fitted by Benjamin
/// Wrensch). Each row sums to 1, so greys stay grey; colours are pulled a
/// little toward grey *before* the curve, so a saturated light fades
/// smoothly to white as it gets brighter instead of drifting in hue.
pub const AGX_INSET: [[f64; 3]; 3] = [
    [0.842479062253094, 0.0784335999999992, 0.0792237451477643],
    [0.0423282422610123, 0.878468636469772, 0.0791661274605434],
    [0.0423756549057051, 0.0784336, 0.879142973793104],
];

/// The inverse of [`AGX_INSET`]: restores the colours' saturation after
/// the curve.
pub const AGX_OUTSET: [[f64; 3]; 3] = [
    [1.19687900512017, -0.0980208811401368, -0.0990297440797205],
    [-0.0528968517574562, 1.15190312990417, -0.0989611768448433],
    [-0.0529716355144438, -0.0980434501171241, 1.15107367264116],
];

fn mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    let row = |r: &[f64; 3]| r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
    [row(&m[0]), row(&m[1]), row(&m[2])]
}

/// Tone-maps one exposed, linear RGB colour to display-linear `0..=1`:
/// inset, [`filmic_curve`] on each channel, outset, clamp.
///
/// The published outset's rows sum to 1 only to four decimals (the blue
/// row to 1.000057), so each channel is divided by its row's sum: a grey
/// then comes out exactly as [`filmic_curve`] says, below 1, instead of
/// creeping past white and being clamped flat.
///
/// The result is still linear light; [`srgb_encode`] turns it into the
/// values a screen expects.
pub fn tonemap(rgb: [f64; 3]) -> [f64; 3] {
    let inset = mul(&AGX_INSET, rgb);
    let curved = inset.map(filmic_curve);
    let out = mul(&AGX_OUTSET, curved);
    let sums = mul(&AGX_OUTSET, [1.0; 3]);
    [0, 1, 2].map(|c| (out[c] / sums[c]).clamp(0.0, 1.0))
}

/// Krzysztof Narkowicz's fit of the ACES film curve, applied to each
/// channel independently: `x(2.51x + 0.03) / (x(2.43x + 0.59) + 0.14)`,
/// clamped to 1.
///
/// Not used for rendering. It is kept as the comparison that chose
/// [`tonemap`]: applying a curve to R, G and B separately bends hues as
/// the light gets brighter (an orange flame turns yellow), and this one
/// bends them about twice as much as the AgX-style curve does.
pub fn aces_fitted(x: f64) -> f64 {
    let x = x.max(0.0);
    (x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14)).min(1.0)
}

/// Linear light `0..=1` → the sRGB-encoded value a screen expects: a short
/// straight segment near black, then a 1/2.4 power curve. Screens and eyes
/// are both non-linear, and this encoding spends the 256 levels of an
/// 8-bit pixel where eyes can tell them apart.
pub fn srgb_encode(linear: f64) -> f64 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * pow(c, 1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Hue, in degrees, of an RGB colour (the H of HSV).
    fn hue(c: [f64; 3]) -> f64 {
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        let d = max - min;
        if d <= 0.0 {
            return 0.0;
        }
        let h = if max == c[0] {
            ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if max == c[1] {
            (c[2] - c[0]) / d + 2.0
        } else {
            (c[0] - c[1]) / d + 4.0
        };
        h * 60.0
    }

    /// Smallest angle between two hues, in degrees.
    fn hue_gap(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    /// The photographer's "sunny 16" rule as a worked example: f/16 at
    /// 1/100 s and ISO 100 is EV₁₀₀ = log₂(16² · 100) = log₂(25 600) ≈ 14.644.
    #[test]
    fn ev100_sunny_sixteen() {
        let ev = ev100(16.0, 1.0 / 100.0, 100.0);
        assert!(close(ev, 14.644, 1e-3), "{ev}");
    }

    /// Every dial moves exposure by whole stops: doubling the shutter time
    /// or the ISO lets in twice the light (one EV lower), and closing the
    /// aperture by a factor of √2 halves it (one EV higher).
    #[test]
    fn each_dial_is_worth_one_stop() {
        let base = ev100(8.0, 1.0 / 125.0, 100.0);
        assert!(close(ev100(8.0, 2.0 / 125.0, 100.0), base - 1.0, 1e-9));
        assert!(close(ev100(8.0, 1.0 / 125.0, 200.0), base - 1.0, 1e-9));
        let n = 8.0 * core::f64::consts::SQRT_2;
        assert!(close(ev100(n, 1.0 / 125.0, 100.0), base + 1.0, 1e-9));
    }

    /// The tone curve never makes a brighter input darker: sampled from 0
    /// to 10 000 (from black to far past a sunlit window), each grey comes
    /// out strictly brighter than the one before, on every channel. A
    /// curve that clipped to a flat 1 would fail here.
    #[test]
    fn tonemap_is_monotonic() {
        let mut prev = tonemap([0.0; 3]);
        let mut x = 1e-4;
        let mut samples = 0;
        while x <= 1e4 {
            let y = tonemap([x; 3]);
            for c in 0..3 {
                assert!(y[c] > prev[c], "channel {c} at {x}: {} ≤ {}", y[c], prev[c]);
            }
            prev = y;
            x *= 1.05;
            samples += 1;
        }
        assert!(samples > 300);
    }

    /// No light in, no light out: black stays exactly black, through the
    /// tone curve and the sRGB encoding both.
    #[test]
    fn tonemap_black_stays_black() {
        let y = tonemap([0.0; 3]);
        for c in y {
            assert!(c.abs() <= 1e-6, "{c}");
        }
        assert_eq!(srgb_encode(y[0]), 0.0);
    }

    /// The curve is pinned at middle grey (18 % in, 18 % out, so a
    /// correctly exposed scene keeps its mid-tones), compresses everything
    /// brighter, and is still below 1 at 100× middle grey.
    #[test]
    fn filmic_curve_keeps_middle_grey() {
        assert!(close(filmic_curve(MIDDLE_GREY), MIDDLE_GREY, 1e-12));
        let one = filmic_curve(1.0);
        assert!(one > 0.7 && one < 0.8, "{one}");
        let bright = filmic_curve(18.0);
        assert!(bright > 0.99 && bright < 1.0, "{bright}");
    }

    /// A grey stays grey: the inset matrix's rows sum to one, so equal R, G
    /// and B stay equal through it, and the outset matrix undoes the inset
    /// (their product is the identity to six decimal places).
    #[test]
    fn agx_matrices_keep_grey_and_invert() {
        for row in AGX_INSET {
            assert!(close(row.iter().sum::<f64>(), 1.0, 1e-3));
        }
        for (i, row) in AGX_INSET.iter().enumerate() {
            for j in 0..3 {
                let p: f64 = row.iter().zip(&AGX_OUTSET).map(|(a, o)| a * o[j]).sum();
                let want = if i == j { 1.0 } else { 0.0 };
                assert!(close(p, want, 1e-6), "({i},{j}) = {p}");
            }
        }
        let g = tonemap([0.5; 3]);
        assert!(close(g[0], g[1], 1e-4) && close(g[1], g[2], 1e-4), "{g:?}");
    }

    /// Why AgX and not the ACES fit: saturated orange, blue, pink and green
    /// lights are brightened from dim to well past white point, and the
    /// hue each comes out with is compared with its true hue. The ACES fit,
    /// bending R, G and B separately, drifts by up to ~16°; the AgX-style
    /// curve drifts by roughly half as much for every colour.
    #[test]
    fn agx_drifts_less_in_hue_than_aces_fit() {
        let colours = [
            [1.0, 0.45, 0.05],
            [0.1, 0.25, 1.0],
            [1.0, 0.1, 0.3],
            [0.2, 1.0, 0.1],
        ];
        for c in colours {
            let truth = hue(c);
            let (mut agx, mut aces) = (0.0f64, 0.0f64);
            let mut k = 0.05;
            for _ in 0..14 {
                let lit = c.map(|v| v * k);
                agx = agx.max(hue_gap(hue(tonemap(lit)), truth));
                aces = aces.max(hue_gap(hue(lit.map(aces_fitted)), truth));
                k *= 1.25;
            }
            assert!(agx < 0.7 * aces, "{c:?}: AgX {agx:.2}° vs ACES {aces:.2}°");
        }
    }

    /// The sRGB encoding's textbook values: 0 → 0, 1 → 1, and half the
    /// light encodes to about 0.735 (code 188 of 255), because eyes see
    /// half the light as much brighter than half-way.
    #[test]
    fn srgb_encode_worked_example() {
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!(close(srgb_encode(1.0), 1.0, 1e-12));
        assert!(close(srgb_encode(0.5), 0.735_357, 1e-5));
        assert!(close(srgb_encode(0.002), 0.025_84, 1e-9));
    }

    /// The pivot is where the curve reaches one half, chosen so middle
    /// grey stays put: k = 0.18 · (1/0.18 − 1)^(1/1.5) = 0.18 · 4.556^0.667
    /// ≈ 0.18 · 2.748 ≈ 0.4946. At k the curve is exactly ½, and 0.18 in
    /// gives 0.18 out.
    #[test]
    fn curve_pivot_keeps_middle_grey() {
        let k = curve_pivot();
        assert!(close(k, 0.4946, 1e-3), "{k}");
        assert!(close(filmic_curve(k), 0.5, 1e-12));
        assert!(close(filmic_curve(MIDDLE_GREY), MIDDLE_GREY, 1e-12));
    }
}
