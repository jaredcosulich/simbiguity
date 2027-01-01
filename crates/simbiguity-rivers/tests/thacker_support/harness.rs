//! Simulation harness and measurement helpers for the Thacker (1981) planar
//! parabolic bowl validation tests.

use std::sync::OnceLock;

use simbiguity_core::Simulation;
use simbiguity_rivers::{Boundary, RiverField, H_DRY};

use super::analytic::{
    thacker_bed_z, thacker_cell_x, ThackerParams, THACKER_DX, THACKER_NX, THACKER_NZ,
};

/// Constructs the 400x4 closed-wall parabolic bowl `RiverField` with Manning n = 0.
pub fn build_thacker_bowl() -> RiverField {
    let mut bed = vec![0.0; THACKER_NX * THACKER_NZ];
    for z in 0..THACKER_NZ {
        for i in 0..THACKER_NX {
            bed[z * THACKER_NX + i] = thacker_bed_z(thacker_cell_x(i));
        }
    }
    let mut field =
        RiverField::new(THACKER_NX, THACKER_NZ, &bed, THACKER_DX, 0.0).expect("valid Thacker bowl");
    field.set_boundaries(
        Boundary::Closed,
        Boundary::Closed,
        Boundary::Closed,
        Boundary::Closed,
    );
    field
}

/// Seeds the bowl with Thacker's exact initial parabolic lens at `t = 0` (`u = 0`).
pub fn seed_thacker_lens(field: &mut RiverField, params: &ThackerParams) {
    for z in 0..THACKER_NZ {
        for i in 0..THACKER_NX {
            let h = params.exact_depth(thacker_cell_x(i), 0.0);
            field
                .set_cell_state(i, z, h, 0.0, 0.0)
                .expect("set Thacker initial lens");
        }
    }
}

/// Computes the x-centroid `sum(h * x) / sum(h)` across all cells in the bowl.
pub fn thacker_centroid_x(field: &RiverField) -> f64 {
    let depths = field.state().depth();
    let mut num = 0.0;
    let mut den = 0.0;
    for z in 0..THACKER_NZ {
        let row = z * THACKER_NX;
        for i in 0..THACKER_NX {
            let h = depths[row + i];
            num += h * thacker_cell_x(i);
            den += h;
        }
    }
    assert!(den > 0.0, "Thacker bowl must contain positive water volume");
    num / den
}

/// Computes mean `|h - h_exact|` over all cells wet in either the simulated or
/// exact profile at time `t`.
pub fn mean_wet_depth_error(field: &RiverField, params: &ThackerParams, t: f64) -> f64 {
    let depths = field.state().depth();
    let mut err_sum = 0.0;
    let mut wet_count = 0usize;
    for z in 0..THACKER_NZ {
        let row = z * THACKER_NX;
        for i in 0..THACKER_NX {
            let h = depths[row + i];
            let h_ex = params.exact_depth(thacker_cell_x(i), t);
            if h > H_DRY || h_ex > H_DRY {
                err_sum += (h - h_ex).abs();
                wet_count += 1;
            }
        }
    }
    assert!(wet_count > 0, "expected at least one wet cell at t={t}");
    err_sum / (wet_count as f64)
}

/// Linearly interpolates the time of an upward zero crossing (`prev_xc < 0` and
/// `xc >= 0`), returning `None` when no upward crossing occurred in the interval.
pub fn interpolate_upward_crossing(prev_t: f64, prev_xc: f64, t: f64, xc: f64) -> Option<f64> {
    if prev_xc < 0.0 && xc >= 0.0 {
        let frac = -prev_xc / (xc - prev_xc);
        Some(prev_t + frac * (t - prev_t))
    } else {
        None
    }
}

/// Measurements captured from a 3.5-period Thacker parabolic bowl oscillation.
pub struct ThackerRun {
    pub params: ThackerParams,
    pub initial_volume: f64,
    pub volume_at_3t: f64,
    pub centroid_at_t: f64,
    pub mean_depth_err_at_t: f64,
    pub crossing_periods: Vec<f64>,
}

