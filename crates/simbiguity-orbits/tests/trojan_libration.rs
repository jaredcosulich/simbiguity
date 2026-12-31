//! Acceptance tests verifying linear-theory Trojan libration periods (slow
//! tadpole and fast epicyclic modes) and tadpole amplitude around Jupiter's L4
//! (Murray & Dermott, *Solar System Dynamics*, 1999, §3.8; Szebehely, *Theory
//! of Orbits*, 1967, §5.3).

#[path = "common/trojan.rs"]
mod trojan;

use std::f64::consts::TAU;

use simbiguity_math::float::{abs, sin, sqrt};
use simbiguity_orbits::{
    l4_libration_frequencies, AU, GM_JUPITER, GM_SUN, JPL_J2000_PLANETS, JULIAN_YEAR,
};

/// Returns Sun–Jupiter `(mu, a_j_m, t_jup_s)` matching `make_sun_jupiter_barycentric`.
fn sun_jupiter_constants() -> (f64, f64, f64) {
    let mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
    let a_j = JPL_J2000_PLANETS[4].a_au * AU;
    let omega = sqrt((GM_SUN + GM_JUPITER) / (a_j * a_j * a_j));
    (mu, a_j, TAU / omega)
}

/// Computes the smoothed libration-angle series (1-orbit moving average) and
/// its upward zero-crossing period in seconds for a Trojan started `0.01 AU`
/// radially outside Jupiter's L4 over 130 Jupiter orbits.
fn measure_trojan_slow_libration_period_s() -> (f64, Vec<(f64, f64)>) {
    let steps_per_orbit = 48usize;
    let series = trojan::trojan_libration_series(0.01, 130, steps_per_orbit);
    let phi_series: Vec<(f64, f64)> = series.iter().map(|&(t, phi, _)| (t, phi)).collect();
    let smoothed = trojan::moving_average_series(&phi_series, steps_per_orbit);
    let crossings = trojan::upward_zero_crossings(&smoothed);
    assert!(
        crossings.len() >= 10,
        "expected >= 10 slow-libration crossings over 130 orbits, got {}",
        crossings.len()
    );
    (trojan::mean_period_from_crossings(&crossings), smoothed)
}

/// Verifies `moving_average_series` handles empty/short edge cases and cancels
/// an integer-period oscillation while preserving a constant baseline.
#[test]
fn moving_average_filters_fast_oscillation() {
    assert!(trojan::moving_average_series(&[], 4).is_empty());
    assert!(trojan::moving_average_series(&[(0.0, 1.0)], 0).is_empty());
    assert!(trojan::moving_average_series(&[(0.0, 1.0), (1.0, 2.0)], 3).is_empty());

    let window = 16usize;
    let samples: Vec<(f64, f64)> = (0..64)
        .map(|k| {
            let t = k as f64;
            (t, 2.5 + sin(TAU * t / (window as f64)))
        })
        .collect();
    let smoothed = trojan::moving_average_series(&samples, window);
    assert_eq!(smoothed.len(), samples.len() - window + 1);
    for &(_, y) in &smoothed {
        assert!(abs(y - 2.5) < 1e-12, "fast ripple leaked through: y={y}");
    }
}

/// Verifies `upward_zero_crossings` and `mean_period_from_crossings` recover
/// exact fractional crossing times and period on a regular synthetic signal.
#[test]
fn upward_zero_crossings_and_period_estimate() {
    let period_s = 12.4279;
    let dt = 0.25;
    let samples: Vec<(f64, f64)> = (0..600)
        .map(|k| {
            let t = (k as f64) * dt;
            (t, sin(TAU * (t - 0.37) / period_s))
        })
        .collect();
    let crossings = trojan::upward_zero_crossings(&samples);
    assert!(crossings.len() >= 11);
    let est = trojan::mean_period_from_crossings(&crossings);
    assert!(
        abs(est - period_s) / period_s < 1e-4,
        "estimated period {est:.6} drifted from {period_s:.6}"
    );
}

/// A Jupiter Trojan displaced 0.01 AU from L4 librates at the linear-theory
/// slow period `T_long / T_J = 1 / (ω_long / n) = 12.4279 ± 0.3%` Jupiter orbits
/// over 10 libration cycles (Murray & Dermott §3.8).
#[test]
fn jupiter_trojan_librates_with_the_linear_theory_period() {
    let (mu, _, t_jup) = sun_jupiter_constants();
    let (omega_long, _) = l4_libration_frequencies(mu).expect("Sun-Jupiter is Routh-stable");
    let expected_orbits = 1.0 / omega_long;

    let (period_s, _) = measure_trojan_slow_libration_period_s();
    let measured_orbits = period_s / t_jup;
    let rel_err = abs(measured_orbits - expected_orbits) / expected_orbits;
    assert!(
        rel_err <= 0.003,
        "Trojan slow libration period = {measured_orbits:.4} orbits (expected {expected_orbits:.4} ± 0.3%, rel_err = {:.3}%)",
        rel_err * 100.0
    );
    assert!(
        abs(measured_orbits - 12.4279) / 12.4279 <= 0.003,
        "Trojan slow libration period = {measured_orbits:.4} orbits (expected 12.4279 ± 0.3%)"
    );
}

