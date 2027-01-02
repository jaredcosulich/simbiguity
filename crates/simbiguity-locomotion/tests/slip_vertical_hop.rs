//! Acceptance tests for vertical SLIP hopping contact time, peak leg
//! compression, lift-off speed recovery, and frame-rate independence.
//!
//! For a point mass $m$ landing vertically at $y = L_0$ with downward speed
//! $v_0$ directly over the planted foot, undamped stance obeys
//! $m\ddot{y} = k(L_0 - y) - m g$ while $y < L_0$. With natural frequency
//! $\omega = \sqrt{k / m}$:
//!
//! - Contact time: $t_c = (\pi + 2 \arctan(g / (\omega v_0))) / \omega$
//! - Peak compression: $\delta_{\max} = g/\omega^2 + \sqrt{(g/\omega^2)^2 + (v_0/\omega)^2}$
//! - Lift-off speed at $y = L_0$: $+v_0$ (exact energy conservation)

use core::f64::consts::PI;

use simbiguity_locomotion::{SlipModel, SlipPhase};

const MASS_KG: f64 = 70.0;
const REST_LENGTH_M: f64 = 1.0;
const STIFFNESS_N_PER_M: f64 = 20_000.0;
const GRAVITY_M_S2: f64 = 9.81;

fn natural_omega() -> f64 {
    (STIFFNESS_N_PER_M / MASS_KG).sqrt()
}

fn closed_form_contact_time(v0: f64) -> f64 {
    let omega = natural_omega();
    (PI + 2.0 * (GRAVITY_M_S2 / (omega * v0)).atan()) / omega
}

fn closed_form_peak_compression(v0: f64) -> f64 {
    let omega = natural_omega();
    let static_sag = GRAVITY_M_S2 / (omega * omega);
    static_sag + (static_sag * static_sag + (v0 / omega).powi(2)).sqrt()
}

fn vertical_hop(v0: f64, dt: f64) -> SlipModel {
    let mut slip = SlipModel::new(
        MASS_KG,
        REST_LENGTH_M,
        STIFFNESS_N_PER_M,
        GRAVITY_M_S2,
        1.2,
        REST_LENGTH_M,
        0.0,
    )
    .expect("valid SLIP parameters");
    slip.x = 0.0;
    slip.vx = 0.0;
    slip.y = REST_LENGTH_M;
    slip.vy = -v0;
    slip.start_stance(0.0, 0.0);

    let max_steps = ((2.0 / dt) as usize).max(100);
    for _ in 0..max_steps {
        slip.step(dt, |_| 0.0);
        if slip.phase == SlipPhase::Flight {
            break;
        }
    }
    assert_eq!(
        slip.phase,
        SlipPhase::Flight,
        "vertical hop must lift off back into flight"
    );
    slip
}

/// Vertical hop at v0 = 1 m/s stays in stance for the exact closed-form (pi + 2*atan(g/(omega*v0)))/omega = 0.248080 s within ±1e-5 s.
#[test]
fn vertical_hop_contact_time_at_1_m_s_matches_closed_form() {
    let slip = vertical_hop(1.0, 1.0 / 60.0);
    let tc = slip
        .last_stance_duration_s()
        .expect("stance duration recorded at lift-off");
    let expected = closed_form_contact_time(1.0);
    assert!(
        (expected - 0.248080).abs() <= 1e-6,
        "analytic check: expected ~0.248080 s, got {expected}"
    );
    assert!(
        (tc - expected).abs() <= 1e-5,
        "v0=1.0 m/s contact time {tc:.8} s drifted from closed form {expected:.8} s"
    );
}

/// Vertical hop at v0 = 2 m/s stays in stance for the exact closed-form 0.219276 s within ±1e-5 s.
#[test]
fn vertical_hop_contact_time_at_2_m_s_matches_closed_form() {
    let slip = vertical_hop(2.0, 1.0 / 60.0);
    let tc = slip
        .last_stance_duration_s()
        .expect("stance duration recorded at lift-off");
    let expected = closed_form_contact_time(2.0);
    assert!(
        (expected - 0.219276).abs() <= 1e-6,
        "analytic check: expected ~0.219276 s, got {expected}"
    );
    assert!(
        (tc - expected).abs() <= 1e-5,
        "v0=2.0 m/s contact time {tc:.8} s drifted from closed form {expected:.8} s"
    );
}

