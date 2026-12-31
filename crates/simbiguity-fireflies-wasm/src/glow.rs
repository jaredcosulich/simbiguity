//! Pure firefly bioluminescence colour, 8-bin HDR brightness bucketing,
//! and cluster firelight extraction.

use std::vec::Vec;

use simbiguity_colour::{spectrum_to_linear_srgb, Spectrum};
use simbiguity_math::{float, Vec3};
use simbiguity_render::LightSource;
use simbiguity_rhythms::Swarm;

pub(crate) use crate::firelight::firelight_into;

/// Peak wavelength of *Photinus* firefly bioluminescence, nanometres.
pub const FIREFLY_PEAK_NM: f64 = 562.0;

/// Full width at half maximum of the *Photinus* emission spectrum, nanometres.
pub const FIREFLY_FWHM_NM: f64 = 60.0;

/// Number of instanced brightness bins (max quantisation error ≤ 1/16 of peak).
pub const NUM_BRIGHTNESS_BINS: usize = 8;

/// Maximum dynamic point lights allocated to firefly flash clusters
/// (`MAX_LIGHTS = 8`, slot 0 is the moon).
pub const MAX_FIRELIGHTS: usize = 7;

/// Peak exposed HDR emissive intensity for a firefly at full flash (`flash = 1.0`).
///
/// Chosen so that under full-moon exposure (`EV100 ≈ -2.3`, `1 / exposure ≈ 0.244 cd/m²`),
/// a flashing firefly exceeds the photopic threshold (`~5 cd/m²`) and blooms vividly
/// while retaining its yellow-green chromaticity through the mesopic vision stage.
pub const PEAK_EMISSIVE: f32 = 14.0;

/// Physical radius of each cluster sphere light, metres (5 mm).
pub const FIRELIGHT_RADIUS_M: f64 = 0.005;

/// Attenuation cut-off range for firelight point lights, metres.
pub const FIRELIGHT_RANGE_M: f64 = 12.0;

/// Normalised bin-centre emissive multipliers for the 8 brightness buckets.
///
/// Bin 0 covers unlit/dim resting fireflies (`flash < 1/8`) with zero emissive
/// glow so dark flies do not shine; bins 1..=7 sit at `(k + 0.5) / 8`, giving
/// `≤ 1/16`-of-peak quantisation across the glowing decay curve.
pub const BIN_CENTERS: [f32; NUM_BRIGHTNESS_BINS] = [
    0.0,
    1.5 / 8.0,
    2.5 / 8.0,
    3.5 / 8.0,
    4.5 / 8.0,
    5.5 / 8.0,
    6.5 / 8.0,
    7.5 / 8.0,
];

/// Computes the linear sRGB colour of a *Photinus* firefly bioluminescent flash
/// from a 562 nm Gaussian spectrum (`FWHM = 60 nm`) via `simbiguity-colour`.
///
/// Normalised so the brightest linear RGB channel equals `1.0`, preserving exact
/// chromaticity while letting per-bin emissive strength control radiance.
pub fn firefly_rgb() -> [f32; 3] {
    let sigma = FIREFLY_FWHM_NM / (2.0 * float::sqrt(2.0 * core::f64::consts::LN_2));
    let inv_two_sigma2 = 0.5 / (sigma * sigma);
    let spectrum = Spectrum::from_fn(|nm| {
        let d = nm - FIREFLY_PEAK_NM;
        float::exp(-d * d * inv_two_sigma2)
    });
    let lin = spectrum_to_linear_srgb(&spectrum);
    let peak = lin[0].max(lin[1]).max(lin[2]).max(1e-12);
    [
        (lin[0] / peak) as f32,
        (lin[1] / peak) as f32,
        (lin[2] / peak) as f32,
    ]
}

/// Maps a single firefly's flash intensity in `[0, 1]` to its brightness bin `0..8`.
#[inline]
pub fn flash_bin_index(flash: f64) -> usize {
    if !flash.is_finite() || flash <= 0.0 {
        return 0;
    }
    let clamped = flash.min(1.0);
    let idx = float::floor(clamped * NUM_BRIGHTNESS_BINS as f64) as usize;
    idx.min(NUM_BRIGHTNESS_BINS - 1)
}

/// Returns the emissive strength ratio (`emissive / peak_bin_emissive`) for a flash in `[0, 1]`.
#[inline]
pub fn emissive_ratio_for_flash(flash: f64) -> f32 {
    let idx = flash_bin_index(flash);
    BIN_CENTERS[idx] / BIN_CENTERS[NUM_BRIGHTNESS_BINS - 1]
}

/// Buckets every firefly in `swarm` into caller-owned `bins` from `Swarm::flashes()`.
///
/// Clears each bin in place so warm frames reuse capacity without heap allocation.
pub(crate) fn bin_flashes_into(swarm: &Swarm, bins: &mut [Vec<Vec3>; NUM_BRIGHTNESS_BINS]) {
    for bin in bins.iter_mut() {
        bin.clear();
    }
    let positions = swarm.positions();
    let flashes = swarm.flashes();
    for (&pos, &flash) in positions.iter().zip(flashes.iter()) {
        let idx = flash_bin_index(flash);
        bins[idx].push(pos);
    }
}

/// Buckets every firefly in `swarm` into caller-owned `bins`, adding precomputed
/// terrain heights `ground_y[i]` to each firefly's `y` coordinate.
///
/// Clears each bin in place so warm frames reuse capacity without heap allocation.
#[cfg(test)]
pub(crate) fn bin_flashes_with_ground_into(
    swarm: &Swarm,
    ground_y: &[f64],
    bins: &mut [Vec<Vec3>; NUM_BRIGHTNESS_BINS],
) {
    for bin in bins.iter_mut() {
        bin.clear();
    }
    let positions = swarm.positions();
    let flashes = swarm.flashes();
    for ((&pos, &flash), &gy) in positions.iter().zip(flashes.iter()).zip(ground_y.iter()) {
        let idx = flash_bin_index(flash);
        bins[idx].push(Vec3::new(pos.x, pos.y + gy, pos.z));
    }
}

/// Buckets every firefly in `swarm` into 8 brightness bins from `Swarm::flashes()`.
///
/// Every fly is placed into exactly one bin, so the sum of lengths across all
/// 8 bins always equals `swarm.len()`.
pub fn bin_flashes(swarm: &Swarm) -> [Vec<Vec3>; NUM_BRIGHTNESS_BINS] {
    let mut bins: [Vec<Vec3>; NUM_BRIGHTNESS_BINS] = core::array::from_fn(|_| Vec::new());
    bin_flashes_into(swarm, &mut bins);
    bins
}

/// Extracts up to [`MAX_FIRELIGHTS`] (7) spherical point lights from the brightest
/// flashing clusters in `swarm`.
///
/// Evaluates `Swarm::flash_intensity_at` and `Swarm::local_order_at` across an
/// 8×8 coarse grid covering the meadow, applies 3×3 non-maximum suppression, and
/// places a `LightSource::sphere` (radius 5 mm) at each winning cluster's
/// flash-weighted centroid with luminous flux proportional to summed flash.
pub fn firelight(swarm: &Swarm, field_size: f64, color: [f32; 3]) -> Vec<LightSource> {
    let mut lights = Vec::with_capacity(MAX_FIRELIGHTS);
    firelight_into(swarm, field_size, color, &mut lights);
    lights
}
