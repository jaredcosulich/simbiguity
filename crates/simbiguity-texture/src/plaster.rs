//! Plaster: a hand-trowelled lime wall.
//!
//! A plasterer's float leaves broad, shallow undulations; the lime itself
//! has a fine sandy tooth; and the colour drifts a little where the mix was
//! wetter or drier. Each is one layer of noise at its own scale: warped fBm
//! for the trowel, fine fBm for the sand, very low frequency for the
//! colour.

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{apply_albedo_gain, smoothstep, TextureError};

/// Warm off-white lime, linear RGB (anchored to `simbiguity-materials`'
/// `"lime-plaster"`).
pub const LIME: [f64; 3] = [0.75, 0.72, 0.65];

/// Calibrated parameters for hand-trowelled lime plaster, adding
/// photograph-fitted trowel sweeps, mid-scale lime aggregate, sandy tooth
/// and hairline shrinkage marks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlasterParams {
    /// Base lime linear RGB anchored to `simbiguity-materials`.
    pub base_albedo: [f64; 3],
    /// Base perceptual roughness anchored to `simbiguity-materials`.
    pub base_roughness: f64,
    /// Trowel undulation base frequency across 1 m.
    pub trowel_freq: u32,
    /// Domain warp amplitude for trowel sweeps.
    pub trowel_warp: f64,
    /// Tonal shift from trowel burnishing.
    pub trowel_color: f64,
    /// Trowel relief height, metres.
    pub trowel_height: f64,
    /// Mid-scale lime aggregate / float frequency.
    pub mid_freq: u32,
    /// Mid-scale aggregate tonal amplitude.
    pub mid_color: f64,
    /// Fine sandy tooth frequency.
    pub sand_freq: u32,
    /// Fine sandy tooth tonal amplitude.
    pub sand_color: f64,
    /// Fine sandy tooth height, metres.
    pub sand_height: f64,
    /// Broad damp/dry wash tonal drift amplitude.
    pub tone_amp: f64,
    /// Hairline shrinkage micro-fissure strength, `0..=1`.
    pub crack_amp: f64,
    /// Roughness variation amplitude across trowel marks and sand.
    pub roughness_spread: f64,
    /// Per-channel calibration gain locking mean linear albedo onto the
    /// `simbiguity-materials` measurement.
    pub albedo_gain: [f64; 3],
}

