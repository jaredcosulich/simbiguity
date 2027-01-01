//! Acceptance tests verifying the von Zeipel–Lidov–Kozai oscillation of a
//! tilted test-particle planet perturbed by a distant equal-mass companion star
//! on a circular orbit (Kozai 1962, *AJ* 67, 591; Lidov 1962, *Planet. Space
//! Sci.* 9, 719; Naoz 2016, *ARA&A* 54, 441, §2).
//!
//! Setup: body 0 is a `1 M☉` primary star (`GM_SUN`), body 1 is a `1 M☉`
//! companion at `a_out = 20 AU` in the `xy`-plane (`P_out ≈ 63.25 yr`), and
//! test particle 0 starts at `a = 1 AU`, `e₀ = 0.01`, `ω₀ = 0`, inclined by
//! `i₀` to the `xy`-plane. General-relativistic precession is intentionally
//! omitted because at `1 AU` around `1 M☉` its rate is ~1 000× slower than
//! the Kozai precession here.

use std::sync::OnceLock;

use simbiguity_core::Seconds;
use simbiguity_math::float::abs;
use simbiguity_orbits::{
    kozai_constant, kozai_max_eccentricity, Integrator, System, TestParticleId, JULIAN_YEAR,
    KOZAI_CRITICAL_INCLINATION_RAD,
};

const RUN_YEARS: usize = 8_000;
/// Outer binary orbital period `P_out = 2π √((20 AU)³ / (2 GM_SUN)) ≈ 63.25 yr`.
/// Averaging the instantaneous osculating `√(1 − e²)·cos i` over one outer
/// period removes the physical `P_out / 2` companion-phase tidal ripple
/// (single-averaged correction, Luo–Katz–Dong 2016) to isolate the secular
/// Kozai invariant.
const OUTER_ORBIT_WINDOW_YR: usize = 63;

/// Summary metrics extracted from a multi-millennium Kozai–Lidov integration.
struct KozaiTrace {
    e_max: f64,
    i_at_e_max_deg: f64,
    kozai_constant_drift: f64,
    distinct_peaks: Vec<f64>,
}

/// Integrates the canonical Kozai–Lidov binary system from initial inclination
/// `i0_deg` over `years` Julian years at `steps_per_orbit` steps per inner
/// orbit, sampling osculating elements once per inner orbit.
fn kozai_run(
    i0_deg: f64,
    integrator: Integrator,
    years: usize,
    steps_per_orbit: usize,
) -> KozaiTrace {
    let mut sys = System::planet_in_binary_kozai(i0_deg.to_radians(), integrator)
        .expect("valid Kozai system");
    let dt = Seconds(JULIAN_YEAR / (steps_per_orbit as f64));
    let el0 = sys
        .particle_osculating_elements(TestParticleId(0))
        .expect("initial particle elements");
    let k0 = kozai_constant(el0.e, el0.i);

    let mut e_max = el0.e;
    let mut i_at_e_max_deg = el0.i.to_degrees();
    let mut e_samples = Vec::with_capacity(years + 1);
    let mut k_samples = Vec::with_capacity(years + 1);
    e_samples.push(el0.e);
    k_samples.push(k0);

    for _ in 0..years {
        for _ in 0..steps_per_orbit {
            sys.try_step(dt).expect("integration step");
        }
        let el = sys
            .particle_osculating_elements(TestParticleId(0))
            .expect("osculating elements");
        if el.e > e_max {
            e_max = el.e;
            i_at_e_max_deg = el.i.to_degrees();
        }
        e_samples.push(el.e);
        k_samples.push(kozai_constant(el.e, el.i));
    }

    let kozai_constant_drift = max_secular_relative_drift(&k_samples, k0, OUTER_ORBIT_WINDOW_YR);
    let distinct_peaks = extract_cycle_peaks(&e_samples, 0.25, 0.12);

    KozaiTrace {
        e_max,
        i_at_e_max_deg,
        kozai_constant_drift,
        distinct_peaks,
    }
}

/// Computes the maximum relative drift of the `window`-sample moving average
/// of `samples` from `baseline`, filtering out `P_out / 2` short-period ripples.
fn max_secular_relative_drift(samples: &[f64], baseline: f64, window: usize) -> f64 {
    if samples.len() < window || window == 0 {
        return 0.0;
    }
    let mut sum: f64 = samples[..window].iter().sum();
    let mut max_drift = abs(sum / (window as f64) - baseline) / abs(baseline);
    for i in window..samples.len() {
        sum += samples[i] - samples[i - window];
        let drift = abs(sum / (window as f64) - baseline) / abs(baseline);
        if drift > max_drift {
            max_drift = drift;
        }
    }
    max_drift
}

/// Extracts the maximum of each distinct high-eccentricity cycle separated by a
/// trough below `trough_threshold`.
fn extract_cycle_peaks(samples: &[f64], peak_threshold: f64, trough_threshold: f64) -> Vec<f64> {
    let mut peaks = Vec::new();
    let mut in_cycle = false;
    let mut current_max = 0.0_f64;

    for &e in samples {
        if !in_cycle {
            if e >= peak_threshold {
                in_cycle = true;
                current_max = e;
            }
        } else {
            if e > current_max {
                current_max = e;
            }
            if e <= trough_threshold {
                peaks.push(current_max);
                in_cycle = false;
                current_max = 0.0;
            }
        }
    }
    if in_cycle && current_max >= peak_threshold {
        peaks.push(current_max);
    }
    peaks
}

