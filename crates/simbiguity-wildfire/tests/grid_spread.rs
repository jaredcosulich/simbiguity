//! Directional grid wildfire spread verification pinning the 48-neighbor MTT
//! solver against Rothermel (1972) head rates and Anderson (1983) focal-ellipse
//! flank and backing rates across calm, wind-driven, and sloped terrain.

use core::f64::consts::TAU;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_wildfire::{
    length_to_breadth_ratio, spread_rate, spread_rate_2d, FireEllipse, FuelModel, FuelMoisture,
    TerrainGrid, Wildfire,
};

const DEAD_MOISTURE: f64 = 0.06;
const CELL_SIZE_M: f64 = 4.0;
const WIND_SPEED_M_S: f64 = 3.5;
const UPSLOPE_TAN: f64 = 0.30;
const DIRECTIONAL_ANGLES_DEG: [f64; 5] = [0.0, 45.0, 90.0, 135.0, 180.0];

#[derive(Debug, Clone, Copy)]
struct RayFit {
    rate_m_s: f64,
    r_squared: f64,
    sample_count: usize,
}

struct GridRun {
    fire: Wildfire,
    ignition: (usize, usize),
    ellipse: FireEllipse,
    use_3d_distance: bool,
}

impl GridRun {
    /// Fits the spread rate along a ray at `theta_rad` (from `+x` toward `+z`).
    fn fit_ray(&self, theta_rad: f64) -> RayFit {
        let heights = self.use_3d_distance.then(|| self.fire.heights());
        let samples = sample_ray_points(
            self.fire.arrival_times(),
            heights,
            self.fire.width(),
            CELL_SIZE_M,
            self.ignition,
            theta_rad,
            self.fire.state().elapsed_s,
        );
        regress_outer_ray_samples(&samples, theta_rad)
    }
}

/// Marches a grid ray leaving `ignition = (col, row)` at angle `theta_rad`
/// and collects `(arrival_time_s, distance_m)` pairs for settled cells
/// (`arrival <= max_arrival_s`) until grid exit or the first unsettled cell.
fn sample_ray_points(
    arrival_times: &[f64],
    heights: Option<&[f64]>,
    width: usize,
    cell_size_m: f64,
    ignition: (usize, usize),
    theta_rad: f64,
    max_arrival_s: f64,
) -> Vec<(f64, f64)> {
    let height = arrival_times.len() / width;
    let (ig_col, ig_row) = ignition;
    let h0 = heights.map_or(0.0, |h| h[ig_row * width + ig_col]);
    let (cos_t, sin_t) = (theta_rad.cos(), theta_rad.sin());
    let step = 1.0 / cos_t.abs().max(sin_t.abs());

    let mut samples = Vec::new();
    let mut prev: Option<(usize, usize)> = None;
    for k in 1usize.. {
        let ci = (ig_col as f64 + (k as f64) * step * cos_t).round() as isize;
        let ri = (ig_row as f64 + (k as f64) * step * sin_t).round() as isize;
        if ci < 0 || ri < 0 || ci >= width as isize || ri >= height as isize {
            break;
        }
        let (c, r) = (ci as usize, ri as usize);
        if prev == Some((c, r)) {
            continue;
        }
        prev = Some((c, r));
        let idx = r * width + c;
        let t = arrival_times[idx];
        if !t.is_finite() || t > max_arrival_s {
            break;
        }
        let dx_m = (c as f64 - ig_col as f64) * cell_size_m;
        let dz_m = (r as f64 - ig_row as f64) * cell_size_m;
        let dh_m = heights.map_or(0.0, |h| h[idx] - h0);
        samples.push((t, (dx_m * dx_m + dz_m * dz_m + dh_m * dh_m).sqrt()));
    }
    samples
}

