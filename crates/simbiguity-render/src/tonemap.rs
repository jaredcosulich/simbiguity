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

use alloc::vec::Vec;
use simbiguity_math::float;

pub use crate::brdf::exposure;

/// Side length of the 3D colour-grading lookup texture (`32 × 32 × 32`).
pub const GRADING_LUT_SIZE: u32 = 32;

/// Built-in film colour-grading 3D LUT presets, applied after tone mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum GradingPreset {
    /// Identity LUT: leaves tone-mapped colours untouched.
    #[default]
    Neutral = 0,
    /// Warm golden highlights, subtly cool shadows and gentle film contrast.
    DaylightFilm = 1,
    /// Cool steel-blue midtones, softer contrast and muted saturation.
    Overcast = 2,
}

impl GradingPreset {
    /// Converts a numeric code (`0` = neutral, `1` = daylight film, `2` = overcast)
    /// into a preset, defaulting to [`GradingPreset::Neutral`].
    pub fn from_u32(v: u32) -> GradingPreset {
        match v {
            1 => GradingPreset::DaylightFilm,
            2 => GradingPreset::Overcast,
            _ => GradingPreset::Neutral,
        }
    }
}

/// Natural lens illumination falloff across a flat image plane: `cos⁴ θ` for
/// an off-axis angle `theta_rad` (radians). At `20°`, `cos⁴ 20° ≈ 0.780`.
pub fn cos4_vignette(theta_rad: f64) -> f64 {
    let c = float::cos(theta_rad);
    let c2 = c * c;
    c2 * c2
}

/// Optical (mechanical barrel) vignetting coefficient scaled by aperture
/// f-number `f_number`: wide apertures clip off-axis rays more strongly, while
/// stopping down fades the optical term toward zero.
pub fn optical_vignette_k(f_number: f64) -> f64 {
    if !f_number.is_finite() || f_number <= 0.0 {
        return 0.0;
    }
    let wide = (2.0 / f_number.max(1.0)).clamp(0.0, 1.5);
    0.38 * wide * wide
}

/// Combined natural `cos⁴ θ` and aperture-scaled optical vignetting factor
/// (`0..=1`) at normalized device coordinates `(ndc_x, ndc_y)` in `[-1, 1]`
/// for a lens of `focal_length_mm`, `sensor_mm`, viewport `aspect`, and
/// `f_number`.
pub fn vignette_factor(
    ndc_x: f64,
    ndc_y: f64,
    aspect: f64,
    focal_length_mm: f64,
    sensor_mm: f64,
    f_number: f64,
) -> f64 {
    let f = focal_length_mm.max(1e-6);
    let sx = ndc_x * (sensor_mm * 0.5);
    let sy = ndc_y * (sensor_mm * 0.5 / aspect.max(1e-6));
    let tan2 = (sx * sx + sy * sy) / (f * f);
    let inv = 1.0 / (1.0 + tan2);
    let natural = inv * inv;
    let optical = (1.0 - optical_vignette_k(f_number) * tan2).clamp(0.0, 1.0);
    natural * optical
}

/// Sensor/film grain amplitude scaled by ISO sensitivity.
///
/// Quiet at ISO 100 (`~0.003`), clearly visible in low light at ISO 3200 (`~0.073`).
pub fn grain_strength(iso: f64) -> f64 {
    if !iso.is_finite() || iso <= 0.0 {
        return 0.0;
    }
    (0.015 * float::sqrt(iso / 100.0) - 0.012).max(0.0)
}

/// 32-bit PCG mixing step, mirrored identically in `site/js/shaders/composite.frag`.
fn pcg(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28).wrapping_add(4))) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// Deterministic triangular-distributed grain noise in `[-1, 1]` for pixel
/// `(x, y)` on frame `frame`. Identical inputs always yield bit-identical noise.
pub fn grain_hash(x: u32, y: u32, frame: u32) -> f64 {
    let seed = pcg(x ^ pcg(y ^ pcg(frame.wrapping_add(1))));
    let h1 = pcg(seed);
    let h2 = pcg(h1);
    f64::from(h1 & 0xFFFF) / 65_535.0 + f64::from(h2 & 0xFFFF) / 65_535.0 - 1.0
}

