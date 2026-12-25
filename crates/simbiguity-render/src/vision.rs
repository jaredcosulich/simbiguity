//! Night vision: how the eye sees by moonlight, from colour to grey.
//!
//! The retina has two kinds of light detector. **Cones** see colour and
//! fine detail but need light. **Rods** are about a thousand times more
//! sensitive but colour-blind and coarse. In daylight only cones work
//! (*photopic* vision); by starlight only rods (*scotopic* vision); in
//! between, at twilight or in a lamplit corner, both (*mesopic* vision).
//! So as a room gets darker:
//!
//! 1. **Colour drains away.** Below about 5 cd/m² the rods start taking
//!    over, and below about 0.005 cd/m² nothing is left to tell colours
//!    apart ([`mesopic`], [`saturation`]).
//! 2. **Reds go dark first, blues stay bright** (the *Purkinje shift*).
//!    Rods are most sensitive at 507 nm, blue-green, and almost blind to
//!    red ([`scotopic_efficiency`]). A red rose and its green leaves look
//!    equally bright at noon; by moonlight the rose is black.
//! 3. **Detail blurs.** Rods pool their signal over large patches of
//!    retina, so the finest pattern you can resolve gets coarser
//!    ([`acuity_cycles_per_degree`], [`blur_radius_px`]).
//! 4. **The eye adapts, slowly.** Step from a lit hall into a dark room and
//!    it is black at first; after a minute shapes appear, and rods keep
//!    gaining sensitivity for half an hour ([`crate::eye::Eye`]).
//!
//! The renderer applies this as a stage between exposure and the filmic
//! tone curve ([`perceive`]), on the scene's *absolute* luminance, so the
//! same room is colourful at 50 lux and grey at 0.05 lux without any tuning.
//! The per-pixel part is mirrored in GLSL in `site/js/shaders/composite.frag`;
//! these `f64` versions are the tested reference.
//!
//! The model is for the average adult observer (the CIE standard
//! observers) with no individual differences: no age, no colour
//! blindness, no glare from cataracts.
//!
//! References:
//! - CIE 1951 scotopic luminous efficiency `V′(λ)`, tabulated in CIE 018
//!   and in Wyszecki & Stiles, *Color Science* (2nd ed., 1982), Table I(4.3.2).
//! - CIE 191:2010, *Recommended System for Mesopic Photometry Based on
//!   Visual Performance* (the `m` blend and its iteration).
//! - J. A. Ferwerda, S. N. Pattanaik, P. Shirley, D. P. Greenberg, "A Model
//!   of Visual Adaptation for Realistic Image Synthesis", SIGGRAPH 1996
//!   (the acuity fit to Shaler's 1937 data).
//! - H. W. Jensen, F. Durand, M. Stark, S. Premože, J. Dorsey, P. Shirley,
//!   "A Physically-Based Night Sky Model", SIGGRAPH 2001, §7 (the blue
//!   shift of scotopic grey toward chromaticity x = y = 0.25).
//! - G. Krawczyk, K. Myszkowski, H.-P. Seidel, "Perceptual Effects in
//!   Real-time Tone Mapping", SCCG 2005 (the adaptation key).
//! - Hecht, Haig & Chase, "The influence of light adaptation on subsequent
//!   dark adaptation of the eye", J. Gen. Physiol. 1937 (cones settle in
//!   about 7 minutes, rods in 20 to 30).

use simbiguity_math::float;

use crate::blackbody::{cie_xyz_bar, planck_relative};

