//! Acceptance and helper tests verifying secular perihelion precession rates
//! (`dϖ/dt`, fixed J2000 ecliptic) in the Newtonian n-body Solar System
//! against the vendored JPL J2000 rates.

use std::f64::consts::{PI, TAU};
use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{abs, cos};
use simbiguity_orbits::{BodyId, Planet, System, DAY, JULIAN_CENTURY};

/// General-relativity 1PN perihelion advance for Mercury: 42.98″/century
/// (≈ 0.01194°/century), subtracted from JPL's observed rate to form the
/// Newtonian n-body target.
const MERCURY_GR_DEG_PER_CENTURY: f64 = 42.98 / 3600.0;

/// Unwraps a sequence of `2π`-periodic angles (radians) into a continuous
/// angular trajectory with step jumps constrained to `[-π, π]`.
fn unwrap_angles_rad(angles_rad: &[f64]) -> Vec<f64> {
    let Some(&first) = angles_rad.first() else {
        return Vec::new();
    };
    let mut prev = first;
    let mut unwrapped = prev;
    let mut out = Vec::with_capacity(angles_rad.len());
    out.push(unwrapped);

    for &raw in &angles_rad[1..] {
        let mut d = raw - prev;
        if d < -PI {
            d += TAU;
        } else if d > PI {
            d -= TAU;
        }
        unwrapped += d;
        prev = raw;
        out.push(unwrapped);
    }
    out
}

/// Computes the two-pass ordinary least-squares slope `dy / dx` over matched
/// `(xs, ys)` slices, returning `0.0` when fewer than two distinct `x` values
/// are present.
fn ordinary_least_squares_slope(xs: &[f64], ys: &[f64]) -> f64 {
    debug_assert_eq!(xs.len(), ys.len());
    if xs.len() < 2 {
        return 0.0;
    }
    let n = xs.len() as f64;
    let x_mean = xs.iter().sum::<f64>() / n;
    let y_mean = ys.iter().sum::<f64>() / n;

    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - x_mean;
        num += dx * (y - y_mean);
        den += dx * dx;
    }
    if den == 0.0 {
        0.0
    } else {
        num / den
    }
}

/// Fits a least-squares linear slope (deg / Julian century) to unwrapped
/// longitude-of-periapsis samples `(t_centuries, varpi_rad)`.
fn fit_unwrapped_varpi_rate_deg_per_century(samples: &[(f64, f64)]) -> f64 {
    let xs: Vec<f64> = samples.iter().map(|&(t, _)| t).collect();
    let raw_ys: Vec<f64> = samples.iter().map(|&(_, y)| y).collect();
    let ys = unwrap_angles_rad(&raw_ys);
    ordinary_least_squares_slope(&xs, &ys).to_degrees()
}

/// Returns the expected Newtonian secular longitude-of-perihelion rate
/// (`deg / Julian century`, fixed J2000 ecliptic) for `planet`, subtracting
/// Mercury's 42.98″/century 1PN general-relativity contribution from the
/// vendored JPL Table 1 rate.
fn expected_newtonian_varpi_dot_deg_per_century(planet: Planet) -> f64 {
    let rec = planet.record();
    match planet {
        Planet::Mercury => rec.varpi_dot - MERCURY_GR_DEG_PER_CENTURY,
        _ => rec.varpi_dot,
    }
}

/// Integrates `System::solar_system_j2000()` for `years` Julian years at
/// timestep `dt_days` days, recording `(t_centuries, longitude_of_periapsis_rad)`
/// for each tracked body every `sample_every_steps` steps.
fn sample_solar_system_varpi(
    years: f64,
    dt_days: f64,
    sample_every_steps: usize,
    tracked: &[(BodyId, Planet)],
) -> Vec<Vec<(f64, f64)>> {
    let mut sys = System::solar_system_j2000();
    let dt = dt_days * DAY;
    let total_steps = ((years * 365.25) / dt_days) as usize;
    let capacity = total_steps / sample_every_steps + 2;
    let mut series: Vec<Vec<(f64, f64)>> = tracked
        .iter()
        .map(|_| Vec::with_capacity(capacity))
        .collect();

    for step in 0..=total_steps {
        if step % sample_every_steps == 0 {
            let t_cy = sys.time_s() / JULIAN_CENTURY;
            for (idx, &(body_id, _)) in tracked.iter().enumerate() {
                let el = sys
                    .osculating_elements(body_id)
                    .expect("osculating elements");
                series[idx].push((t_cy, el.longitude_of_periapsis()));
            }
        }
        if step < total_steps {
            sys.step(Seconds(dt));
        }
    }

    series
}

/// Verifies `unwrap_angles_rad` preserves continuity across empty, single,
/// forward `2π → 0`, and backward `0 → 2π` wrap boundaries.
#[test]
fn unwrap_angles_handles_forward_and_backward_wraps() {
    assert!(unwrap_angles_rad(&[]).is_empty());
    assert_eq!(unwrap_angles_rad(&[1.25]), vec![1.25]);

    let forward = unwrap_angles_rad(&[TAU - 0.1, 0.05, 0.2]);
    assert!(abs(forward[1] - (TAU + 0.05)) < 1e-12);
    assert!(abs(forward[2] - (TAU + 0.2)) < 1e-12);

    let backward = unwrap_angles_rad(&[0.1, TAU - 0.05, TAU - 0.2]);
    assert!(abs(backward[1] - (-0.05)) < 1e-12);
    assert!(abs(backward[2] - (-0.2)) < 1e-12);
}