/// Applies luminance-dependent, per-frame deterministic ISO grain to a
/// display-encoded RGB colour (`0..=1`). Mirrored in `composite.frag`.
pub fn apply_grain(rgb: [f64; 3], x: u32, y: u32, frame: u32, iso: f64) -> [f64; 3] {
    let strength = grain_strength(iso);
    if strength <= 0.0 {
        return rgb;
    }
    let lum = (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]).clamp(0.0, 1.0);
    let env = (lum / 0.025).clamp(0.0, 1.0) * (1.0 - 0.65 * lum);
    let amp = strength * env;
    let seed = pcg(x ^ pcg(y ^ pcg(frame.wrapping_add(1))));
    let h1 = pcg(seed);
    let h2 = pcg(h1);
    let h3 = pcg(h2);
    let h4 = pcg(h3);
    let luma_n = f64::from(h1 & 0xFFFF) / 65_535.0 + f64::from(h2 & 0xFFFF) / 65_535.0 - 1.0;
    let cr = f64::from(h3 & 0xFFFF) / 32_767.5 - 1.0;
    let cg = f64::from((h3 >> 16) & 0xFFFF) / 32_767.5 - 1.0;
    let cb = f64::from(h4 & 0xFFFF) / 32_767.5 - 1.0;
    let n = [
        0.75 * luma_n + 0.25 * cr,
        0.75 * luma_n + 0.25 * cg,
        0.75 * luma_n + 0.25 * cb,
    ];
    [
        (rgb[0] + amp * n[0]).clamp(0.0, 1.0),
        (rgb[1] + amp * n[1]).clamp(0.0, 1.0),
        (rgb[2] + amp * n[2]).clamp(0.0, 1.0),
    ]
}

/// Evaluates the colour-grading transfer curve of `preset` on a tone-mapped
/// sRGB colour `rgb` in `[0, 1]`.
pub fn grade_color(rgb: [f64; 3], preset: GradingPreset) -> [f64; 3] {
    let r = rgb[0].clamp(0.0, 1.0);
    let g = rgb[1].clamp(0.0, 1.0);
    let b = rgb[2].clamp(0.0, 1.0);
    match preset {
        GradingPreset::Neutral => [r, g, b],
        GradingPreset::DaylightFilm => {
            // Gentle filmic S-curve contrast lift.
            let s_curve = |v: f64| {
                let s = v * v * (3.0 - 2.0 * v);
                v + 0.16 * (s - v)
            };
            let (mut cr, mut cg, mut cb) = (s_curve(r), s_curve(g), s_curve(b));
            let lum = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
            // Warm highlights (+R/+G), cool shadows (+B), slight saturation boost.
            let hi = lum * lum;
            let sh = (1.0 - lum) * (1.0 - lum);
            cr = cr + 0.045 * hi - 0.015 * sh;
            cg += 0.018 * hi;
            cb = cb - 0.035 * hi + 0.030 * sh;
            let lum2 = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
            let sat = 1.08;
            [
                (lum2 + (cr - lum2) * sat).clamp(0.0, 1.0),
                (lum2 + (cg - lum2) * sat).clamp(0.0, 1.0),
                (lum2 + (cb - lum2) * sat).clamp(0.0, 1.0),
            ]
        }
        GradingPreset::Overcast => {
            // Soft rolled contrast, muted saturation, cool steel-blue balance.
            let lift = |v: f64| (0.02 + 0.94 * v).clamp(0.0, 1.0);
            let (cr, cg, cb) = (lift(r), lift(g), lift(b));
            let lum = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
            let sat = 0.82;
            let mut rr = lum + (cr - lum) * sat;
            let mut gg = lum + (cg - lum) * sat;
            let mut bb = lum + (cb - lum) * sat;
            let mid = 4.0 * lum * (1.0 - lum);
            rr -= 0.032 * mid;
            gg += 0.006 * mid;
            bb += 0.045 * mid + 0.02 * (1.0 - lum);
            [rr.clamp(0.0, 1.0), gg.clamp(0.0, 1.0), bb.clamp(0.0, 1.0)]
        }
    }
}

