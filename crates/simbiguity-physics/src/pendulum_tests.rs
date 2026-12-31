//! Large-amplitude hinged pendulum period and energy-conservation tests.
//! Every scene steps the 1 m uniform hinged rod at 60 Hz (the demos' rate)
//! and compares its period against the exact elliptic-integral solution
//! `T = T₀ · (2/π) · K(sin(θ₀/2))`.

use simbiguity_math::{Quat, Vec3};

use crate::escapement::{pendulum_period, pendulum_period_at_amplitude};
use crate::joints::Joint;
use crate::rigid::RigidBody;
use crate::world::World;

/// The demos' fixed step.
const DT: f64 = 1.0 / 60.0;
/// Steps in one simulated second.
const SECOND: usize = 60;
/// Effective simple-pendulum length `I / (m·d) = 2L / 3` of a 1 m uniform rod
/// hinged at one end.
const ROD_EFF_LENGTH: f64 = 2.0 / 3.0;

/// Small-angle period `T₀ = 2π√(2L/(3g))` of the 1 m uniform hinged rod.
pub(crate) fn rod_small_angle_period() -> f64 {
    let g = World::new().gravity.acceleration.length();
    pendulum_period(ROD_EFF_LENGTH, g)
}

/// Builds a world containing a 1 m, 1 kg uniform rod hinged at its top end
/// at the origin, released from rest at `theta0_rad` radians from straight
/// down, with sleeping disabled and no damping.
fn build_hinged_rod(theta0_rad: f64) -> World {
    let mut w = World::new();
    w.rigid.sleep = false;
    let l = 1.0;
    let mut rod = RigidBody::new_box(
        1.0,
        Vec3::new(0.005, l / 2.0, 0.005),
        Vec3::new(theta0_rad.sin() * l / 2.0, -theta0_rad.cos() * l / 2.0, 0.0),
    )
    .expect("a valid rod");
    rod.orientation = Quat::from_axis_angle(Vec3::Z, theta0_rad);
    let rod_id = w.add_body(rod);
    let mut hinge =
        Joint::hinge(&w.bodies, None, rod_id, Vec3::ZERO, Vec3::Z).expect("a valid hinge");
    // Measure angle directly from hanging straight down so large swings
    // (past ±90°) never wrap across ±π relative to the release pose.
    hinge.reference = Quat::IDENTITY;
    w.add_joint(hinge).expect("bodies exist");
    w
}

/// Simulates the 1 m uniform rod hinged at its top end, released from rest at
/// `theta0_deg` degrees, for 20 s at 60 Hz with no damping. Returns
/// `(period_s, final_peak_amplitude_deg, downward_crossings)`.
pub(crate) fn rod_swing(theta0_deg: f64) -> (f64, f64, usize) {
    let th = theta0_deg.to_radians();
    let mut w = build_hinged_rod(th);

    let mut prev = th;
    let mut crossings = alloc::vec::Vec::new();
    let mut swing_peak = th.abs();
    let mut last_half_swing_peak = th.abs();
    for i in 0..20 * SECOND {
        w.step(DT).expect("a valid step");
        let a = w.joints[0].coordinate(&w.bodies);
        swing_peak = swing_peak.max(a.abs());
        if prev > 0.0 && a <= 0.0 {
            crossings.push((i as f64 + prev / (prev - a)) * DT);
            last_half_swing_peak = swing_peak;
            swing_peak = a.abs();
        } else if prev < 0.0 && a >= 0.0 {
            last_half_swing_peak = swing_peak;
            swing_peak = a.abs();
        }
        prev = a;
    }
    let n = crossings.len();
    assert!(n >= 2, "the rod kept swinging ({n} crossings)");
    let period = (crossings[n - 1] - crossings[0]) / (n - 1) as f64;
    (period, last_half_swing_peak.to_degrees(), n)
}

/// Simulates the 1 m uniform rod released from rest at `theta0_deg` degrees
/// for 20 s at 60 Hz with no damping, asserting at least 5 downward crossings,
/// and returns `(period_s, final_peak_amplitude_deg)`.
pub(crate) fn rod_period(theta0_deg: f64) -> (f64, f64) {
    let (period, peak_deg, n) = rod_swing(theta0_deg);
    assert!(n >= 5, "the rod kept swinging ({n} crossings)");
    (period, peak_deg)
}

/// Asserts that the hinged rod released at `theta0_deg` matches both the
/// textbook elliptic-integral ratio `expected_ratio` (via
/// `pendulum_period_at_amplitude`) and the simulated period ratio within `tol`.
fn assert_rod_period_ratio(theta0_deg: f64, expected_ratio: f64, tol: f64) {
    let g = World::new().gravity.acceleration.length();
    let t0 = rod_small_angle_period();
    let exact_ratio = pendulum_period_at_amplitude(ROD_EFF_LENGTH, g, theta0_deg.to_radians()) / t0;
    assert!(
        (exact_ratio - expected_ratio).abs() < 1e-5,
        "{theta0_deg}° elliptic ratio {exact_ratio:.6} vs {expected_ratio:.5}"
    );
    let (period, _) = rod_period(theta0_deg);
    let measured_ratio = period / t0;
    let err = (measured_ratio / exact_ratio - 1.0).abs();
    assert!(
        err <= tol,
        "{theta0_deg}° period ratio {measured_ratio:.5} vs {exact_ratio:.5} (rel err {err:.4})"
    );
}

/// At 30° amplitude, circular error lengthens the pendulum's period by
/// `(2/π)·K(sin 15°) = 1.01741` (within ±0.3%).
#[test]
fn hinged_rod_period_at_30_degrees() {
    assert_rod_period_ratio(30.0, 1.01741, 0.003);
}

/// At 90° amplitude, the exact period ratio is `(2/π)·K(sin 45°) = 1.18034`
/// (within ±0.5%).
#[test]
fn hinged_rod_period_at_90_degrees() {
    assert_rod_period_ratio(90.0, 1.18034, 0.005);
}

/// At 150° amplitude (near-inverted release), the exact period ratio is
/// `(2/π)·K(sin 75°) = 1.76220` (within ±1%).
#[test]
fn hinged_rod_period_at_150_degrees() {
    assert_rod_period_ratio(150.0, 1.76220, 0.01);
}

/// With no damping, a hinged rod released at 90° must preserve its swing
/// amplitude within 1° after 20 s: a damped solver would shorten the period
/// and hide the elliptic-integral circular error.
#[test]
fn hinged_rod_keeps_its_amplitude_at_90_degrees() {
    let (_, peak_deg) = rod_period(90.0);
    assert!(
        (peak_deg - 90.0).abs() <= 1.0,
        "90° rod amplitude after 20 s drifted to {peak_deg:.3}°"
    );
}