/// The CIE 1951 scotopic luminous efficiency `V′(λ)`, 380–780 nm in 5 nm
/// steps: how strongly dark-adapted rods respond to light of each
/// wavelength, relative to their best (1 at 507 nm).
pub const V_PRIME_5NM: [f64; 81] = [
    5.89e-4, 1.108e-3, 2.209e-3, 4.53e-3, 9.29e-3, 1.852e-2, 3.484e-2, 6.04e-2, 9.66e-2, 0.1436,
    0.1998, 0.2625, 0.3281, 0.3931, 0.455, 0.513, 0.567, 0.62, 0.676, 0.734, 0.793, 0.851, 0.904,
    0.949, 0.982, 0.998, 0.997, 0.975, 0.935, 0.88, 0.811, 0.733, 0.65, 0.564, 0.481, 0.402,
    0.3288, 0.2639, 0.2076, 0.1602, 0.1212, 8.99e-2, 6.55e-2, 4.69e-2, 3.315e-2, 2.312e-2,
    1.593e-2, 1.088e-2, 7.37e-3, 4.97e-3, 3.335e-3, 2.235e-3, 1.497e-3, 1.005e-3, 6.77e-4, 4.59e-4,
    3.129e-4, 2.146e-4, 1.48e-4, 1.026e-4, 7.15e-5, 5.01e-5, 3.533e-5, 2.501e-5, 1.78e-5, 1.273e-5,
    9.14e-6, 6.6e-6, 4.78e-6, 3.482e-6, 2.546e-6, 1.87e-6, 1.379e-6, 1.022e-6, 7.6e-7, 5.67e-7,
    4.25e-7, 3.2e-7, 2.41e-7, 1.83e-7, 1.39e-7,
];

/// First wavelength of [`V_PRIME_5NM`], nanometres.
const TABLE_START_NM: f64 = 380.0;
/// Spacing of [`V_PRIME_5NM`], nanometres.
const TABLE_STEP_NM: f64 = 5.0;

/// Lumens per watt at the peak of photopic vision (555 nm): the constant
/// that turns cone-weighted watts into candela.
pub const K_PHOTOPIC: f64 = 683.0;

/// Lumens per watt at the peak of scotopic vision (507 nm). Rods are more
/// sensitive, so the same watt counts for more "scotopic lumens".
pub const K_SCOTOPIC: f64 = 1700.0;

/// `V′(555 nm)`: the rods' relative response at the cones' peak, which
/// CIE 191 uses to put photopic and scotopic luminance on one scale.
pub const V_PRIME_555: f64 = 0.402;

/// The scotopic luminous efficiency `V′(λ)` at `nm` nanometres, smoothly
/// interpolated between the 5 nm table entries (a Catmull–Rom spline, so
/// the curve and its slope are continuous). Zero outside 380–780 nm.
pub fn scotopic_efficiency(nm: f64) -> f64 {
    let last = (V_PRIME_5NM.len() - 1) as f64;
    let x = (nm - TABLE_START_NM) / TABLE_STEP_NM;
    if !(0.0..=last).contains(&x) {
        return 0.0;
    }
    let i = (float::floor(x) as usize).min(V_PRIME_5NM.len() - 2);
    let t = x - i as f64;
    let at = |k: isize| {
        let k = (i as isize + k).max(0).min(last as isize) as usize;
        V_PRIME_5NM[k]
    };
    let (p0, p1, p2, p3) = (at(-1), at(0), at(1), at(2));
    let t2 = t * t;
    let t3 = t2 * t;
    let v = 0.5
        * (2.0 * p1
            + (p2 - p0) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3);
    v.max(0.0)
}

/// The wavelength rods see best, found by searching [`scotopic_efficiency`]
/// in 0.1 nm steps across 480–540 nm. It should come out at the textbook
/// 507 nm, blue-green: the colour of the brightest thing in a moonlit
/// garden.
pub fn scotopic_peak_nm() -> f64 {
    let mut best = (480.0, 0.0);
    for k in 0..=600 {
        let nm = 480.0 + 0.1 * k as f64;
        let v = scotopic_efficiency(nm);
        if v > best.1 {
            best = (nm, v);
        }
    }
    best.0
}

/// The *S/P ratio* of a black body at `kelvin`: its scotopic luminance
/// divided by its photopic luminance,
/// `S/P = 1700 ∫ B(λ) V′(λ) dλ / 683 ∫ B(λ) V(λ) dλ`.
///
/// Lighting engineers use it to say how bright a lamp looks to rods
/// compared with what a light meter (which sees like cones) reads. Warm
/// light (a candle, a filament bulb) is mostly red, so its ratio is low;
/// bluish light is high. Worked example: an incandescent bulb (CIE
/// illuminant A, 2856 K) has S/P ≈ 1.41.
pub fn s_over_p_blackbody(kelvin: f64) -> f64 {
    let (mut s, mut p) = (0.0, 0.0);
    for (k, v) in V_PRIME_5NM.iter().enumerate() {
        let nm = TABLE_START_NM + TABLE_STEP_NM * k as f64;
        let b = planck_relative(nm, kelvin);
        s += b * v;
        p += b * cie_xyz_bar(nm)[1];
    }
    if p > 0.0 {
        K_SCOTOPIC * s / (K_PHOTOPIC * p)
    } else {
        0.0
    }
}

