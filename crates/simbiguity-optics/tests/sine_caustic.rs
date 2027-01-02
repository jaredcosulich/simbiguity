//! Acceptance tests for pool-floor caustic irradiance under a small-slope
//! sinusoidal water surface `h(x) = A cos(k x)` lit by overhead sunlight.
//!
//! For small slopes (`A k << 1`), a ray entering at `x` lands at
//! `X(x) = x - z (1 - 1/n) A k sin(k x)`, giving floor irradiance relative to
//! a flat surface:
//!
//! ```text
//! E(x) / E_flat = 1 / (1 - (z / z_c) cos(k x)),   z_c = n / ((n - 1) A k²)
//! ```
//!
//! At half the cusp depth (`z = z_c / 2`) the floor beneath a crest receives
//! `2.000` times flat light and beneath a trough `0.6667`; at the cusp depth
//! (`z = z_c`) the trough receives `0.5000` and crest brightness peaks.

use core::f64::consts::TAU;

use simbiguity_math::Vec3;
use simbiguity_optics::{caustic_irradiance_grid, WATER_REFRACTIVE_INDEX};

const WIDTH: usize = 256;
const HEIGHT: usize = 8;
const PERIOD_CELLS: usize = 64;
const CELL_SIZE_M: f64 = 0.002;
const WAVELENGTH_M: f64 = PERIOD_CELLS as f64 * CELL_SIZE_M; // 0.128 m
const TARGET_CUSP_DEPTH_M: f64 = 2.0;

const CREST_COL: usize = 0;
const TROUGH_COL: usize = PERIOD_CELLS / 2;

/// Wavenumber `k = 2π / λ` (m⁻¹).
fn wavenumber() -> f64 {
    TAU / WAVELENGTH_M
}

/// Wave amplitude `A = n / ((n - 1) z_c k²)` (m) that places the caustic cusp
/// at `TARGET_CUSP_DEPTH_M`.
fn wave_amplitude_m() -> f64 {
    let n = WATER_REFRACTIVE_INDEX;
    let k = wavenumber();
    n / ((n - 1.0) * TARGET_CUSP_DEPTH_M * k * k)
}

/// Closed-form cusp depth `z_c = n / ((n - 1) A k²)` (m) for amplitude `a`.
fn cusp_depth_m(a: f64) -> f64 {
    let n = WATER_REFRACTIVE_INDEX;
    let k = wavenumber();
    n / ((n - 1.0) * a * k * k)
}

/// Builds the 256 × 8 height field `h(x) = A cos(2π i / 64)` uniform along z.
fn sine_wave_heights(amplitude: f64) -> Vec<f64> {
    let mut heights = vec![0.0_f64; WIDTH * HEIGHT];
    for i in 0..WIDTH {
        let h = amplitude * (TAU * i as f64 / PERIOD_CELLS as f64).cos();
        for j in 0..HEIGHT {
            heights[j * WIDTH + i] = h;
        }
    }
    heights
}