/// Vertical hop at v0 = 1 m/s reaches the exact closed-form peak leg compression g/w^2 + sqrt((g/w^2)^2 + (v0/w)^2) = 0.102737 m within ±1e-5 m.
#[test]
fn vertical_hop_peak_compression_matches_closed_form() {
    let slip = vertical_hop(1.0, 1.0 / 60.0);
    let peak = slip
        .last_peak_compression_m()
        .expect("peak compression recorded at lift-off");
    let expected = closed_form_peak_compression(1.0);
    assert!(
        (expected - 0.102737).abs() <= 1e-6,
        "analytic check: expected ~0.102737 m, got {expected}"
    );
    assert!(
        (peak - expected).abs() <= 1e-5,
        "v0=1.0 m/s peak compression {peak:.8} m drifted from closed form {expected:.8} m"
    );
}

/// Undamped vertical hop lifts off at y = L0 with upward speed equal to the touchdown speed v0 = 1.00000 m/s within ±1e-5 m/s.
#[test]
fn vertical_hop_lifts_off_at_the_touchdown_speed() {
    let v0 = 1.0;
    let slip = vertical_hop(v0, 1.0 / 60.0);
    let tc = slip
        .last_stance_duration_s()
        .expect("stance duration recorded at lift-off");
    // Rewind the post-lift-off ballistic motion to the interpolated lift-off instant.
    let dt_flight = slip.time_s() - tc;
    assert!(
        dt_flight >= 0.0,
        "post-step time {} must be >= lift-off time {tc}",
        slip.time_s()
    );
    let vy_liftoff = slip.vy + slip.gravity * dt_flight;
    let y_liftoff = slip.y - slip.vy * dt_flight - 0.5 * slip.gravity * dt_flight * dt_flight;

    assert!(
        (vy_liftoff - v0).abs() <= 1e-5,
        "expected lift-off speed {v0} ± 1e-5 m/s, got {vy_liftoff:.8} m/s"
    );
    assert!(
        (y_liftoff - REST_LENGTH_M).abs() <= 1e-5,
        "expected lift-off height {REST_LENGTH_M} ± 1e-5 m, got {y_liftoff:.8} m"
    );
}

/// Interpolated lift-off makes vertical-hop contact time independent of caller dt (1/60 s vs 0.37 ms agrees within ±2e-6 s).
#[test]
fn vertical_hop_contact_time_does_not_depend_on_caller_dt() {
    let slip_60hz = vertical_hop(1.0, 1.0 / 60.0);
    let slip_fine = vertical_hop(1.0, 0.00037);
    let tc_60hz = slip_60hz
        .last_stance_duration_s()
        .expect("60 Hz stance duration recorded");
    let tc_fine = slip_fine
        .last_stance_duration_s()
        .expect("0.37 ms stance duration recorded");
    let diff = (tc_60hz - tc_fine).abs();
    let expected = 0.0;
    assert!(
        (diff - expected).abs() <= 2e-6,
        "contact time depended on caller dt: 1/60 s gave {tc_60hz:.9} s, 0.37 ms gave {tc_fine:.9} s (diff {diff:.3e} s, expected {expected} ± 2e-6 s)"
    );
}

/// Gravity lengthens vertical-hop stance at v0 = 1 m/s to 1.33477 ± 1e-4 times the gravity-free spring half period pi/omega.
#[test]
fn gravity_lengthens_contact_beyond_the_spring_half_period() {
    let slip = vertical_hop(1.0, 1.0 / 60.0);
    let tc = slip
        .last_stance_duration_s()
        .expect("stance duration recorded at lift-off");
    let half_period = PI / natural_omega();
    let ratio = tc / half_period;
    assert!(
        (ratio - 1.33477).abs() <= 1e-4,
        "expected t_c / (pi/omega) = 1.33477 ± 1e-4, got {ratio:.6}"
    );
}
