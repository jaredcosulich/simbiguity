//! Real-time performance budget checks for `simbiguity-optics` pool-floor caustics.
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-optics` library
//! crate with `[profile.dev.package.simbiguity-optics] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

use core::f64::consts::TAU;
use std::time::Instant;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::{
    caustic_irradiance, caustic_irradiance_grid_rgb_into, SpectralCausticMap, WATER_DISPERSION_RGB,
    WATER_REFRACTIVE_INDEX,
};

/// Computing a `256 × 256` caustic irradiance map must stay within the
/// `<= 2 ms` real-time budget so games and interactive demos can run it
/// every frame.
#[test]
#[ignore = "realtime_budget"]
fn caustics_256x256() {
    let grid_size = 256;
    let inv_grid = 1.0 / grid_size as f64;
    let cell = 0.015;
    let mut heights = vec![0.0; grid_size * grid_size];
    for j in 0..grid_size {
        let v = j as f64 * inv_grid;
        for i in 0..grid_size {
            let u = i as f64 * inv_grid;
            heights[j * grid_size + i] =
                0.004 * float::sin(TAU * 4.0 * u) * float::cos(TAU * 3.0 * v);
        }
    }
    let sun = Vec3::new(0.25, 0.94, 0.22);

    // Warmup
    let _ = caustic_irradiance(&heights, cell, sun, 1.0, WATER_REFRACTIVE_INDEX)
        .unwrap_or_else(|e| panic!("{e}"));

    let mut samples_ms = [0.0_f64; 7];
    for slot in &mut samples_ms {
        let start = Instant::now();
        let map = caustic_irradiance(&heights, cell, sun, 1.0, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        *slot = start.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(map.peak_ratio());
    }
    samples_ms.sort_by(f64::total_cmp);
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 2.0,
        "caustics_256x256 median {median_ms:.3} ms exceeded 2.0 ms budget (samples: {samples_ms:?})"
    );
}

/// Computing a `128 × 128` dispersive RGB caustic irradiance map via the
/// reusable-buffer single-pass kernel must stay within `<= 1.5 ms` at p99
/// over 120 samples.
#[test]
#[ignore = "realtime_budget"]
fn spectral_caustics_128x128_step() {
    const SAMPLES: usize = 120;
    const BUDGET_MS: f64 = 1.5;

    let grid_size = 128;
    let inv_grid = 1.0 / grid_size as f64;
    let cell = 0.015;
    let mut heights = vec![0.0; grid_size * grid_size];
    for j in 0..grid_size {
        let v = j as f64 * inv_grid;
        for i in 0..grid_size {
            let u = i as f64 * inv_grid;
            heights[j * grid_size + i] =
                0.004 * float::sin(TAU * 4.0 * u) * float::cos(TAU * 3.0 * v);
        }
    }
    let sun = Vec3::new(0.25, 0.94, 0.22);

    let mut out = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    // Single explicit warm-up to size buffers before recording 120 samples.
    caustic_irradiance_grid_rgb_into(
        &heights,
        grid_size,
        grid_size,
        cell,
        sun,
        1.0,
        WATER_DISPERSION_RGB,
        &mut out,
        &mut scratch,
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let stats = FramePacingStats::record(SAMPLES, |_| {
        caustic_irradiance_grid_rgb_into(
            &heights,
            grid_size,
            grid_size,
            cell,
            sun,
            1.0,
            WATER_DISPERSION_RGB,
            &mut out,
            &mut scratch,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        std::hint::black_box(out.peak_ratio_rgb());
    });
    println!("{}", stats.summary("spectral_caustics_128x128_step"));
    stats
        .check_budget(BUDGET_MS, true, "spectral_caustics_128x128_step")
        .unwrap_or_else(|e| panic!("{e}"));
}