/// Expressed in Julian years, the Jupiter Trojan slow libration period equals
/// `147.42 ± 0.5` years (`12.4279 × 11.86226 yr`).
#[test]
fn jupiter_trojan_libration_period_in_years() {
    let (mu, _, t_jup) = sun_jupiter_constants();
    let (omega_long, _) = l4_libration_frequencies(mu).expect("Sun-Jupiter is Routh-stable");
    let expected_years = (t_jup / omega_long) / JULIAN_YEAR;

    let (period_s, _) = measure_trojan_slow_libration_period_s();
    let measured_years = period_s / JULIAN_YEAR;
    assert!(
        abs(measured_years - expected_years) <= 0.5,
        "Trojan libration period = {measured_years:.3} yr (expected {expected_years:.3} ± 0.5 yr)"
    );
    assert!(
        abs(measured_years - 147.42) <= 0.5,
        "Trojan libration period = {measured_years:.3} yr (expected 147.42 ± 0.5 yr)"
    );
}

/// A Trojan displaced 0.01 AU from L4 and released at rest in the co-rotating
/// frame excites the fast (epicyclic) mode cleanly; its radial residual
/// `r − r̄` over 100 Jupiter orbits oscillates at the linear-theory short period
/// `T_short / T_J = 1 / (ω_short / n) = 1.003253 ± 0.1%` Jupiter orbits.
#[test]
fn jupiter_trojan_epicycle_period_matches_short_root() {
    let (mu, _, t_jup) = sun_jupiter_constants();
    let (_, omega_short) = l4_libration_frequencies(mu).expect("Sun-Jupiter is Routh-stable");
    let expected_orbits = 1.0 / omega_short;

    let steps_per_orbit = 96usize;
    let series = trojan::trojan_corotating_libration_series(0.01, 100, steps_per_orbit);
    let r_series: Vec<(f64, f64)> = series.iter().map(|&(t, _, r)| (t, r)).collect();
    let r_bar = trojan::moving_average_series(&r_series, steps_per_orbit);
    let half = steps_per_orbit / 2;
    let residual: Vec<(f64, f64)> = r_bar
        .iter()
        .enumerate()
        .map(|(i, &(t_mid, mean_r))| {
            let r_mid = 0.5 * (r_series[i + half - 1].1 + r_series[i + half].1);
            (t_mid, r_mid - mean_r)
        })
        .collect();

    let crossings = trojan::upward_zero_crossings(&residual);
    assert!(
        crossings.len() >= 90,
        "expected >= 90 epicycle crossings over 100 orbits, got {}",
        crossings.len()
    );
    let measured_orbits = trojan::mean_period_from_crossings(&crossings) / t_jup;
    let rel_err = abs(measured_orbits - expected_orbits) / expected_orbits;
    assert!(
        rel_err <= 0.001,
        "Trojan epicycle period = {measured_orbits:.6} orbits (expected {expected_orbits:.6} ± 0.1%, rel_err = {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        abs(measured_orbits - 1.003253) / 1.003253 <= 0.001,
        "Trojan epicycle period = {measured_orbits:.6} orbits (expected 1.003253 ± 0.1%)"
    );
}

/// For a `δr = 0.01 AU` radial displacement from L4, the Trojan's slow-mode
/// libration amplitude follows the leading-order tadpole relation
/// `Δφ ≈ (δr / a) / √(3μ) ≈ 2.06° ± 3%`.
#[test]
fn jupiter_trojan_amplitude_follows_tadpole_relation() {
    let (mu, a_j, _) = sun_jupiter_constants();
    let offset_au = 0.01;
    let expected_amp_deg = ((offset_au * AU / a_j) / sqrt(3.0 * mu)).to_degrees();

    let (_, smoothed) = measure_trojan_slow_libration_period_s();
    let phi_min = smoothed
        .iter()
        .map(|&(_, phi)| phi)
        .fold(f64::INFINITY, f64::min);
    let phi_max = smoothed
        .iter()
        .map(|&(_, phi)| phi)
        .fold(f64::NEG_INFINITY, f64::max);
    let measured_amp_deg = (0.5 * (phi_max - phi_min)).to_degrees();

    let rel_err = abs(measured_amp_deg - expected_amp_deg) / expected_amp_deg;
    assert!(
        rel_err <= 0.03,
        "Trojan libration amplitude = {measured_amp_deg:.4}° (expected {expected_amp_deg:.4}° ± 3%, rel_err = {:.2}%)",
        rel_err * 100.0
    );
    assert!(
        abs(measured_amp_deg - 2.06) / 2.06 <= 0.03,
        "Trojan libration amplitude = {measured_amp_deg:.4}° (expected 2.06° ± 3%)"
    );
}