/// The linear sRGB primaries in CIE XYZ (IEC 61966-2-1, D65 white), one
/// column per primary: red, green, blue.
const SRGB_TO_XYZ: [[f64; 3]; 3] = [
    [0.4124, 0.3576, 0.1805],
    [0.2126, 0.7152, 0.0722],
    [0.0193, 0.1192, 0.9505],
];

/// The photopic (cone) luminance of a linear sRGB colour: the `Y` row of
/// the sRGB → XYZ matrix. With channels in cd/m² this is cd/m².
pub fn photopic_luminance(rgb: [f64; 3]) -> f64 {
    dot(SRGB_TO_XYZ[1], rgb)
}

/// The best fit of `V′(λ)` as a mix of the three CIE colour-matching
/// functions, `V′ ≈ a x̄ + b ȳ + c z̄`, by least squares across 380–780 nm.
///
/// A renderer stores colours, not spectra, so it cannot weigh each pixel's
/// spectrum by `V′(λ)` directly. But if `V′` is (nearly) a mix of `x̄, ȳ, z̄`,
/// the same mix of a colour's `X, Y, Z` gives its scotopic response. The
/// fit solves the 3 × 3 normal equations `(AᵀA) w = Aᵀv`.
pub fn scotopic_xyz_fit() -> [f64; 3] {
    let mut ata = [[0.0; 3]; 3];
    let mut atv = [0.0; 3];
    for (k, v) in V_PRIME_5NM.iter().enumerate() {
        let bar = cie_xyz_bar(TABLE_START_NM + TABLE_STEP_NM * k as f64);
        for r in 0..3 {
            atv[r] += bar[r] * v;
            for c in 0..3 {
                ata[r][c] += bar[r] * bar[c];
            }
        }
    }
    solve3(ata, atv)
}

/// The scotopic luminance weights for linear sRGB, derived from `V′(λ)`:
/// the [`scotopic_xyz_fit`] carried through the sRGB primaries, and scaled
/// by `1700 / 683` so a colour whose channels are in photopic cd/m² gives
/// scotopic cd/m². [`SCOTOPIC_RGB`] is this, rounded.
pub fn derive_scotopic_rgb() -> [f64; 3] {
    let w = scotopic_xyz_fit();
    let k = K_SCOTOPIC / K_PHOTOPIC;
    [0, 1, 2].map(|p| k * (0..3).map(|r| w[r] * SRGB_TO_XYZ[r][p]).sum::<f64>())
}

/// Linear sRGB → scotopic luminance weights ([`derive_scotopic_rgb`],
/// rounded to four places): red barely registers with rods, green and
/// blue a lot. The GLSL stage uses the same numbers.
pub const SCOTOPIC_RGB: [f64; 3] = [-0.1507, 1.3572, 0.9001];

/// The scotopic (rod) luminance of a linear sRGB colour whose channels are
/// in cd/m², in scotopic cd/m². Never negative: a deep red's tiny
/// negative fit value is clipped to darkness.
pub fn scotopic_luminance(rgb: [f64; 3]) -> f64 {
    dot(SCOTOPIC_RGB, rgb).max(0.0)
}

/// Mesopic luminance at or above which vision is fully photopic, cd/m².
pub const MESOPIC_HIGH: f64 = 5.0;

/// Mesopic luminance at or below which vision is fully scotopic, cd/m².
pub const MESOPIC_LOW: f64 = 0.005;

/// CIE 191's fit of the cone weight against log mesopic luminance:
/// `m = A + B · log₁₀ L_mes`. These two numbers make `m` exactly 0 at
/// 0.005 cd/m² and 1 at 5 cd/m².
const MESOPIC_A: f64 = 0.7670;
const MESOPIC_B: f64 = 0.3334;

