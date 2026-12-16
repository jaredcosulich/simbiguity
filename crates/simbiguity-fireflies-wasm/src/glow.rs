//! Pure firefly bioluminescence colour, 8-bin HDR brightness bucketing,
//! and cluster firelight extraction.

use std::vec::Vec;

use simbiguity_colour::{spectrum_to_linear_srgb, Spectrum};
use simbiguity_math::{float, Vec3};
use simbiguity_render::LightSource;
use simbiguity_rhythms::Swarm;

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

/// Buckets every firefly in `swarm` into 8 brightness bins from `Swarm::flashes()`.
///
/// Every fly is placed into exactly one bin, so the sum of lengths across all
/// 8 bins always equals `swarm.len()`.
pub fn bin_flashes(swarm: &Swarm) -> [Vec<Vec3>; NUM_BRIGHTNESS_BINS] {
    let mut bins: [Vec<Vec3>; NUM_BRIGHTNESS_BINS] = core::array::from_fn(|_| Vec::new());
    let positions = swarm.positions();
    let flashes = swarm.flashes();
    for (&pos, &flash) in positions.iter().zip(flashes.iter()) {
        let idx = flash_bin_index(flash);
        bins[idx].push(pos);
    }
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
    const GRID: usize = 8;
    const QUERY_Y: f64 = 1.1;
    const MIN_INTENSITY: f64 = 0.08;

    if swarm.is_empty() || !field_size.is_finite() || field_size <= 0.0 {
        return Vec::new();
    }

    let half = 0.5 * field_size;
    let cell = field_size / GRID as f64;
    let query_r = cell * 0.85;

    let mut grid_intensity = [0.0f64; GRID * GRID];
    let mut grid_score = [0.0f64; GRID * GRID];

    for gz in 0..GRID {
        let z = -half + (gz as f64 + 0.5) * cell;
        for gx in 0..GRID {
            let x = -half + (gx as f64 + 0.5) * cell;
            let pt = Vec3::new(x, QUERY_Y, z);
            let intensity = swarm.flash_intensity_at(pt, query_r);
            if intensity >= MIN_INTENSITY {
                let order = swarm.local_order_at(pt, query_r).r;
                let idx = gz * GRID + gx;
                grid_intensity[idx] = intensity;
                // Prefer coherent bright clusters while keeping strong flashes lit.
                grid_score[idx] = intensity * (0.65 + 0.35 * order);
            }
        }
    }

    // Keep top MAX_FIRELIGHTS peaks by deterministic descending score (no quicksort codegen).
    let mut top: [(f64, usize, usize); MAX_FIRELIGHTS] = [(0.0, 0, 0); MAX_FIRELIGHTS];
    let mut top_len: usize = 0;
    for gz in 0..GRID {
        for gx in 0..GRID {
            let idx = gz * GRID + gx;
            let val = grid_score[idx];
            if val <= 0.0 {
                continue;
            }
            let mut is_max = true;
            for dz in -1isize..=1 {
                let nz = gz as isize + dz;
                if !(0..GRID as isize).contains(&nz) {
                    continue;
                }
                for dx in -1isize..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let nx = gx as isize + dx;
                    if !(0..GRID as isize).contains(&nx) {
                        continue;
                    }
                    let n_idx = (nz as usize) * GRID + (nx as usize);
                    let n_val = grid_score[n_idx];
                    if n_val > val || (n_val == val && n_idx < idx) {
                        is_max = false;
                        break;
                    }
                }
                if !is_max {
                    break;
                }
            }
            if is_max {
                let mut pos = top_len;
                while pos > 0
                    && (val > top[pos - 1].0
                        || (val == top[pos - 1].0 && (gz, gx) < (top[pos - 1].2, top[pos - 1].1)))
                {
                    if pos < MAX_FIRELIGHTS {
                        top[pos] = top[pos - 1];
                    }
                    pos -= 1;
                }
                if pos < MAX_FIRELIGHTS {
                    top[pos] = (val, gx, gz);
                    if top_len < MAX_FIRELIGHTS {
                        top_len += 1;
                    }
                }
            }
        }
    }

    let positions = swarm.positions();
    let flashes = swarm.flashes();
    let r2 = query_r * query_r;

    let mut lights = Vec::with_capacity(top_len);
    for &(_, gx, gz) in &top[..top_len] {
        let cx = -half + (gx as f64 + 0.5) * cell;
        let cz = -half + (gz as f64 + 0.5) * cell;
        let center = Vec3::new(cx, QUERY_Y, cz);

        let mut weight_sum = 0.0;
        let mut weighted_pos = Vec3::ZERO;
        for (&p, &f) in positions.iter().zip(flashes.iter()) {
            if f <= 0.05 {
                continue;
            }
            let d = p - center;
            if d.x * d.x + d.z * d.z <= r2 {
                weight_sum += f;
                weighted_pos += p * f;
            }
        }

        let centroid = if weight_sum > 1e-6 {
            weighted_pos * (1.0 / weight_sum)
        } else {
            center
        };

        // Luminous flux scales from summed flash so synchronous clusters cast
        // warm yellow-green light across nearby moonlit grass tips (~0.1–1.0 lx).
        let flux_driver = weight_sum.max(grid_intensity[gz * GRID + gx]);
        let raw_lumens = flux_driver * 2.4;
        let lumens = crate::terrain::clamp_f64(raw_lumens, 0.8, 45.0);
        lights.push(LightSource::sphere(
            centroid,
            FIRELIGHT_RADIUS_M,
            lumens,
            FIRELIGHT_RANGE_M,
            color,
        ));
    }

    lights
}