/// Fits `d = intercept + rate_m_s * t` over the outer 60% of `(time_s, distance_m)`
/// ray samples (`d >= 0.4 * max_dist`) and returns the slope, `R²`, and count.
fn regress_outer_ray_samples(samples: &[(f64, f64)], theta_rad: f64) -> RayFit {
    assert!(
        samples.len() >= 5,
        "ray at {:.1} deg reached only {} cells; need at least 5",
        theta_rad.to_degrees(),
        samples.len()
    );
    let cutoff = 0.4 * samples.last().expect("non-empty").1;
    let outer: Vec<(f64, f64)> = samples
        .iter()
        .copied()
        .filter(|&(_, d)| d >= cutoff)
        .collect();
    assert!(
        outer.len() >= 3,
        "outer 60% of ray at {:.1} deg has only {} samples",
        theta_rad.to_degrees(),
        outer.len()
    );

    let n = outer.len() as f64;
    let mean_t = outer.iter().map(|&(t, _)| t).sum::<f64>() / n;
    let mean_d = outer.iter().map(|&(_, d)| d).sum::<f64>() / n;
    let (mut s_tt, mut s_td, mut s_dd) = (0.0, 0.0, 0.0);
    for &(t, d) in &outer {
        let (dt, dd) = (t - mean_t, d - mean_d);
        s_tt += dt * dt;
        s_td += dt * dd;
        s_dd += dd * dd;
    }

    let rate_m_s = s_td / s_tt;
    let intercept = mean_d - rate_m_s * mean_t;
    let ss_res: f64 = outer
        .iter()
        .map(|&(t, d)| (d - (intercept + rate_m_s * t)).powi(2))
        .sum();
    let r_squared = if s_dd > 0.0 { 1.0 - ss_res / s_dd } else { 1.0 };
    RayFit {
        rate_m_s,
        r_squared,
        sample_count: outer.len(),
    }
}

/// Initializes a uniform FM1 `Wildfire` on `grid` with spotting off and
/// `DEAD_MOISTURE`, applies optional `+x` wind, ignites `ignition`, and steps
/// for `total_time_s` in 10 equal increments.
fn advance_uniform_fire(
    grid: TerrainGrid,
    seed: u64,
    wind_x_m_s: f64,
    ignition: (usize, usize),
    total_time_s: f64,
) -> Wildfire {
    let mut fire = Wildfire::uniform(grid, 1, seed).expect("wildfire");
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(DEAD_MOISTURE).expect("moisture");
    if wind_x_m_s != 0.0 {
        fire.set_wind(wind_x_m_s, 0.0).expect("wind");
    }
    fire.ignite_cell(ignition.0, ignition.1).expect("ignite");
    let dt = total_time_s / 10.0;
    for _ in 0..10 {
        fire.step(Seconds(dt));
    }
    fire
}

fn run_no_wind_flat() -> GridRun {
    let fm1 = FuelModel::anderson(1).expect("FM1");
    let res = spread_rate(fm1, FuelMoisture::from_dead(DEAD_MOISTURE), 0.0, 0.0).expect("r0");
    let ellipse = FireEllipse::from_head_and_wind(res.spread_rate_m_s, 0.0);
    let grid = TerrainGrid::flat(129, 129, CELL_SIZE_M).expect("flat grid");
    let ignition = (64, 64);
    let fire = advance_uniform_fire(
        grid,
        0x6A1D_0001,
        0.0,
        ignition,
        (52.0 * CELL_SIZE_M) / res.spread_rate_m_s,
    );
    GridRun {
        fire,
        ignition,
        ellipse,
        use_3d_distance: false,
    }
}