/// Verifies `ordinary_least_squares_slope` recovers exact positive, negative,
/// zero, and degenerate-input slopes.
#[test]
fn ols_slope_recovers_exact_and_degenerate_trends() {
    assert_eq!(ordinary_least_squares_slope(&[], &[]), 0.0);
    assert_eq!(ordinary_least_squares_slope(&[1.0], &[2.0]), 0.0);
    assert_eq!(ordinary_least_squares_slope(&[1.0, 1.0], &[2.0, 5.0]), 0.0);

    let xs = [0.0, 0.5, 1.0, 1.5, 2.0];
    let pos_ys: Vec<f64> = xs.iter().map(|&x| 3.0 + 0.45 * x).collect();
    let neg_ys: Vec<f64> = xs.iter().map(|&x| 1.2 - 0.32 * x).collect();
    let flat_ys = [4.0; 5];

    assert!(abs(ordinary_least_squares_slope(&xs, &pos_ys) - 0.45) < 1e-14);
    assert!(abs(ordinary_least_squares_slope(&xs, &neg_ys) - (-0.32)) < 1e-14);
    assert!(abs(ordinary_least_squares_slope(&xs, &flat_ys)) < 1e-14);
}

/// Verifies `fit_unwrapped_varpi_rate_deg_per_century` recovers the true
/// secular rate across a `2π` wrap boundary in the presence of synodic wobble.
#[test]
fn fit_unwrapped_varpi_rate_handles_wrap_and_synodic_wobble() {
    let true_rate_deg_per_cy = 0.3233;
    let base_rad = TAU - 0.002; // forces a wrap across 2π within 2 centuries
    let n = 4000usize;
    let samples: Vec<(f64, f64)> = (0..=n)
        .map(|k| {
            let t_cy = 2.0 * (k as f64) / (n as f64);
            let secular = base_rad + (true_rate_deg_per_cy * t_cy).to_radians();
            // Whole-cycle symmetric wobble mimics short-period planetary perturbations.
            let wobble = 0.01 * cos(TAU * 40.0 * t_cy);
            let wrapped = (secular + wobble).rem_euclid(TAU);
            (t_cy, wrapped)
        })
        .collect();

    let fitted = fit_unwrapped_varpi_rate_deg_per_century(&samples);
    let rel_err = abs(fitted - true_rate_deg_per_cy) / true_rate_deg_per_cy;
    assert!(
        rel_err < 1e-3,
        "fitted rate {fitted:.6} deg/cy drifted from {true_rate_deg_per_cy:.6} (rel_err = {rel_err:.3e})"
    );
}

/// Verifies `expected_newtonian_varpi_dot_deg_per_century` subtracts Mercury's
/// 42.98″/century GR advance while returning exact JPL `varpi_dot` for other planets.
#[test]
fn expected_newtonian_varpi_dot_subtracts_mercury_gr() {
    let merc = expected_newtonian_varpi_dot_deg_per_century(Planet::Mercury);
    let expected_merc = Planet::Mercury.record().varpi_dot - 42.98 / 3600.0;
    assert!(abs(merc - expected_merc) < 1e-12);
    assert!(abs(merc - 0.1485) < 1e-4);

    assert_eq!(
        expected_newtonian_varpi_dot_deg_per_century(Planet::Earth),
        Planet::Earth.record().varpi_dot
    );
    assert_eq!(
        expected_newtonian_varpi_dot_deg_per_century(Planet::Mars),
        Planet::Mars.record().varpi_dot
    );
    assert_eq!(
        expected_newtonian_varpi_dot_deg_per_century(Planet::Saturn),
        Planet::Saturn.record().varpi_dot
    );
}

/// Secular perihelion precession rates (`dϖ/dt` in deg/century, fixed J2000
/// ecliptic) for Mercury, Earth, and Mars from a 200-year Newtonian Solar
/// System integration match the vendored JPL J2000 rates within ±10% (with
/// Mercury's 42.98″/century general-relativity advance subtracted).
#[test]
fn perihelion_precession_matches_jpl_rates() {
    let start = Instant::now();
    let tracked = [
        (BodyId(1), Planet::Mercury, 0.1485_f64),
        (BodyId(3), Planet::Earth, 0.3233_f64),
        (BodyId(4), Planet::Mars, 0.4439_f64),
    ];
    let tracked_ids: Vec<(BodyId, Planet)> = tracked.iter().map(|&(id, p, _)| (id, p)).collect();
    // dt = 0.125 d keeps Yoshida4's O(dt^4) artificial Keplerian perihelion
    // drift on Mercury (T = 88 d, e = 0.2056) below 1% of the planetary rate.
    let series = sample_solar_system_varpi(200.0, 0.125, 80, &tracked_ids);

    let mut failures = Vec::new();
    for (idx, &(_, planet, plan_target)) in tracked.iter().enumerate() {
        let measured = fit_unwrapped_varpi_rate_deg_per_century(&series[idx]);
        let vendored_target = expected_newtonian_varpi_dot_deg_per_century(planet);
        assert!(
            abs(vendored_target - plan_target) / plan_target < 0.002,
            "{} vendored target {vendored_target:.5} diverges from plan target {plan_target:.4}",
            planet.record().name
        );
        let rel_err = abs(measured - plan_target) / abs(plan_target);
        if rel_err > 0.10 {
            failures.push(format!(
                "{}: measured {measured:.5} deg/cy, expected {plan_target:.4} deg/cy ± 10% (rel_err = {:.2}%)",
                planet.record().name,
                rel_err * 100.0
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "perihelion precession rate mismatch:\n{}",
        failures.join("\n")
    );
    let elapsed_s = start.elapsed().as_secs_f64();
    assert!(elapsed_s.is_finite());
    if elapsed_s > 60.0 {
        eprintln!(
            "perihelion_precession_matches_jpl_rates advisory: {elapsed_s:.2} s (> 60 s target)"
        );
    }
}