/// Iterations of the CIE 191 loop. Four already agree to well under a
/// percent; eight agree to a millionth, and the shader runs the same count.
pub const MESOPIC_ITERATIONS: usize = 8;

/// The state of vision at one luminance, by CIE 191:2010.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mesopic {
    /// How much of vision is cones: 1 in daylight, 0 by starlight.
    pub m: f64,
    /// The mesopic luminance, cd/m²: how bright it looks.
    pub luminance: f64,
}

/// Mixes photopic luminance `lp` and scotopic luminance `ls` (both cd/m²)
/// the way CIE 191:2010 recommends.
///
/// The mesopic eye's sensitivity is `m V(λ) + (1 − m) V′(λ)`, so its
/// luminance is
/// `L_mes = (m Lp + (1 − m) Ls V′(555)) / (m + (1 − m) V′(555))`.
/// But `m` itself depends on how bright it is: `m = 0.767 + 0.3334 log₁₀ L_mes`,
/// clamped to 0..1. The two are solved together by iterating from `m = 0.5`.
///
/// Worked example: at 10 cd/m² (an evening living room) `m = 1` and
/// `L_mes = Lp`; by 0.001 cd/m² (moonless night) `m = 0` and `L_mes = Ls`.
pub fn mesopic(lp: f64, ls: f64) -> Mesopic {
    let (lp, ls) = (lp.max(0.0), ls.max(0.0));
    let mut m = 0.5;
    let mut l = 0.0;
    for _ in 0..MESOPIC_ITERATIONS {
        l = (m * lp + (1.0 - m) * ls * V_PRIME_555) / (m + (1.0 - m) * V_PRIME_555);
        m = if l <= 0.0 {
            0.0
        } else {
            (MESOPIC_A + MESOPIC_B * log10(l)).clamp(0.0, 1.0)
        };
    }
    Mesopic { m, luminance: l }
}

/// How much colour survives at a colour's luminance: the mesopic cone
/// weight `m`. 1 means full colour (cones only), 0 means none (rods only).
pub fn saturation(rgb: [f64; 3]) -> f64 {
    mesopic(photopic_luminance(rgb), scotopic_luminance(rgb)).m
}

/// The colour of rod-only vision: a grey of luminance 1 at chromaticity
/// `x = y = 0.25`, the slight blue shift Jensen et al. (2001) give scotopic
/// scenes (XYZ = (1, 1, 2) through the sRGB matrix). Rods carry no hue, but
/// moonlit scenes are reliably reported as bluish; this is the cited
/// model's amount, and no more.
pub const NIGHT_GREY: [f64; 3] = [0.7062, 0.9899, 1.9657];

/// What the eye makes of a colour: linear sRGB in cd/m² in, linear sRGB in
/// cd/m² out, ready for exposure and the tone curve.
///
/// The cone part keeps the colour's hue at its mesopic brightness; the rod
/// part is [`NIGHT_GREY`] at the same brightness. They mix by `m`, so in
/// daylight the colour passes through unchanged, and by starlight every
/// colour becomes the same bluish grey, brighter for blues and greens than
/// for reds.
pub fn perceive(rgb: [f64; 3]) -> [f64; 3] {
    let lp = photopic_luminance(rgb);
    let mes = mesopic(lp, scotopic_luminance(rgb));
    let colour = if lp > 0.0 {
        let k = mes.luminance / lp;
        rgb.map(|c| c.max(0.0) * k)
    } else {
        [0.0; 3]
    };
    [0, 1, 2].map(|i| mes.m * colour[i] + (1.0 - mes.m) * NIGHT_GREY[i] * mes.luminance)
}

/// The finest pattern a typical eye resolves at luminance `l` (cd/m²), in
/// cycles per degree: Ferwerda et al.'s fit to Shaler's 1937 measurements,
/// `R = 17.25 · atan(1.4 · log₁₀ L + 0.35) + 25.72`.
///
/// Worked example: about 48 cycles/degree in daylight (100 cd/m²), about
/// 5 by starlight (0.01 cd/m²). A screen at arm's length shows roughly 20
/// pixels per degree, so daylight detail is limited by the screen, and
/// night detail by the eye.
pub fn acuity_cycles_per_degree(l: f64) -> f64 {
    let log_l = log10(l.max(1e-6));
    (17.25 * float::atan(1.4 * log_l + 0.35) + 25.72).max(0.5)
}