/// Shared 8 000 yr `Yoshida4` integration at `i₀ = 65°` using 600 steps/yr so
/// perihelion at `q ≈ 0.16 AU` (`e ≈ 0.84`) is accurately resolved.
fn shared_65_deg_yoshida4_trace() -> &'static KozaiTrace {
    static TRACE: OnceLock<KozaiTrace> = OnceLock::new();
    TRACE.get_or_init(|| kozai_run(65.0, Integrator::Yoshida4, RUN_YEARS, 600))
}

/// A planet started at `i₀ = 65°` reaches the quadrupole Kozai–Lidov peak
/// eccentricity `e_max = √(1 − (5/3)·cos² 65°) = 0.83805 ± 0.02` over 8 000 yr.
#[test]
fn kozai_peak_eccentricity_at_65_degrees() {
    let expected = kozai_max_eccentricity(65.0_f64.to_radians());
    assert!(
        abs(expected - 0.838_05) < 1e-4,
        "analytical e_max(65°) = {expected:.5}"
    );
    let trace = shared_65_deg_yoshida4_trace();
    assert!(
        abs(trace.e_max - 0.838_05) <= 0.02,
        "65° Yoshida4 peak e = {:.5}, expected 0.83805 ± 0.02",
        trace.e_max
    );
    assert!(
        abs(trace.e_max - expected) <= 0.02,
        "65° Yoshida4 peak e = {:.5} vs formula {expected:.5}",
        trace.e_max
    );
}

/// A planet started at `i₀ = 50°` reaches `e_max = √(1 − (5/3)·cos² 50°) =
/// 0.55801 ± 0.02` and oscillates periodically with a second peak within 2% of
/// the first.
#[test]
fn kozai_peak_eccentricity_at_50_degrees() {
    let expected = kozai_max_eccentricity(50.0_f64.to_radians());
    assert!(
        abs(expected - 0.558_01) < 1e-4,
        "analytical e_max(50°) = {expected:.5}"
    );
    let trace = kozai_run(50.0, Integrator::Yoshida4, 18_000, 400);
    assert!(
        abs(trace.e_max - 0.558_01) <= 0.02,
        "50° Yoshida4 peak e = {:.5}, expected 0.55801 ± 0.02",
        trace.e_max
    );
    assert!(
        trace.distinct_peaks.len() >= 2,
        "expected at least 2 distinct Kozai peaks at 50°, got {:?}",
        trace.distinct_peaks
    );
    let p1 = trace.distinct_peaks[0];
    let p2 = trace.distinct_peaks[1];
    let rel_diff = abs(p2 - p1) / p1;
    assert!(
        rel_diff <= 0.02,
        "second peak {p2:.5} differed from first peak {p1:.5} by {:.2}% (> 2%)",
        rel_diff * 100.0
    );
}

/// Below the critical inclination (`i₀ = 35° < 39.2315°`), the orbit stays
/// nearly circular (`max e ≤ 0.05`) over 8 000 yr with no Kozai cycle.
#[test]
fn no_kozai_cycle_below_critical_inclination() {
    let trace = kozai_run(35.0, Integrator::Yoshida4, RUN_YEARS, 200);
    assert!(
        trace.e_max <= 0.05,
        "35° max eccentricity = {:.5}, expected ≤ 0.05 below critical inclination",
        trace.e_max
    );
}

/// At maximum eccentricity during the 65° Kozai cycle, the planet's inclination
/// sits at the critical angle `arccos(√(3/5)) = 39.23° ± 1.5°`.
#[test]
fn kozai_inclination_at_peak_is_critical() {
    let i_crit_deg = KOZAI_CRITICAL_INCLINATION_RAD.to_degrees();
    assert!(
        abs(i_crit_deg - 39.2315) < 1e-3,
        "critical inclination constant = {i_crit_deg:.4}°"
    );
    let trace = shared_65_deg_yoshida4_trace();
    assert!(
        abs(trace.i_at_e_max_deg - 39.23) <= 1.5,
        "inclination at peak e ({:.4}) was {:.3}°, expected 39.23° ± 1.5°",
        trace.e_max,
        trace.i_at_e_max_deg
    );
}

/// The secular Kozai invariant `√(1 − e²)·cos i` (averaged over one outer
/// companion orbit to remove the `P_out / 2` tidal ripple) is conserved to
/// within `1%` relative drift across the full 8 000 yr 65° oscillation.
#[test]
fn kozai_constant_conserved() {
    let trace = shared_65_deg_yoshida4_trace();
    assert!(
        abs(trace.kozai_constant_drift - 0.0) <= 0.01,
        "secular Kozai constant relative drift = {:.5}, expected 0 ± 0.01",
        trace.kozai_constant_drift
    );
}

/// The hierarchical `WisdomHolman` Kepler-splitting integrator reproduces the
/// same 65° Kozai peak eccentricity (`0.83805 ± 0.02`) over 8 000 yr at 200
/// steps per inner orbit.
#[test]
fn kozai_peak_matches_with_wisdom_holman() {
    let trace = kozai_run(65.0, Integrator::WisdomHolman, RUN_YEARS, 200);
    assert!(
        abs(trace.e_max - 0.838_05) <= 0.02,
        "65° WisdomHolman peak e = {:.5}, expected 0.83805 ± 0.02",
        trace.e_max
    );
}
