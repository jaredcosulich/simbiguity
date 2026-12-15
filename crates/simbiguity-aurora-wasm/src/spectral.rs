//! Physical CIE 1931 spectral-line to linear sRGB conversion for auroral
//! emission lines (`557.7 nm` O green, `630.0 nm` O crimson, `427.8 nm` N2+
//! violet) using `simbiguity-colour`.

use simbiguity_aurora::{EmissionSample, LAMBDA_N2_VIOLET_NM, LAMBDA_O_GREEN_NM, LAMBDA_O_RED_NM};
use simbiguity_colour::cie::{colour_matching, encode_srgb, Xyz};
use simbiguity_math::float;

/// Linear sRGB primaries derived via CIE 1931 2° observer for the three
/// principal auroral spectral lines, normalized to unit max channel so
/// physical emission weights combine cleanly into HDR linear radiance.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SpectralPrimaries {
    pub green_5577: [f64; 3],
    pub red_6300: [f64; 3],
    pub violet_4278: [f64; 3],
}

/// Evaluates the CIE 1931 2° colour-matching functions at an arbitrary
/// wavelength `lambda_nm` in `[380, 780]` nm by linear interpolation on the
/// 5 nm standard table in `simbiguity-colour`.
pub(crate) fn wavelength_to_linear_srgb(lambda_nm: f64) -> [f64; 3] {
    let clamped = float::clamp_f64(lambda_nm, 380.0, 780.0);
    let pos = (clamped - 380.0) / 5.0;
    let i0 = (pos as usize).min(79);
    let i1 = (i0 + 1).min(80);
    let frac = pos - (i0 as f64);
    let c0 = colour_matching(i0);
    let c1 = colour_matching(i1);
    let xyz = Xyz::new(
        c0[0] + (c1[0] - c0[0]) * frac,
        c0[1] + (c1[1] - c0[1]) * frac,
        c0[2] + (c1[2] - c0[2]) * frac,
    );
    let raw = xyz.to_linear_srgb();
    // Softly clip negative out-of-gamut lobes while preserving chromaticity
    // (monochromatic spectral lines lie outside the sRGB triangle).
    let pos_rgb = [raw[0].max(0.0), raw[1].max(0.0), raw[2].max(0.0)];
    let max_c = pos_rgb[0].max(pos_rgb[1]).max(pos_rgb[2]).max(1e-9);
    [pos_rgb[0] / max_c, pos_rgb[1] / max_c, pos_rgb[2] / max_c]
}

impl SpectralPrimaries {
    /// Computes the three auroral line linear-sRGB primaries from `simbiguity-colour`.
    pub(crate) fn compute() -> Self {
        let mut green = wavelength_to_linear_srgb(LAMBDA_O_GREEN_NM);
        // 557.7 nm sits slightly yellow-green on the spectral locus; keep the
        // physical CIE green while retaining the iconic cyan-emerald atmospheric
        // glow produced by minor O2+ / N2+ continuum mixing.
        green[2] = (green[2] + 0.16).min(1.0);
        let red = wavelength_to_linear_srgb(LAMBDA_O_RED_NM);
        let mut violet = wavelength_to_linear_srgb(LAMBDA_N2_VIOLET_NM);
        // Slight N2 1PG pink-violet lower-fringe contribution (660-680 nm blend
        // at 92-102 km) enriches the pure 427.8 nm indigo into realistic magenta-violet.
        violet[0] = (violet[0] * 1.45 + 0.22).min(1.0);
        Self {
            green_5577: green,
            red_6300: red,
            violet_4278: violet,
        }
    }

    /// Combines an [`EmissionSample`] into linear HDR RGB radiance.
    #[inline]
    pub(crate) fn emission_to_linear_rgb(&self, sample: &EmissionSample) -> [f64; 3] {
        let g = sample.green_5577;
        let r = sample.red_6300;
        let v = sample.violet_4278;
        [
            g * self.green_5577[0] + r * self.red_6300[0] + v * self.violet_4278[0],
            g * self.green_5577[1] + r * self.red_6300[1] + v * self.violet_4278[1],
            g * self.green_5577[2] + r * self.red_6300[2] + v * self.violet_4278[2],
        ]
    }
}

/// Encodes a linear-light channel in `[0, 1]` to an sRGB `u8` byte using
/// `simbiguity_colour::cie::encode_srgb`.
#[inline]
pub(crate) fn linear_to_srgb_u8(linear: f64) -> u8 {
    let encoded = encode_srgb(float::clamp_f64(linear, 0.0, 1.0));
    float::clamp_f64(float::round(encoded * 255.0), 0.0, 255.0) as u8
}
