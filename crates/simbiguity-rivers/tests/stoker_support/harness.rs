//! Wave-measurement helpers for Stoker (1957) wet-bed dam-break validation.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rivers::{RiverField, GRAVITY};

use super::analytic::{stoker_profile, StokerState};

/// Advances `field` to `target_t` in a single `Simulation::step` call (internal
/// CFL substepping handles stability).
pub fn step_to_time(field: &mut RiverField, target_t: f64) {
    let dt = target_t - field.state().time();
    assert!(dt >= 0.0, "target time {target_t} precedes current time");
    if dt > 0.0 {
        field.step(Seconds(dt));
    }
}

/// Computes mean depth and velocity over the flat plateau strictly between the
/// rarefaction tail and the bore, inset by `margin_cells` on each side.
pub fn plateau_means(
    field: &RiverField,
    dx: f64,
    dam_x: f64,
    stoker: &StokerState,
    margin_cells: usize,
) -> (f64, f64) {
    let t = field.state().time();
    let tail_x = dam_x + stoker.tail_speed * t;
    let bore_x = dam_x + stoker.shock_speed * t;
    let start = ((tail_x / dx).ceil() as isize + margin_cells as isize).max(0) as usize;
    let end = ((bore_x / dx).floor() as isize - margin_cells as isize)
        .clamp(0, field.state().depth().len() as isize) as usize;
    assert!(
        end > start + 10,
        "plateau window [{start}, {end}) too narrow at t={t}"
    );
    let depths = field.state().depth();
    let hus = field.state().hu();
    let mut h_sum = 0.0;
    let mut u_sum = 0.0;
    let count = (end - start) as f64;
    for i in start..end {
        let h = depths[i];
        h_sum += h;
        u_sum += hus[i] / h;
    }
    (h_sum / count, u_sum / count)
}

/// Finds the bore position relative to the dam where depth crosses `h_mid`,
/// linearly interpolated between adjacent cell centers.
pub fn measure_bore_position(field: &RiverField, dx: f64, dam_x: f64, h_mid: f64) -> f64 {
    let depths = field.state().depth();
    for i in (0..depths.len() - 1).rev() {
        let h0 = depths[i];
        let h1 = depths[i + 1];
        if h0 >= h_mid && h1 < h_mid {
            let frac = (h0 - h_mid) / (h0 - h1);
            let x_abs = ((i as f64) + 0.5 + frac) * dx;
            return x_abs - dam_x;
        }
    }
    panic!("bore crossing at depth {h_mid} not found");
}

/// Computes the ordinary least-squares slope `dx / dt` for `(t, x)` samples.
pub fn least_squares_slope(samples: &[(f64, f64)]) -> f64 {
    let n = samples.len() as f64;
    let mean_t = samples.iter().map(|&(t, _)| t).sum::<f64>() / n;
    let mean_x = samples.iter().map(|&(_, x)| x).sum::<f64>() / n;
    let num: f64 = samples
        .iter()
        .map(|&(t, x)| (t - mean_t) * (x - mean_x))
        .sum();
    let den: f64 = samples.iter().map(|&(t, _)| (t - mean_t).powi(2)).sum();
    assert!(den > 0.0, "degenerate time samples for slope fit");
    num / den
}

/// Advances `field` through strictly increasing `sample_times`, recording the
/// bore midpoint position at each sample, and returns the fitted bore speed.
pub fn measure_bore_speed(
    field: &mut RiverField,
    dx: f64,
    dam_x: f64,
    h_mid: f64,
    sample_times: &[f64],
) -> f64 {
    let mut samples = Vec::with_capacity(sample_times.len());
    for &t_target in sample_times {
        step_to_time(field, t_target);
        let x_bore = measure_bore_position(field, dx, dam_x, h_mid);
        samples.push((field.state().time(), x_bore));
    }
    least_squares_slope(&samples)
}

/// Computes the discrete L1 depth error `sum |h_i - h_exact(x_i, t)| * dx` over
/// the entire channel against Stoker's analytic four-region profile.
pub fn l1_depth_error(
    field: &RiverField,
    dx: f64,
    dam_x: f64,
    h_l: f64,
    h_r: f64,
    stoker: &StokerState,
) -> f64 {
    let t = field.state().time();
    let depths = field.state().depth();
    depths
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            let x_rel = ((i as f64) + 0.5) * dx - dam_x;
            let (h_exact, _) = stoker_profile(x_rel, t, h_l, h_r, GRAVITY, stoker);
            (h - h_exact).abs() * dx
        })
        .sum()
}

/// Ordinary least-squares slope helper recovers exact linear speed across
/// uniform and non-uniform time samples.
#[test]
fn least_squares_slope_recovers_exact_linear_speed() {
    let uniform = [(0.75, 2.325), (1.0, 3.10), (1.25, 3.875), (1.5, 4.65)];
    assert!((least_squares_slope(&uniform) - 3.10).abs() <= 1e-12);
    let nonuniform = [(0.5, 1.7), (0.8, 2.3), (1.4, 3.5)];
    assert!((least_squares_slope(&nonuniform) - 2.0).abs() <= 1e-12);
}