impl Default for PlasterParams {
    fn default() -> PlasterParams {
        PlasterParams {
            base_albedo: LIME,
            base_roughness: 0.90,
            trowel_freq: 3,
            trowel_warp: 0.35,
            trowel_color: 0.02,
            trowel_height: 0.004,
            mid_freq: 14,
            mid_color: 0.02,
            sand_freq: 64,
            sand_color: 0.03,
            sand_height: 0.0002,
            tone_amp: 0.05,
            crack_amp: 0.0,
            roughness_spread: 0.06,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

/// Evaluates one texel of lime plaster at `(u, v)`.
fn plaster_sample(noise: &Noise, params: &PlasterParams, u: f64, v: f64) -> Sample {
    let tf = params.trowel_freq.max(1);
    let mf = params.mid_freq.max(1);
    let sf = params.sand_freq.max(1);
    let trowel = noise.warped(u, v, tf, tf, 4, 0.5, params.trowel_warp);
    let mid = noise.fbm(u + 0.17, v + 0.31, mf, mf, 3, 0.5);
    let sand = noise.fbm(u, v, sf, sf, 2, 0.5);
    let tone = noise.fbm(u + 0.5, v, 2, 2, 3, 0.5);
    // Hairline lime shrinkage fissures where warped noise crosses zero.
    let ridge = noise.warped(u + 0.23, v + 0.67, 6, 6, 3, 0.5, 0.3).abs();
    let crack = params.crack_amp.clamp(0.0, 1.0) * (1.0 - smoothstep(0.0, 0.035, ridge));
    let factor =
        ((1.0 + params.tone_amp * tone + params.mid_color * mid + params.sand_color * sand
            - params.trowel_color * trowel)
            * (1.0 - 0.35 * crack))
            .max(0.05);
    let base = [
        params.base_albedo[0] * factor,
        params.base_albedo[1] * factor,
        params.base_albedo[2] * factor,
    ];
    Sample {
        albedo: apply_albedo_gain(base, params.albedo_gain),
        roughness: (params.base_roughness - params.roughness_spread * trowel
            + 0.5 * params.roughness_spread * sand
            + 0.08 * crack)
            .clamp(0.76, 0.99),
        metallic: 0.0,
        height: params.trowel_height * trowel
            + 0.25 * params.trowel_height * mid
            + params.sand_height * sand
            - 0.0012 * crack,
    }
}

/// A `size × size` tile of lime plaster covering one metre, baked from `params`.
pub fn plaster_with(
    params: &PlasterParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, 1.0, |u, v| plaster_sample(&noise, params, u, v))
}

/// A `size × size` tile of photograph-calibrated lime plaster covering one metre.
pub fn plaster(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    plaster_with(&crate::calibrated::PLASTER_PARAMS, seed, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plaster is a matte non-metal: no texel is metallic and every texel's
    /// roughness is between 0.75 and 1.
    #[test]
    fn plaster_is_matte_and_not_metal() {
        let Ok(m) = plaster(2, 32) else {
            panic!("bake failed")
        };
        for p in m.metal_rough.pixels.chunks(4) {
            assert_eq!(p[2], 0);
            assert!(p[1] >= 191, "roughness byte {}", p[1]);
        }
        assert_eq!(m.tile_metres, 1.0);
    }

    /// The trowel marks are real relief: the normal map is not flat
    /// everywhere.
    #[test]
    fn plaster_has_relief() {
        let Ok(m) = plaster(2, 32) else {
            panic!("bake failed")
        };
        assert!(m
            .normal
            .pixels
            .chunks(4)
            .any(|p| p[0] != 128 || p[1] != 128));
    }

    /// Increasing `crack_amp` darkens shrinkage fissures and lowers the mean
    /// albedo while adding crevice relief.
    #[test]
    fn plaster_crack_amp_darkens_hairline_fissures() {
        let base = PlasterParams {
            crack_amp: 0.0,
            ..PlasterParams::default()
        };
        let cracked = PlasterParams {
            crack_amp: 0.9,
            ..base
        };
        let (Ok(a), Ok(b)) = (plaster_with(&base, 3, 64), plaster_with(&cracked, 3, 64)) else {
            panic!("bake failed")
        };
        let mean_r = |m: &MaterialMaps| -> f64 {
            m.albedo
                .pixels
                .chunks(4)
                .map(|p| f64::from(p[0]))
                .sum::<f64>()
                / (m.albedo.width * m.albedo.height) as f64
        };
        assert!(mean_r(&b) < mean_r(&a));
        assert_ne!(a.normal.pixels, b.normal.pixels);
    }

    /// Increasing `mid_color` widens tonal variance at the mid aggregate scale.
    #[test]
    fn plaster_mid_color_increases_tonal_variance() {
        let smooth = PlasterParams {
            mid_color: 0.0,
            trowel_color: 0.0,
            sand_color: 0.0,
            tone_amp: 0.0,
            ..PlasterParams::default()
        };
        let varied = PlasterParams {
            mid_color: 0.25,
            ..smooth
        };
        let (Ok(a), Ok(b)) = (plaster_with(&smooth, 5, 32), plaster_with(&varied, 5, 32)) else {
            panic!("bake failed")
        };
        let span = |m: &MaterialMaps| -> u8 {
            let lo = m.albedo.pixels.chunks(4).map(|p| p[0]).min().unwrap_or(0);
            let hi = m.albedo.pixels.chunks(4).map(|p| p[0]).max().unwrap_or(0);
            hi - lo
        };
        assert_eq!(span(&a), 0);
        assert!(span(&b) > 20, "expected tonal spread, got {}", span(&b));
    }
}
