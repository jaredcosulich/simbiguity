//! Acceptance tests verifying exact Adler phase re-locking, zero mean-phase
//! drift, fourth-order RK4 convergence, and the small-signal exponential rate
//! of `CentralPatternGenerator`.
//!
//! With target gait phase offsets $\psi_i$ and phase errors
//! $\delta_i = \theta_i - 2\pi\psi_i$, the coupled-oscillator ring obeys
//!
//! $$\dot{\theta}_i = \omega + \frac{K}{N}\sum_{j \ne i}\sin(\delta_j - \delta_i).$$
//!
//! Because every pairwise coupling term is antisymmetric:
//! - For a biped ($N=2$) or a single-kicked quadruped ($N=4$), the relative
//!   error $\varphi$ satisfies the Adler equation $\dot{\varphi} = -K\sin\varphi$,
//!   whose closed-form solution is $\tan(\varphi/2) = \tan(\varphi_0/2)e^{-Kt}$.
//! - The mean phase $\bar{\delta} = \frac{1}{N}\sum_i \delta_i$ advances at
//!   exactly $\omega$ regardless of perturbation.

use core::f64::consts::{PI, TAU};

use simbiguity_locomotion::{CentralPatternGenerator, Gait, LimbArrangement};

const COUPLING_K_RAD_S: f64 = 10.0;
const STRIDE_FREQ_HZ: f64 = 1.5;
const RUN_DURATION_S: f64 = 0.2;

/// Closed-form Adler equation solution `2 * atan(tan(phi0 / 2) * exp(-k * t))`.
fn adler_phase(phi0: f64, k: f64, t: f64) -> f64 {
    2.0 * ((0.5 * phi0).tan() * (-k * t).exp()).atan()
}

/// Steps `cpg` for `steps` fixed increments of `dt` seconds at `freq_hz`,
/// returning `(initial_phases, final_unwrapped_phases)` for every active leg.
fn unwrapped_phases(
    cpg: &mut CentralPatternGenerator,
    steps: usize,
    dt: f64,
    freq_hz: f64,
) -> ([f64; 4], [f64; 4]) {
    let n = cpg.leg_count();
    let mut initial = [0.0; 4];
    let mut prev = [0.0; 4];
    for i in 0..n {
        let p = cpg.phase_rad(i);
        initial[i] = p;
        prev[i] = p;
    }
    let mut unwrapped = initial;

    for _ in 0..steps {
        cpg.step(dt, freq_hz);
        for i in 0..n {
            let cur = cpg.phase_rad(i);
            let mut diff = cur - prev[i];
            if diff < -PI {
                diff += TAU;
            } else if diff > PI {
                diff -= TAU;
            }
            unwrapped[i] += diff;
            prev[i] = cur;
        }
    }

    (initial, unwrapped)
}

/// Computes the three halving ratios `log2(err[i] / err[i + 1])` and their median.
fn observed_order_from_halvings(errors: &[f64; 4]) -> ([f64; 3], f64) {
    let mut ratios = [
        (errors[0] / errors[1]).log2(),
        (errors[1] / errors[2]).log2(),
        (errors[2] / errors[3]).log2(),
    ];
    let raw = ratios;
    ratios.sort_by(|a, b| a.total_cmp(b));
    (raw, ratios[1])
}

/// Runs the kicked biped CPG to `t = 0.2 s` with fixed RK4 substep `dt` and returns
/// the absolute error `|phi(0.2) - adler_phase(1.0, 10.0, 0.2)|`.
fn biped_relock_error_at_dt(dt: f64) -> f64 {
    let steps = (RUN_DURATION_S / dt).round() as usize;
    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, COUPLING_K_RAD_S)
            .expect("valid biped walk CPG");
    cpg.perturb_phase(1, 1.0);
    let (_, final_unwrapped) = unwrapped_phases(&mut cpg, steps, dt, STRIDE_FREQ_HZ);
    let offsets = Gait::Walk.target_phase_offsets(LimbArrangement::Biped);
    let delta0 = final_unwrapped[0] - TAU * offsets[0];
    let delta1 = final_unwrapped[1] - TAU * offsets[1];
    let phi = delta1 - delta0;
    let expected = adler_phase(1.0, COUPLING_K_RAD_S, RUN_DURATION_S);
    (phi - expected).abs()
}

/// Verifies a biped leg kicked by 1.0 rad re-locks along the exact Adler curve to 0.1475995 rad at 0.2 s within ±1e-7 rad.
#[test]
fn biped_phase_error_relocks_along_adler_curve() {
    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, COUPLING_K_RAD_S)
            .expect("valid biped walk CPG");
    cpg.perturb_phase(1, 1.0);

    let (_, final_unwrapped) = unwrapped_phases(&mut cpg, 50, 0.004, STRIDE_FREQ_HZ);
    let offsets = Gait::Walk.target_phase_offsets(LimbArrangement::Biped);
    let delta0 = final_unwrapped[0] - TAU * offsets[0];
    let delta1 = final_unwrapped[1] - TAU * offsets[1];
    let phi = delta1 - delta0;

    let expected = adler_phase(1.0, COUPLING_K_RAD_S, RUN_DURATION_S);
    assert!(
        (expected - 0.1475995).abs() <= 1e-7,
        "analytic check: expected ~0.1475995 rad, got {expected:.10}"
    );
    assert!(
        (phi - expected).abs() <= 1e-7,
        "biped phi(0.2 s) = {phi:.10} rad drifted from exact Adler {expected:.10} rad"
    );
    // Also check the public phase_error readout agrees with ±phi/2.
    assert!(
        ((cpg.phase_error(1) - cpg.phase_error(0)) - expected).abs() <= 1e-7,
        "biped phase_error difference drifted from exact Adler {expected:.10} rad"
    );
}