fn run_wind_driven() -> GridRun {
    let fm1 = FuelModel::anderson(1).expect("FM1");
    let moisture = FuelMoisture::from_dead(DEAD_MOISTURE);
    let (res, hx, hz) = spread_rate_2d(fm1, moisture, WIND_SPEED_M_S, 0.0, 0.0, 0.0).expect("w");
    assert!((hx - 1.0).abs() < 1e-12 && hz.abs() < 1e-12);
    let ellipse = FireEllipse::from_head_and_wind(res.spread_rate_m_s, WIND_SPEED_M_S);
    let grid = TerrainGrid::flat(301, 161, CELL_SIZE_M).expect("flat grid");
    let ignition = (25, 80);
    let fire = advance_uniform_fire(
        grid,
        0x6A1D_0002,
        WIND_SPEED_M_S,
        ignition,
        (240.0 * CELL_SIZE_M) / res.spread_rate_m_s,
    );
    GridRun {
        fire,
        ignition,
        ellipse,
        use_3d_distance: false,
    }
}

fn run_upslope() -> GridRun {
    let fm1 = FuelModel::anderson(1).expect("FM1");
    let moisture = FuelMoisture::from_dead(DEAD_MOISTURE);
    let (res, hx, hz) = spread_rate_2d(fm1, moisture, 0.0, 0.0, UPSLOPE_TAN, 0.0).expect("slope");
    assert!((hx - 1.0).abs() < 1e-12 && hz.abs() < 1e-12);
    let ellipse = FireEllipse::from_head_and_wind(res.spread_rate_m_s, res.effective_wind_m_s);
    let grid = TerrainGrid::tilted_x(161, 129, CELL_SIZE_M, UPSLOPE_TAN).expect("tilted grid");
    let ignition = (40, 64);
    let slope_scale = (1.0 + UPSLOPE_TAN * UPSLOPE_TAN).sqrt();
    let fire = advance_uniform_fire(
        grid,
        0x6A1D_0003,
        0.0,
        ignition,
        (100.0 * CELL_SIZE_M * slope_scale) / res.spread_rate_m_s,
    );
    GridRun {
        fire,
        ignition,
        ellipse,
        use_3d_distance: true,
    }
}

/// Measures the burned-area length-to-breadth ratio (`LB`) along the `+x` wind
/// axis at the simulation's final elapsed time.
fn measure_burned_length_to_breadth(fire: &Wildfire) -> f64 {
    let (width, height) = (fire.width(), fire.height());
    let arrivals = fire.arrival_times();
    let elapsed = fire.state().elapsed_s;
    let (mut min_col, mut max_col, mut max_width_cells) = (usize::MAX, 0usize, 0usize);
    for col in 0..width {
        let (mut col_min_row, mut col_max_row, mut any) = (usize::MAX, 0usize, false);
        for row in 0..height {
            if arrivals[row * width + col] <= elapsed {
                col_min_row = col_min_row.min(row);
                col_max_row = col_max_row.max(row);
                any = true;
            }
        }
        if any {
            min_col = min_col.min(col);
            max_col = max_col.max(col);
            max_width_cells = max_width_cells.max(col_max_row - col_min_row + 1);
        }
    }
    assert!(min_col <= max_col && max_width_cells > 0, "empty burn");
    ((max_col - min_col + 1) as f64) / (max_width_cells as f64)
}

fn relative_error(measured: f64, expected: f64) -> f64 {
    (measured - expected).abs() / expected
}

fn assert_rays_r_squared(
    label: &str,
    run: &GridRun,
    angles_rad: impl IntoIterator<Item = f64>,
    min_r_squared: f64,
) {
    for theta in angles_rad {
        let fit = run.fit_ray(theta);
        assert!(
            fit.r_squared >= min_r_squared,
            "{label} ray {:.1} deg R² = {:.6} < {min_r_squared} (n={})",
            theta.to_degrees(),
            fit.r_squared,
            fit.sample_count
        );
    }
}

