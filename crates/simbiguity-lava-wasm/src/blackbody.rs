//! Precomputed `simbiguity-colour` black-body incandescence LUT and cell
//! radiating-colour model for `simbiguity-lava-wasm`.

use simbiguity_colour::blackbody_rgb;
use simbiguity_lava::{crust_surface_temp, open_crust_fraction};
use simbiguity_math::float::{clamp_f64, powf, sin};

/// Number of precomputed entries in the `simbiguity-colour` black-body LUT.
const BB_LUT_LEN: usize = 128;

/// Minimum temperature (K) at which visible incandescence begins.
pub(crate) const BB_MIN_K: f64 = 750.0;

/// Maximum temperature (K) represented in the black-body LUT.
const BB_MAX_K: f64 = 1550.0;

/// Precomputed black-body RGB table powered by `simbiguity_colour::blackbody_rgb`.
pub(crate) struct BlackbodyLut {
    entries: [[f64; 3]; BB_LUT_LEN],
}

impl BlackbodyLut {
    /// Builds the 750 K – 1550 K incandescent black-body table from
    /// `simbiguity_colour::blackbody_rgb`.
    pub(crate) fn new() -> Self {
        let mut entries = [[0.0; 3]; BB_LUT_LEN];
        for (i, slot) in entries.iter_mut().enumerate() {
            let t = BB_MIN_K + (BB_MAX_K - BB_MIN_K) * (i as f64 / (BB_LUT_LEN - 1) as f64);
            let rgb = blackbody_rgb(t);
            // Visible incandescence rises steeply above ~800 K (Wien tail);
            // the hottest molten core (>1380 K) shifts from orange into bright yellow-gold.
            let norm = clamp_f64((t - BB_MIN_K) / (BB_MAX_K - BB_MIN_K), 0.0, 1.0);
            let lum = powf(norm, 1.35);
            let hot = clamp_f64((t - 1260.0) / 200.0, 0.0, 1.0);
            *slot = [
                clamp_f64((rgb[0] * 1.15 + 0.15 * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[1] * 0.95 + 0.62 * hot * hot) * lum, 0.0, 1.0),
                clamp_f64((rgb[2] + 0.42 * hot * hot * hot) * lum, 0.0, 1.0),
            ];
        }
        Self { entries }
    }

    #[inline]
    pub(crate) fn sample(&self, temp_k: f64) -> [f64; 3] {
        if temp_k <= BB_MIN_K {
            return [0.0, 0.0, 0.0];
        }
        let u = clamp_f64((temp_k - BB_MIN_K) / (BB_MAX_K - BB_MIN_K), 0.0, 1.0);
        let f = u * (BB_LUT_LEN - 1) as f64;
        let i0 = (f as usize).min(BB_LUT_LEN - 1);
        let i1 = (i0 + 1).min(BB_LUT_LEN - 1);
        let frac = f - i0 as f64;
        let a = self.entries[i0];
        let b = self.entries[i1];
        [
            a[0] + (b[0] - a[0]) * frac,
            a[1] + (b[1] - a[1]) * frac,
            a[2] + (b[2] - a[2]) * frac,
        ]
    }
}

/// Computes the glowing surface incandescence strength (`0..=1`) and effective
/// radiating colour from core temperature and crust thickness.
#[inline]
pub(crate) fn cell_incandescence(
    h: f64,
    temp_k: f64,
    crust_m: f64,
    ix: usize,
    iz: usize,
    lut: &BlackbodyLut,
) -> (f64, [f64; 3]) {
    if h <= 0.02 || temp_k <= BB_MIN_K {
        return (0.0, [0.0, 0.0, 0.0]);
    }
    let f_open = open_crust_fraction(crust_m);
    let t_crust = crust_surface_temp(temp_k, crust_m, 295.0);
    // Subtle ropy pahoehoe fissure modulation so crusted channels show glowing cracks.
    let fissure = 0.5 + 0.5 * sin(ix as f64 * 1.7 + sin(iz as f64 * 1.3));
    let crack_boost = if crust_m > 0.03 {
        f_open * (0.65 + 0.70 * fissure)
    } else {
        1.0
    };
    let core_rgb = lut.sample(temp_k);
    let skin_rgb = lut.sample(t_crust);
    let w_open = clamp_f64(crack_boost, 0.0, 1.0);
    let rgb = [
        core_rgb[0] * w_open + skin_rgb[0] * (1.0 - w_open),
        core_rgb[1] * w_open + skin_rgb[1] * (1.0 - w_open),
        core_rgb[2] * w_open + skin_rgb[2] * (1.0 - w_open),
    ];
    let strength = rgb[0].max(rgb[1]).max(rgb[2]);
    (strength, rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `BlackbodyLut::sample` returns black at or below `BB_MIN_K`,
    /// increases smoothly across incandescent magma temperatures, and clamps
    /// cleanly above `BB_MAX_K`.
    #[test]
    fn blackbody_lut_ramps_from_dark_cutoff_to_bright_core() {
        let lut = BlackbodyLut::new();
        assert_eq!(lut.sample(300.0), [0.0, 0.0, 0.0]);
        assert_eq!(lut.sample(BB_MIN_K), [0.0, 0.0, 0.0]);

        let warm = lut.sample(1050.0);
        let hot = lut.sample(1450.0);
        let clamped = lut.sample(2200.0);
        assert!(warm[0] > 0.0 && hot[0] > warm[0]);
        assert!(hot[1] > warm[1]);
        assert_eq!(clamped, lut.sample(BB_MAX_K));
    }

    /// Verifies `cell_incandescence` is zero for dry or sub-750 K cells and
    /// dims appropriately when thick crust covers a hot lava core.
    #[test]
    fn cell_incandescence_respects_dry_cold_and_crust_attenuation() {
        let lut = BlackbodyLut::new();
        assert_eq!(cell_incandescence(0.01, 1400.0, 0.0, 4, 4, &lut).0, 0.0);
        assert_eq!(cell_incandescence(1.0, BB_MIN_K, 0.0, 4, 4, &lut).0, 0.0);

        let (bare_s, bare_rgb) = cell_incandescence(1.2, 1420.0, 0.0, 4, 4, &lut);
        let (crusted_s, _) = cell_incandescence(1.2, 1420.0, 0.35, 4, 4, &lut);
        assert!(bare_s > 0.5 && bare_rgb[0] >= bare_rgb[2]);
        assert!(crusted_s < bare_s);
    }
}