/// The blur radius, in pixels, that limits detail at luminance `l` to what
/// the eye resolves, for a view showing `pixels_per_degree` pixels per
/// degree of visual angle.
///
/// One cycle (a light and a dark bar) needs two pixels, so a screen
/// resolves `pixels_per_degree / 2` cycles per degree. When the eye
/// resolves less, each of its finest bars covers
/// `pixels_per_degree / (2 R)` pixels, and the blur widens to match. When
/// the eye resolves more, there is nothing to blur: 0.
pub fn blur_radius_px(l: f64, pixels_per_degree: f64) -> f64 {
    let bar = pixels_per_degree / (2.0 * acuity_cycles_per_degree(l));
    (bar - 1.0).max(0.0)
}

/// The vision stage's per-frame parameters, as the tone-map pass's
/// `u_vision` uniform: `x` is `1 / exposure` (pixel value → cd/m², or 0
/// for no vision stage), `y` the view's pixels per degree.
pub fn uniform(ev100: f64, pixels_per_degree: f64) -> [f32; 4] {
    let e = crate::brdf::exposure(ev100);
    let inv = if e > 0.0 { 1.0 / e } else { 0.0 };
    [inv as f32, pixels_per_degree as f32, 0.0, 0.0]
}

/// Pixels per degree of visual angle for a view `height_px` tall with a
/// vertical field of view of `fov_y` radians.
pub fn pixels_per_degree(height_px: f64, fov_y: f64) -> f64 {
    let deg = fov_y.to_degrees();
    if deg > 0.0 {
        height_px / deg
    } else {
        0.0
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `log₁₀ x` from the natural log (the engine has no `libm`).
pub(crate) fn log10(x: f64) -> f64 {
    float::ln(x) / core::f64::consts::LN_10
}

/// `10ˣ` from the natural exponential.
pub(crate) fn pow10(x: f64) -> f64 {
    float::exp(x * core::f64::consts::LN_10)
}

/// Solves `a w = b` for a 3 × 3 `a` by Cramer's rule (zero for a singular
/// `a`).
fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> [f64; 3] {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d == 0.0 {
        return [0.0; 3];
    }
    [0, 1, 2].map(|c| {
        let mut m = a;
        for r in 0..3 {
            m[r][c] = b[r];
        }
        det(m) / d
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        float::abs(a - b) <= tol
    }

    /// The colour chart's red patch, linear sRGB reflectance.
    const RED: [f64; 3] = [0.429, 0.037, 0.045];
    /// The colour chart's blue patch, linear sRGB reflectance.
    const BLUE: [f64; 3] = [0.040, 0.047, 0.305];

    /// `rgb` scaled so its photopic luminance is exactly `lp` cd/m².
    fn at_luminance(rgb: [f64; 3], lp: f64) -> [f64; 3] {
        let k = lp / photopic_luminance(rgb);
        rgb.map(|c| c * k)
    }

    /// Rods see best at 507 nm, blue-green. Searching the interpolated
    /// CIE 1951 curve for its maximum must land within a nanometre of the
    /// textbook value, or the Purkinje shift would be aimed at the wrong
    /// colour.
    #[test]
    fn scotopic_peak_wavelength() {
        let peak = scotopic_peak_nm();
        assert!(close(peak, 507.0, 1.0), "peak at {peak} nm");
    }

    /// The spline passes exactly through the CIE table: at 380 nm it gives
    /// the first entry and at 510 nm (an entry) its tabulated 0.997. A
    /// spline that only came close would shift every scotopic number.
    #[test]
    fn scotopic_efficiency_passes_through_the_table() {
        assert!(close(scotopic_efficiency(380.0), 5.89e-4, 1e-12));
        assert!(close(scotopic_efficiency(510.0), 0.997, 1e-12));
        assert!(close(scotopic_efficiency(780.0), 1.39e-7, 1e-12));
    }

    /// Outside 380–780 nm the eye sees nothing: ultraviolet and infrared
    /// give zero, never a value extrapolated off the end of the table.
    #[test]
    fn scotopic_efficiency_is_zero_outside_the_visible() {
        assert_eq!(scotopic_efficiency(300.0), 0.0);
        assert_eq!(scotopic_efficiency(379.9), 0.0);
        assert_eq!(scotopic_efficiency(800.0), 0.0);
    }

    /// Rods are nearly blind to red: at 650 nm their response is under a
    /// thousandth of their best, while at 450 nm, deep blue, it is about
    /// half. That gap is the whole Purkinje shift.
    #[test]
    fn rods_are_blind_to_red_but_not_to_blue() {
        assert!(scotopic_efficiency(650.0) < 1e-3);
        assert!(close(scotopic_efficiency(450.0), 0.455, 1e-9));
    }

    /// A filament bulb (CIE illuminant A, a 2856 K black body) has an S/P
    /// ratio of about 1.41: to dark-adapted rods it is 1.41 times as bright
    /// as a light meter says. Lighting handbooks quote this number.
    #[test]
    fn incandescent_s_over_p_ratio() {
        let sp = s_over_p_blackbody(2856.0);
        assert!(close(sp, 1.41, 0.05), "S/P = {sp}");
    }

    /// Bluer light looks brighter to rods: a 6500 K daylight-coloured
    /// black body has a higher S/P ratio than a 2000 K candle-coloured one.
    #[test]
    fn bluer_light_has_a_higher_s_over_p_ratio() {
        assert!(s_over_p_blackbody(6500.0) > s_over_p_blackbody(2856.0));
        assert!(s_over_p_blackbody(2856.0) > s_over_p_blackbody(2000.0));
    }

    /// The constant the shader uses must be the derivation, rounded: if
    /// someone edits the table or the fit, this test says the GLSL numbers
    /// are now out of date.
    #[test]
    fn scotopic_rgb_matches_its_derivation() {
        let d = derive_scotopic_rgb();
        for i in 0..3 {
            assert!(
                close(SCOTOPIC_RGB[i], d[i], 1e-4),
                "{i}: {} vs {}",
                SCOTOPIC_RGB[i],
                d[i]
            );
        }
    }

    /// The least-squares fit reproduces the formula renderers have long used
    /// for scotopic luminance, Larson, Rushmeier & Piatko (1997):
    /// `V′ ≈ −0.702 X + 1.039 Y + 0.433 Z`, to within 0.01 per weight.
    #[test]
    fn scotopic_xyz_fit_matches_the_published_formula() {
        let w = scotopic_xyz_fit();
        let larson = [-0.702, 1.039, 0.433];
        for i in 0..3 {
            assert!(
                close(w[i], larson[i], 0.01),
                "{i}: {} vs {}",
                w[i],
                larson[i]
            );
        }
    }

    /// An honest limit of working in colours instead of spectra: three
    /// colour-matching curves can only roughly imitate the rod curve. The
    /// fit's squared error is about a fifth of the curve's own size, yet it
    /// is still four times closer than the cones' curve ȳ alone — which is
    /// why the fit, not ȳ, sets how bright each colour looks to rods.
    #[test]
    fn scotopic_xyz_fit_beats_the_cone_curve() {
        let w = scotopic_xyz_fit();
        let (mut fit_err, mut y_err, mut size) = (0.0, 0.0, 0.0);
        for (k, v) in V_PRIME_5NM.iter().enumerate() {
            let bar = cie_xyz_bar(TABLE_START_NM + TABLE_STEP_NM * k as f64);
            fit_err += (dot(w, bar) - v) * (dot(w, bar) - v);
            y_err += (bar[1] - v) * (bar[1] - v);
            size += v * v;
        }
        assert!(fit_err < 0.25 * size, "fit error {fit_err} vs size {size}");
        assert!(4.0 * fit_err < y_err, "fit {fit_err} vs ȳ alone {y_err}");
    }

    /// The linear sRGB white (1, 1, 1) has photopic luminance 1, because
    /// the Y row of the sRGB matrix sums to one: the D65 white point.
    #[test]
    fn white_has_photopic_luminance_one() {
        assert!(close(photopic_luminance([1.0; 3]), 1.0, 1e-12));
    }

    /// Rod luminance is never negative: a pure red has a slightly negative
    /// scotopic weight, which must clip to darkness, not to "less than
    /// black".
    #[test]
    fn scotopic_luminance_never_goes_negative() {
        assert_eq!(scotopic_luminance([1.0, 0.0, 0.0]), 0.0);
        assert!(scotopic_luminance([0.0, 0.0, 1.0]) > 0.0);
    }

    /// Daylight is fully photopic: at 5 cd/m² and above the cone weight is
    /// 1, so colours keep all their saturation.
    #[test]
    fn full_colour_above_five_candela_per_square_metre() {
        for lp in [5.0, 10.0, 100.0] {
            let s = saturation([lp; 3]);
            assert!(close(s, 1.0, 0.01), "at {lp} cd/m²: {s}");
        }
    }

    /// Starlight is fully scotopic: at 0.001 cd/m² a grey (and so every
    /// colour) has cone weight 0, with no colour left at all.
    #[test]
    fn no_colour_below_five_millicandela_per_square_metre() {
        let s = saturation([0.001; 3]);
        assert!(close(s, 0.0, 0.01), "{s}");
    }

    /// Between the two, at about 0.1 cd/m² (a street under lamps), vision
    /// is mesopic: some colour, not all of it.
    #[test]
    fn twilight_is_mesopic() {
        let s = saturation([0.1; 3]);
        assert!(s > 0.1 && s < 0.9, "{s}");
    }

    /// The CIE 191 worked ends: at 10 cd/m² the mesopic luminance is the
    /// photopic one; at 0.001 cd/m² it is the scotopic one.
    #[test]
    fn mesopic_luminance_meets_its_limits() {
        let day = mesopic(10.0, 25.0);
        assert!(close(day.m, 1.0, 1e-9));
        assert!(close(day.luminance, 10.0, 1e-9));
        let night = mesopic(0.0005, 0.001);
        assert!(close(night.m, 0.0, 1e-9));
        assert!(close(night.luminance, 0.001, 1e-9));
    }

    /// Darkness is darkness: no light gives zero luminance and no colour,
    /// and negative inputs are treated as none.
    #[test]
    fn mesopic_of_nothing_is_dark() {
        assert_eq!(
            mesopic(0.0, 0.0),
            Mesopic {
                m: 0.0,
                luminance: 0.0
            }
        );
        assert_eq!(
            mesopic(-1.0, -1.0),
            Mesopic {
                m: 0.0,
                luminance: 0.0
            }
        );
    }

    /// The Purkinje shift with a real colour chart: the red and blue patches
    /// lit to the same photopic luminance, deep in scotopic light. The blue
    /// patch looks at least three times brighter than the red (about 24
    /// times, in fact), which is why a red rose goes black by moonlight.
    #[test]
    fn red_darker_than_blue_by_moonlight() {
        let lp = 1e-4;
        let (r, b) = (at_luminance(RED, lp), at_luminance(BLUE, lp));
        let red = mesopic(lp, scotopic_luminance(r)).luminance;
        let blue = mesopic(lp, scotopic_luminance(b)).luminance;
        assert!(blue / red >= 3.0, "blue/red = {}", blue / red);
    }

    /// In daylight the same two patches look equally bright: the shift only
    /// happens in the dark.
    #[test]
    fn red_and_blue_equally_bright_in_daylight() {
        let lp = 50.0;
        let red = mesopic(lp, scotopic_luminance(at_luminance(RED, lp))).luminance;
        let blue = mesopic(lp, scotopic_luminance(at_luminance(BLUE, lp))).luminance;
        assert!(close(red, blue, 1e-9));
    }

    /// The night grey has luminance 1, so mixing it in changes hue, never
    /// brightness.
    #[test]
    fn night_grey_has_luminance_one() {
        assert!(close(photopic_luminance(NIGHT_GREY), 1.0, 1e-3));
    }

    /// In daylight the vision stage changes nothing: the colour comes out
    /// as it went in.
    #[test]
    fn perceive_passes_daylight_through() {
        let c = [30.0, 12.0, 4.0];
        let p = perceive(c);
        for i in 0..3 {
            assert!(close(p[i], c[i], 1e-9), "{i}: {}", p[i]);
        }
    }

    /// By starlight every colour becomes the night grey, scaled by how
    /// bright the rods find it: red and blue come out the same hue.
    #[test]
    fn perceive_turns_starlight_grey() {
        let p = perceive(at_luminance(BLUE, 1e-4));
        let l = mesopic(1e-4, scotopic_luminance(at_luminance(BLUE, 1e-4))).luminance;
        for i in 0..3 {
            assert!(close(p[i], NIGHT_GREY[i] * l, 1e-9));
        }
    }

    /// Black stays black, and never divides by zero.
    #[test]
    fn perceive_keeps_black_black() {
        assert_eq!(perceive([0.0; 3]), [0.0; 3]);
    }

    /// Ferwerda et al.'s acuity fit, worked: about 48 cycles per degree in
    /// daylight (100 cd/m²) and about 5 by starlight (0.01 cd/m²).
    #[test]
    fn acuity_falls_from_daylight_to_starlight() {
        assert!(close(acuity_cycles_per_degree(100.0), 47.5, 0.5));
        assert!(close(acuity_cycles_per_degree(0.01), 5.3, 0.2));
    }

    /// Acuity never drops to zero (which would mean an infinite blur), even
    /// in total darkness.
    #[test]
    fn acuity_has_a_floor() {
        assert!(acuity_cycles_per_degree(0.0) >= 0.5);
    }

    /// On a screen with 20 pixels per degree, daylight detail is limited by
    /// the screen (no blur), but by starlight the eye resolves only 5.3
    /// cycles per degree, each bar about 1.9 pixels wide: a 0.9 pixel blur.
    #[test]
    fn blur_only_where_the_eye_is_coarser_than_the_screen() {
        assert_eq!(blur_radius_px(100.0, 20.0), 0.0);
        let r = blur_radius_px(0.01, 20.0);
        assert!(close(r, 0.88, 0.05), "{r}");
    }

    /// A 1080-pixel-tall view with a 60° vertical field of view shows 18
    /// pixels per degree; a zero field of view gives 0, not a division by
    /// zero.
    #[test]
    fn pixels_per_degree_of_a_view() {
        assert!(close(
            pixels_per_degree(1080.0, 60f64.to_radians()),
            18.0,
            1e-9
        ));
        assert_eq!(pixels_per_degree(1080.0, 0.0), 0.0);
    }

    /// The uniform carries `1 / exposure`: at EV₁₀₀ 0 one pixel unit is 1.2
    /// cd/m², so x is 1.2, and y passes the pixels per degree through.
    #[test]
    fn uniform_carries_inverse_exposure_and_pixels_per_degree() {
        let u = uniform(0.0, 18.0);
        assert!(close(f64::from(u[0]), 1.2, 1e-6));
        assert_eq!(u[1], 18.0);
        assert_eq!([u[2], u[3]], [0.0, 0.0]);
    }

    /// Cramer's rule on a system with a known answer: 2x = 2, 3y = 6,
    /// 4z = 12 gives (1, 2, 3); a singular matrix gives zeros instead of
    /// infinities.
    #[test]
    fn solve3_solves_and_survives_singular() {
        let a = [[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 4.0]];
        assert_eq!(solve3(a, [2.0, 6.0, 12.0]), [1.0, 2.0, 3.0]);
        assert_eq!(solve3([[1.0; 3]; 3], [1.0; 3]), [0.0; 3]);
    }

    /// `log10` and `pow10` undo each other, and match the textbook values
    /// log₁₀ 1000 = 3 and 10⁻² = 0.01.
    #[test]
    fn log10_and_pow10_are_inverses() {
        assert!(close(log10(1000.0), 3.0, 1e-12));
        assert!(close(pow10(-2.0), 0.01, 1e-15));
        assert!(close(pow10(log10(0.158)), 0.158, 1e-12));
    }
}