/// Verifies a flat 129x129 no-wind FM1 grid fire spreads within 3% of the
/// Rothermel base rate `R0` along all 16 evenly spaced rays.
#[test]
fn no_wind_grid_fire_radius_grows_at_r0_in_every_direction() {
    let run = run_no_wind_flat();
    let fm1 = FuelModel::anderson(1).expect("FM1");
    let expected_r0 = spread_rate(fm1, FuelMoisture::from_dead(DEAD_MOISTURE), 0.0, 0.0)
        .expect("no-wind spread")
        .spread_rate_m_s;
    for k in 0..16 {
        let theta = (k as f64) * (TAU / 16.0);
        let fit = run.fit_ray(theta);
        let err = relative_error(fit.rate_m_s, expected_r0);
        assert!(
            err <= 0.03,
            "no-wind ray {:.1} deg: fitted {:.6} vs R0 {:.6} (rel_err {:.4}, n={})",
            theta.to_degrees(),
            fit.rate_m_s,
            expected_r0,
            err,
            fit.sample_count
        );
    }
}

/// Verifies a wind-driven FM1 grid fire (3.5 m/s along +x) advances along the
/// head ray (0 deg) within 3% of the Rothermel 2D head spread rate `R_head`.
#[test]
fn wind_driven_grid_fire_head_rate_matches_rothermel() {
    let run = run_wind_driven();
    let fit = run.fit_ray(0.0);
    let expected = run.ellipse.head_rate_m_s;
    let err = relative_error(fit.rate_m_s, expected);
    assert!(
        err <= 0.03,
        "wind head ray (0 deg): fitted {:.6} vs R_head {:.6} (rel_err {:.4}, n={})",
        fit.rate_m_s,
        expected,
        err,
        fit.sample_count
    );
}

/// Verifies the 45, 90 (flank), 135, and 180 deg (backing) rays of the 3.5 m/s
/// wind-driven grid fire match `FireEllipse::rate_at_angle` within 3%.
#[test]
fn wind_driven_grid_fire_back_and_flank_match_focal_ellipse() {
    let run = run_wind_driven();
    for deg in [45.0_f64, 90.0, 135.0, 180.0] {
        let theta = deg.to_radians();
        let fit = run.fit_ray(theta);
        let expected = run.ellipse.rate_at_angle(theta);
        let err = relative_error(fit.rate_m_s, expected);
        assert!(
            err <= 0.03,
            "wind ray {deg:.0} deg: fitted {:.6} vs ellipse {:.6} (rel_err {:.4}, n={})",
            fit.rate_m_s,
            expected,
            err,
            fit.sample_count
        );
    }
}

/// Verifies the burned-footprint length-to-breadth ratio of the 3.5 m/s
/// wind-driven grid fire matches Anderson's `length_to_breadth_ratio(3.5)`
/// within 3%.
#[test]
fn wind_driven_grid_fire_length_to_breadth_matches_anderson() {
    let run = run_wind_driven();
    let measured_lb = measure_burned_length_to_breadth(&run.fire);
    let expected_lb = length_to_breadth_ratio(WIND_SPEED_M_S);
    let err = relative_error(measured_lb, expected_lb);
    assert!(
        err <= 0.03,
        "wind burned LB {:.4} vs Anderson LB({WIND_SPEED_M_S}) = {:.4} (rel_err {:.4})",
        measured_lb,
        expected_lb,
        err
    );
}

/// Verifies a zero-wind FM1 grid fire climbing a uniform 30% upslope matches
/// `FireEllipse::rate_at_angle` within 3% along the 0, 45, 90, 135, and 180 deg rays.
#[test]
fn upslope_grid_fire_matches_slope_ellipse() {
    let run = run_upslope();
    for deg in DIRECTIONAL_ANGLES_DEG {
        let theta = deg.to_radians();
        let fit = run.fit_ray(theta);
        let expected = run.ellipse.rate_at_angle(theta);
        let err = relative_error(fit.rate_m_s, expected);
        assert!(
            err <= 0.03,
            "upslope ray {deg:.0} deg: fitted {:.6} vs ellipse {:.6} (rel_err {:.4}, n={})",
            fit.rate_m_s,
            expected,
            err,
            fit.sample_count
        );
    }
}