/// Generates a `32 × 32 × 32` 3D colour-grading LUT as packed RGBA8 `u32` words
/// (`r | (g << 8) | (b << 16) | (255 << 24)`), with R varying fastest, then G,
/// then B — matching WebGL2 `TEXTURE_3D` layout.
pub fn generate_grading_lut(preset: GradingPreset) -> Vec<u32> {
    let n = GRADING_LUT_SIZE as usize;
    let inv = 1.0 / (n - 1) as f64;
    let mut out = Vec::with_capacity(n * n * n);
    for bi in 0..n {
        let b = bi as f64 * inv;
        for gi in 0..n {
            let g = gi as f64 * inv;
            for ri in 0..n {
                let r = ri as f64 * inv;
                let [or, og, ob] = grade_color([r, g, b], preset);
                let br = float::round(or * 255.0).clamp(0.0, 255.0) as u32;
                let bg = float::round(og * 255.0).clamp(0.0, 255.0) as u32;
                let bb = float::round(ob * 255.0).clamp(0.0, 255.0) as u32;
                out.push(br | (bg << 8) | (bb << 16) | (255 << 24));
            }
        }
    }
    out
}

/// CPU trilinear lookup reference matching WebGL2 `texture(u_gradingLut, ...)`
/// on a `size³` packed RGBA8 LUT produced by [`generate_grading_lut`].
pub fn sample_grading_lut(lut: &[u32], size: u32, rgb: [f64; 3]) -> [f64; 3] {
    let n = size as usize;
    if n < 2 || lut.len() != n * n * n {
        return rgb;
    }
    let scale = (n - 1) as f64;
    let coord = |v: f64| {
        let s = v.clamp(0.0, 1.0) * scale;
        let i0 = (float::floor(s) as usize).min(n - 2);
        let t = s - i0 as f64;
        (i0, i0 + 1, t)
    };
    let (r0, r1, tr) = coord(rgb[0]);
    let (g0, g1, tg) = coord(rgb[1]);
    let (b0, b1, tb) = coord(rgb[2]);
    let texel = |ri: usize, gi: usize, bi: usize| -> [f64; 3] {
        let w = lut[(bi * n + gi) * n + ri];
        [
            f64::from(w & 0xFF) / 255.0,
            f64::from((w >> 8) & 0xFF) / 255.0,
            f64::from((w >> 16) & 0xFF) / 255.0,
        ]
    };
    let lerp3 = |a: [f64; 3], b: [f64; 3], t: f64| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let c00 = lerp3(texel(r0, g0, b0), texel(r1, g0, b0), tr);
    let c10 = lerp3(texel(r0, g1, b0), texel(r1, g1, b0), tr);
    let c01 = lerp3(texel(r0, g0, b1), texel(r1, g0, b1), tr);
    let c11 = lerp3(texel(r0, g1, b1), texel(r1, g1, b1), tr);
    let c0 = lerp3(c00, c10, tg);
    let c1 = lerp3(c01, c11, tg);
    lerp3(c0, c1, tb)
}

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
    let curved = [
        filmic_curve(inset[0]),
        filmic_curve(inset[1]),
        filmic_curve(inset[2]),
    ];
    let out = mul(&AGX_OUTSET, curved);
    let sums = mul(&AGX_OUTSET, [1.0; 3]);
    [
        (out[0] / sums[0]).clamp(0.0, 1.0),
        (out[1] / sums[1]).clamp(0.0, 1.0),
        (out[2] / sums[2]).clamp(0.0, 1.0),
    ]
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

    /// Plan acceptance value (`cos4_vignette_at_20_degrees`): natural cos⁴ θ
    /// illumination falloff at 20° off-axis is `cos⁴(20°) ≈ 0.780` (±0.002).
    #[test]
    fn cos4_vignette_at_20_degrees() {
        let v = cos4_vignette(20f64.to_radians());
        assert!(
            close(v, 0.780, 0.002),
            "expected cos⁴ 20° ≈ 0.780 ± 0.002, got {v:.6}"
        );
        assert_eq!(cos4_vignette(0.0), 1.0);
    }

    /// Plan acceptance value (`grain_deterministic_per_frame`): grain seeded
    /// by `(x, y, frame_index)` produces bit-identical output for the same
    /// frame index (0 difference, tolerance 0), and varies across frames.
    #[test]
    fn grain_deterministic_per_frame() {
        let rgb = [0.35, 0.28, 0.22];
        let mut max_diff = 0.0f64;
        let mut changed_across_frames = false;
        for y in 0..8u32 {
            for x in 0..8u32 {
                let a = apply_grain(rgb, x, y, 42, 3200.0);
                let b = apply_grain(rgb, x, y, 42, 3200.0);
                let c = apply_grain(rgb, x, y, 43, 3200.0);
                for ch in 0..3 {
                    max_diff = max_diff.max((a[ch] - b[ch]).abs());
                    if (a[ch] - c[ch]).abs() > 1e-6 {
                        changed_across_frames = true;
                    }
                }
                assert_eq!(grain_hash(x, y, 42), grain_hash(x, y, 42));
            }
        }
        assert_eq!(max_diff, 0.0, "same frame index must be bit-identical");
        assert!(changed_across_frames, "different frames should vary grain");
    }

    /// Optical vignetting is stronger at wide apertures (f/1.8) and fades when
    /// stopped down (f/16), while the frame centre always keeps factor 1.0.
    #[test]
    fn vignette_fades_when_stopped_down_and_preserves_centre() {
        assert_eq!(vignette_factor(0.0, 0.0, 1.5, 50.0, 36.0, 1.8), 1.0);
        let wide_corner = vignette_factor(1.0, 1.0, 1.5, 35.0, 36.0, 1.8);
        let narrow_corner = vignette_factor(1.0, 1.0, 1.5, 35.0, 36.0, 16.0);
        assert!(
            wide_corner < narrow_corner,
            "{wide_corner} vs {narrow_corner}"
        );
        assert!(narrow_corner < 1.0 && wide_corner > 0.0);
        assert!(optical_vignette_k(1.8) > optical_vignette_k(16.0));
        assert_eq!(optical_vignette_k(0.0), 0.0);
        assert_eq!(optical_vignette_k(f64::NAN), 0.0);
    }

    /// Grain amplitude rises with ISO, stays quiet at low ISO, and vanishes on
    /// pure black so shadows do not lift into grey.
    #[test]
    fn grain_scales_with_iso_and_preserves_black() {
        assert!(grain_strength(3200.0) > grain_strength(800.0));
        assert!(grain_strength(800.0) > grain_strength(100.0));
        assert_eq!(grain_strength(0.0), 0.0);
        assert_eq!(grain_strength(f64::NAN), 0.0);
        assert_eq!(
            apply_grain([0.0, 0.0, 0.0], 7, 11, 3, 3200.0),
            [0.0, 0.0, 0.0]
        );
    }

    /// The 32³ grading LUT encodes 32 768 RGBA8 texels: Neutral is an identity
    /// mapping within 8-bit quantisation, DaylightFilm warms highlights and
    /// Overcast cools midtones.
    #[test]
    fn grading_lut_presets_and_trilinear_lookup() {
        assert_eq!(GradingPreset::from_u32(0), GradingPreset::Neutral);
        assert_eq!(GradingPreset::from_u32(1), GradingPreset::DaylightFilm);
        assert_eq!(GradingPreset::from_u32(2), GradingPreset::Overcast);
        assert_eq!(GradingPreset::from_u32(99), GradingPreset::Neutral);

        let neutral = generate_grading_lut(GradingPreset::Neutral);
        assert_eq!(neutral.len(), (GRADING_LUT_SIZE as usize).pow(3));
        let sample = [0.27, 0.54, 0.81];
        let got = sample_grading_lut(&neutral, GRADING_LUT_SIZE, sample);
        for c in 0..3 {
            assert!(close(got[c], sample[c], 1.0 / 255.0 + 1e-6), "{got:?}");
        }

        let warm_hi = grade_color([0.8, 0.8, 0.8], GradingPreset::DaylightFilm);
        assert!(
            warm_hi[0] > warm_hi[2],
            "DaylightFilm warms highlights: {warm_hi:?}"
        );

        let cool_mid = grade_color([0.5, 0.5, 0.5], GradingPreset::Overcast);
        assert!(
            cool_mid[2] > cool_mid[0],
            "Overcast cools midtones: {cool_mid:?}"
        );

        // Invalid LUT dimensions fall back to the input colour safely.
        assert_eq!(sample_grading_lut(&[], 0, sample), sample);
    }
}