/// Inverts the monotonic paraxial ray map `X(x) = x - (z / (z_c k)) sin(k x)`
/// for `z <= z_c` by bisection to find `X⁻¹(target)`.
fn invert_ray_map(target: f64, depth: f64, z_c: f64, k: f64) -> f64 {
    let coeff = depth / (z_c * k);
    let mut lo = target - 0.5 * WAVELENGTH_M;
    let mut hi = target + 0.5 * WAVELENGTH_M;
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let mapped = mid - coeff * (k * mid).sin();
        if mapped < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Exact flux-averaged irradiance ratio `(X⁻¹(b) - X⁻¹(a)) / (b - a)` into the
/// floor bin `[center - cell/2, center + cell/2]` for `z <= z_c`.
fn exact_bin_ratio(center: f64, depth: f64, z_c: f64) -> f64 {
    let k = wavenumber();
    let half = 0.5 * CELL_SIZE_M;
    let x_lo = invert_ray_map(center - half, depth, z_c, k);
    let x_hi = invert_ray_map(center + half, depth, z_c, k);
    (x_hi - x_lo) / CELL_SIZE_M
}

/// Verifies closed-form `z_c` and `A` agree with the reference values to `1e-6`.
fn verified_wave_params() -> (f64, f64) {
    let a = wave_amplitude_m();
    let z_c = cusp_depth_m(a);
    assert!(
        (z_c - 2.000).abs() <= 1.0e-6,
        "computed z_c = {z_c:.9} m must match 2.000 m within 1e-6"
    );
    assert!(
        (a - 0.000_830_594).abs() <= 1.0e-6,
        "computed A = {a:.9} m must match 0.8306 mm within 1e-6"
    );
    (a, z_c)
}

/// At half the cusp depth (`z = z_c / 2 = 1.0 m`), the floor bin directly
/// beneath a sinusoidal wave crest receives `E / E_flat = 1 / (1 - 1/2) = 2.000`
/// within `±1%`.
#[test]
fn sine_wave_crest_doubles_floor_light_at_half_cusp_depth() {
    let (a, z_c) = verified_wave_params();
    let depth = 0.5 * z_c;
    let expected = 1.0 / (1.0 - depth / z_c);
    assert!((expected - 2.000).abs() <= 1.0e-6);

    let heights = sine_wave_heights(a);
    let map = caustic_irradiance_grid(
        &heights,
        WIDTH,
        HEIGHT,
        CELL_SIZE_M,
        Vec3::Y,
        depth,
        WATER_REFRACTIVE_INDEX,
    )
    .expect("caustic_irradiance_grid succeeds for sinusoidal wave");

    let measured = map.ratio(CREST_COL, 0);
    let exact_bin = exact_bin_ratio(0.0, depth, z_c);
    let rel = (measured - expected).abs() / expected;
    assert!(
        rel <= 0.01,
        "crest ratio at z = {depth:.3} m was {measured:.6} vs closed-form {expected:.6} \
         (exact bin {exact_bin:.6}, rel {:.3}% > 1%)",
        rel * 100.0
    );
}

/// At half the cusp depth (`z = z_c / 2 = 1.0 m`), the floor bin directly
/// beneath a sinusoidal wave trough receives `E / E_flat = 1 / (1 + 1/2) = 0.6667`
/// within `±1%`.
#[test]
fn sine_wave_trough_gets_two_thirds_light_at_half_cusp_depth() {
    let (a, z_c) = verified_wave_params();
    let depth = 0.5 * z_c;
    let expected = 1.0 / (1.0 + depth / z_c);
    assert!((expected - 2.0 / 3.0).abs() <= 1.0e-6);
    assert!((expected - 0.6667).abs() <= 1.0e-4);

    let heights = sine_wave_heights(a);
    let map = caustic_irradiance_grid(
        &heights,
        WIDTH,
        HEIGHT,
        CELL_SIZE_M,
        Vec3::Y,
        depth,
        WATER_REFRACTIVE_INDEX,
    )
    .expect("caustic_irradiance_grid succeeds for sinusoidal wave");

    let measured = map.ratio(TROUGH_COL, 0);
    let exact_bin = exact_bin_ratio(0.5 * WAVELENGTH_M, depth, z_c);
    let rel = (measured - expected).abs() / expected;
    assert!(
        rel <= 0.01,
        "trough ratio at z = {depth:.3} m was {measured:.6} vs closed-form {expected:.6} \
         (exact bin {exact_bin:.6}, rel {:.3}% > 1%)",
        rel * 100.0
    );
}

/// At the cusp depth (`z = z_c = 2.0 m`), the floor bin directly beneath a
/// sinusoidal wave trough receives `E / E_flat = 1 / (1 + 1) = 0.5000`
/// within `±1%`.
#[test]
fn sine_wave_trough_gets_half_light_at_cusp_depth() {
    let (a, z_c) = verified_wave_params();
    let depth = z_c;
    let expected = 1.0 / (1.0 + depth / z_c);
    assert!((expected - 0.5000).abs() <= 1.0e-6);

    let heights = sine_wave_heights(a);
    let map = caustic_irradiance_grid(
        &heights,
        WIDTH,
        HEIGHT,
        CELL_SIZE_M,
        Vec3::Y,
        depth,
        WATER_REFRACTIVE_INDEX,
    )
    .expect("caustic_irradiance_grid succeeds for sinusoidal wave");

    let measured = map.ratio(TROUGH_COL, 0);
    let exact_bin = exact_bin_ratio(0.5 * WAVELENGTH_M, depth, z_c);
    let rel = (measured - expected).abs() / expected;
    assert!(
        rel <= 0.01,
        "trough ratio at z = {depth:.3} m was {measured:.6} vs closed-form {expected:.6} \
         (exact bin {exact_bin:.6}, rel {:.3}% > 1%)",
        rel * 100.0
    );
}

/// Scanning floor depth from 1.50 m to 2.50 m in 1 cm steps finds the
/// brightest crest illumination at `z = z_c = 2.000 m` within `±3%`.
///
/// For a pure sinusoid `X(x) = (1 - z/z_c) x + (z/(6 z_c)) k² x³`, positive
/// cubic aberration shifts the maximum of a finite floor bin `Δx` past `z_c`
/// by `(3/(4√2) · k Δx)^(2/3)`, so this scan uses `Δx = λ / 1024 = 0.125 mm`
/// on a `1024 × 2` grid (same 2048 cell count and identical wave `λ, A, z_c`),
/// keeping the geometric finite-bin shift below `2%`.
#[test]
fn sine_wave_crest_is_brightest_at_cusp_depth() {
    const CUSP_PERIOD_CELLS: usize = 1024;
    const CUSP_WIDTH: usize = 1024;
    const CUSP_HEIGHT: usize = 2;
    const CUSP_CELL_SIZE_M: f64 = WAVELENGTH_M / CUSP_PERIOD_CELLS as f64;

    let (a, z_c) = verified_wave_params();
    let mut heights = vec![0.0_f64; CUSP_WIDTH * CUSP_HEIGHT];
    for i in 0..CUSP_WIDTH {
        let h = a * (TAU * i as f64 / CUSP_PERIOD_CELLS as f64).cos();
        for j in 0..CUSP_HEIGHT {
            heights[j * CUSP_WIDTH + i] = h;
        }
    }

    let mut best_depth = 0.0_f64;
    let mut best_ratio = 0.0_f64;
    for step in 0..=100 {
        let depth = 1.50 + step as f64 * 0.01;
        let map = caustic_irradiance_grid(
            &heights,
            CUSP_WIDTH,
            CUSP_HEIGHT,
            CUSP_CELL_SIZE_M,
            Vec3::Y,
            depth,
            WATER_REFRACTIVE_INDEX,
        )
        .expect("caustic_irradiance_grid succeeds during cusp depth scan");
        let crest = map.ratio(CREST_COL, 0);
        if crest > best_ratio {
            best_ratio = crest;
            best_depth = depth;
        }
    }

    let rel = (best_depth - z_c).abs() / z_c;
    assert!(
        rel <= 0.03,
        "brightest crest depth {best_depth:.3} m (ratio {best_ratio:.4}) deviated from \
         z_c = {z_c:.3} m (rel {:.2}% > 3%)",
        rel * 100.0
    );
}

/// Because `h(x)` is uniform along z, all 8 rows of the floor irradiance map
/// must agree within `1e-12` at both `z = z_c / 2` and `z = z_c`.
#[test]
fn sine_wave_rows_are_identical() {
    let (a, z_c) = verified_wave_params();
    let heights = sine_wave_heights(a);

    for depth in [0.5 * z_c, z_c] {
        let map = caustic_irradiance_grid(
            &heights,
            WIDTH,
            HEIGHT,
            CELL_SIZE_M,
            Vec3::Y,
            depth,
            WATER_REFRACTIVE_INDEX,
        )
        .expect("caustic_irradiance_grid succeeds for row-uniformity check");

        let mut max_diff = 0.0_f64;
        for j in 1..HEIGHT {
            for i in 0..WIDTH {
                let diff = (map.ratio(i, j) - map.ratio(i, 0)).abs();
                if diff > max_diff {
                    max_diff = diff;
                }
            }
        }
        assert!(
            max_diff <= 1.0e-12,
            "row-to-row difference at z = {depth:.3} m was {max_diff:.3e} (> 1e-12)"
        );
    }
}