/// Verifies every arrival-time ray regression across the no-wind, wind-driven,
/// and 30% upslope grid runs achieves `R² >= 0.999`.
#[test]
fn grid_spread_ray_fit_quality() {
    assert_rays_r_squared(
        "no-wind",
        &run_no_wind_flat(),
        (0..16).map(|k| (k as f64) * (TAU / 16.0)),
        0.999,
    );
    assert_rays_r_squared(
        "wind",
        &run_wind_driven(),
        DIRECTIONAL_ANGLES_DEG.into_iter().map(f64::to_radians),
        0.999,
    );
    assert_rays_r_squared(
        "upslope",
        &run_upslope(),
        DIRECTIONAL_ANGLES_DEG.into_iter().map(f64::to_radians),
        0.999,
    );
}

/// Verifies `sample_ray_points` stops at unsettled cells (`t > max_arrival_s`
/// or non-finite) and switches between horizontal and 3D slope surface distance.
#[test]
fn sample_ray_points_excludes_unsettled_and_scales_3d_slope() {
    let (width, height) = (12, 3);
    let mut arrivals = vec![f64::INFINITY; width * height];
    let mut heights = vec![0.0; width * height];
    for c in 0..width {
        arrivals[width + c] = if c <= 9 { c as f64 } else { f64::INFINITY };
        heights[width + c] = (c as f64) * CELL_SIZE_M * UPSLOPE_TAN;
    }
    let flat = sample_ray_points(&arrivals, None, width, CELL_SIZE_M, (0, 1), 0.0, 7.5);
    assert_eq!(flat.len(), 7, "cells 1..=7 are settled; cell 8 > 7.5");
    assert!((flat[6].1 - 7.0 * CELL_SIZE_M).abs() < 1e-12);
    let sloped = sample_ray_points(
        &arrivals,
        Some(&heights),
        width,
        CELL_SIZE_M,
        (0, 1),
        0.0,
        7.5,
    );
    let scale = (1.0 + UPSLOPE_TAN * UPSLOPE_TAN).sqrt();
    assert_eq!(sloped.len(), 7);
    assert!((sloped[6].1 - 7.0 * CELL_SIZE_M * scale).abs() < 1e-12);
}

/// Verifies `regress_outer_ray_samples` discards inner-40% ignition bias and
/// recovers the exact outer linear spread rate and `R² = 1.0`.
#[test]
fn regress_outer_ray_samples_ignores_inner_bias_and_fits_outer_slope() {
    let rate = 2.5;
    let samples: Vec<(f64, f64)> = (1..=10)
        .map(|k| {
            let d = (k as f64) * 10.0;
            let t = if d < 40.0 { d / rate + 3.0 } else { d / rate };
            (t, d)
        })
        .collect();
    let fit = regress_outer_ray_samples(&samples, 0.0);
    assert_eq!(fit.sample_count, 7);
    assert!((fit.rate_m_s - rate).abs() < 1e-12);
    assert!((fit.r_squared - 1.0).abs() < 1e-12);
}

/// Verifies `regress_outer_ray_samples` rejects rays with fewer than 5 samples
/// instead of silently fitting a degenerate line.
#[test]
#[should_panic(expected = "need at least 5")]
fn regress_outer_ray_samples_panics_when_ray_too_short() {
    let short = [(1.0, 4.0), (2.0, 8.0), (3.0, 12.0), (4.0, 16.0)];
    let _ = regress_outer_ray_samples(&short, 0.0);
}

/// Verifies `relative_error` returns zero on exact matches and symmetric
/// normalized magnitudes for positive and negative deviations.
#[test]
fn relative_error_handles_exact_and_signed_offsets() {
    assert_eq!(relative_error(1.5, 1.5), 0.0);
    assert!((relative_error(1.53, 1.5) - 0.02).abs() < 1e-12);
    assert!((relative_error(1.47, 1.5) - 0.02).abs() < 1e-12);
}