/// Verifies a single kicked quadruped leg re-locks along the exact Adler curve to 0.1475995 rad at 0.2 s while the three un-kicked legs stay mutually equal to 1e-12 rad.
#[test]
fn quadruped_kicked_leg_relocks_along_adler_curve() {
    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Quadruped, Gait::Trot, COUPLING_K_RAD_S)
            .expect("valid quadruped trot CPG");
    cpg.perturb_phase(0, 1.0);

    let (_, final_unwrapped) = unwrapped_phases(&mut cpg, 50, 0.004, STRIDE_FREQ_HZ);
    let offsets = Gait::Trot.target_phase_offsets(LimbArrangement::Quadruped);
    let deltas = [
        final_unwrapped[0] - TAU * offsets[0],
        final_unwrapped[1] - TAU * offsets[1],
        final_unwrapped[2] - TAU * offsets[2],
        final_unwrapped[3] - TAU * offsets[3],
    ];
    let phi = deltas[0] - deltas[1];

    let expected = adler_phase(1.0, COUPLING_K_RAD_S, RUN_DURATION_S);
    assert!(
        (phi - 0.1475995).abs() <= 1e-7,
        "quadruped phi(0.2 s) = {phi:.10} rad drifted from plan target 0.1475995 ± 1e-7 rad"
    );
    assert!(
        (phi - expected).abs() <= 1e-7,
        "quadruped phi(0.2 s) = {phi:.10} rad drifted from exact Adler {expected:.10} rad"
    );
    assert!(
        (deltas[1] - deltas[2]).abs() <= 1e-12,
        "un-kicked legs 1 and 2 diverged: {} vs {}",
        deltas[1],
        deltas[2]
    );
    assert!(
        (deltas[1] - deltas[3]).abs() <= 1e-12,
        "un-kicked legs 1 and 3 diverged: {} vs {}",
        deltas[1],
        deltas[3]
    );
    // Also check the public phase_error readout agrees with +3*phi/4 and -phi/4.
    assert!(
        (cpg.phase_error(0) - 0.75 * expected).abs() <= 1e-7,
        "quadruped kicked leg phase_error {} drifted from {}",
        cpg.phase_error(0),
        0.75 * expected
    );
}

/// Verifies antisymmetric coupling leaves the gait clock's mean phase advancing at exactly omega*t = 1.884956 rad in 0.2 s at 1.5 Hz within ±1e-12 rad.
#[test]
fn cpg_mean_phase_advances_at_exactly_omega() {
    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Quadruped, Gait::Trot, COUPLING_K_RAD_S)
            .expect("valid quadruped trot CPG");
    cpg.perturb_phase(0, 1.0);

    let (initial, final_unwrapped) = unwrapped_phases(&mut cpg, 50, 0.004, STRIDE_FREQ_HZ);
    let offsets = Gait::Trot.target_phase_offsets(LimbArrangement::Quadruped);

    let mean_initial: f64 = (0..4).map(|i| initial[i] - TAU * offsets[i]).sum::<f64>() / 4.0;
    let mean_final: f64 = (0..4)
        .map(|i| final_unwrapped[i] - TAU * offsets[i])
        .sum::<f64>()
        / 4.0;
    let advance = mean_final - mean_initial;
    let expected = TAU * STRIDE_FREQ_HZ * RUN_DURATION_S;

    assert!(
        (expected - 1.884956).abs() <= 1e-6,
        "analytic check: expected ~1.884956 rad, got {expected:.10}"
    );
    assert!(
        (advance - expected).abs() <= 1e-12,
        "mean phase advance {advance:.15} rad drifted from exact omega*t = {expected:.15} rad (err {:.3e})",
        (advance - expected).abs()
    );
}

/// Verifies RK4 integration of the CPG re-locking error converges at fourth order (4.0 ± 0.2) across h = 4, 2, 1, 0.5 ms.
#[test]
fn cpg_relock_error_converges_at_fourth_order() {
    let dts = [0.004, 0.002, 0.001, 0.0005];
    let errors = [
        biped_relock_error_at_dt(dts[0]),
        biped_relock_error_at_dt(dts[1]),
        biped_relock_error_at_dt(dts[2]),
        biped_relock_error_at_dt(dts[3]),
    ];
    let (ratios, median_order) = observed_order_from_halvings(&errors);
    assert!(
        (median_order - 4.0).abs() <= 0.2,
        "expected RK4 convergence order 4.0 ± 0.2, got median {median_order:.4} (ratios {ratios:?}, errors {errors:?})"
    );
}

/// Verifies a small kick (phi0 = 0.01 rad) re-locks in the linear limit at exponential rate K = 10.0 s^-1 within ±1e-4 relative.
#[test]
fn small_kick_relocks_at_rate_k() {
    let phi0 = 0.01;
    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, COUPLING_K_RAD_S)
            .expect("valid biped walk CPG");
    cpg.perturb_phase(1, phi0);

    let (_, final_unwrapped) = unwrapped_phases(&mut cpg, 50, 0.004, STRIDE_FREQ_HZ);
    let offsets = Gait::Walk.target_phase_offsets(LimbArrangement::Biped);
    let delta0 = final_unwrapped[0] - TAU * offsets[0];
    let delta1 = final_unwrapped[1] - TAU * offsets[1];
    let phi = delta1 - delta0;

    let observed_rate = -(phi / phi0).ln() / RUN_DURATION_S;
    let rel_err = (observed_rate - 10.0).abs() / 10.0;
    assert!(
        rel_err <= 1e-4,
        "small-kick rate {observed_rate:.8} s^-1 drifted from K = 10.0 s^-1 (rel err {rel_err:.3e})"
    );
}