/// Runs the 3.5-period Thacker parabolic bowl sloshing simulation and records
/// crossing periods, centroid and depth error at `t = T`, and volume at `t = 3T`.
pub fn run_thacker_oscillation() -> ThackerRun {
    let params = ThackerParams::compute();
    assert!(
        (params.omega - 3.132_092).abs() <= 1e-6,
        "computed omega={:.9} drifted from 3.132092",
        params.omega
    );
    assert!(
        (params.period - 2.006_067).abs() <= 1e-6,
        "computed T={:.9} drifted from 2.006067",
        params.period
    );

    let mut field = build_thacker_bowl();
    seed_thacker_lens(&mut field, &params);
    let initial_volume = field.water_volume();

    let steps_per_period = 200usize;
    let dt_sample = params.period / (steps_per_period as f64);
    let total_steps = 3 * steps_per_period + steps_per_period / 2;

    let mut prev_t = 0.0;
    let mut prev_xc = thacker_centroid_x(&field);
    let mut crossings = Vec::new();
    let mut centroid_at_t = 0.0;
    let mut mean_depth_err_at_t = 0.0;
    let mut volume_at_3t = 0.0;

    for step_idx in 1..=total_steps {
        field.step_dt(dt_sample).expect("step Thacker bowl");
        let t = field.state().time();
        let xc = thacker_centroid_x(&field);

        if let Some(t_cross) = interpolate_upward_crossing(prev_t, prev_xc, t, xc) {
            crossings.push(t_cross);
        }
        if step_idx == steps_per_period {
            centroid_at_t = xc;
            mean_depth_err_at_t = mean_wet_depth_error(&field, &params, t);
        }
        if step_idx == 3 * steps_per_period {
            volume_at_3t = field.water_volume();
        }

        prev_t = t;
        prev_xc = xc;
    }

    assert!(
        crossings.len() >= 4,
        "expected at least 4 upward zero crossings over 3.5 periods, got {}",
        crossings.len()
    );
    let crossing_periods: Vec<f64> = crossings.windows(2).take(3).map(|w| w[1] - w[0]).collect();

    ThackerRun {
        params,
        initial_volume,
        volume_at_3t,
        centroid_at_t,
        mean_depth_err_at_t,
        crossing_periods,
    }
}

/// Returns a lazily cached single run of [`run_thacker_oscillation`] shared
/// across the four oscillation acceptance tests.
pub fn shared_thacker_oscillation() -> &'static ThackerRun {
    static RUN: OnceLock<ThackerRun> = OnceLock::new();
    RUN.get_or_init(run_thacker_oscillation)
}

/// Upward zero-crossing interpolation recovers exact crossing times and
/// ignores downward or non-crossing intervals.
#[test]
fn interpolate_upward_crossing_handles_upward_downward_and_flat() {
    let t = interpolate_upward_crossing(1.0, -0.25, 2.0, 0.75).unwrap();
    assert!((t - 1.25).abs() <= 1e-14);
    let exact_end = interpolate_upward_crossing(0.5, -0.4, 1.5, 0.0).unwrap();
    assert!((exact_end - 1.5).abs() <= 1e-14);
    assert!(interpolate_upward_crossing(1.0, 0.25, 2.0, -0.25).is_none());
    assert!(interpolate_upward_crossing(1.0, 0.0, 2.0, 0.5).is_none());
    assert!(interpolate_upward_crossing(1.0, -0.5, 2.0, -0.1).is_none());
}

/// Seeded Thacker initial lens has exact centroid `-A` and zero mean wet-depth error.
#[test]
fn thacker_centroid_and_depth_error_exact_on_initial_lens() {
    let params = ThackerParams::compute();
    let mut field = build_thacker_bowl();
    seed_thacker_lens(&mut field, &params);
    let xc = thacker_centroid_x(&field);
    assert!((xc + super::analytic::THACKER_AMPLITUDE).abs() <= 1e-12);
    assert_eq!(mean_wet_depth_error(&field, &params, 0.0), 0.0);
}
