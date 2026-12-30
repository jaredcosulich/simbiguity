//! Mechanisms: the acceptance table of the mechanisms plan. Each test runs
//! a scene from [`crate::mechanism_scenes`] (the same scenes the
//! `clockwork` example prints) and checks it against the textbook answer.

use core::f64::consts::TAU;

use simbiguity_math::Vec3;

use crate::joints::Joint;
use crate::mechanism_scenes::{
    clock_ticks, counterweighted_lever_acceleration, gear_pair_turns, keys, latch_drawn,
    rack_travel, ratchet_holds, try_key, DT, GATES,
};
use crate::mechanisms::Coupling;
use crate::rigid::RigidBody;
use crate::world::World;

/// A 21-tooth gear driving a 9-tooth one turns it 21/9 = 2⅓ times per
/// turn, the other way. The ratio is a rule, not tooth contact, so it is
/// exact to rounding once the train has stopped.
#[test]
fn gear_pair_turns_seven_thirds() {
    let run = gear_pair_turns().unwrap();
    assert!(run.driver_turns > 0.9, "driver {}", run.driver_turns);
    // To four places, the plan's 2.3333 turns per turn…
    let four_places = (run.ratio() * 1e4).round() / 1e4;
    assert_eq!(four_places, 2.3333, "ratio {}", run.ratio());
    // …and exactly 21/9 = 2.3333333… to within ±1e-6.
    assert!(
        (run.ratio() - 21.0 / 9.0).abs() < 1e-6,
        "ratio {}",
        run.ratio()
    );
}

/// A 20-tooth windlass ratchet wound one turn holds a 5 kg bucket's
/// 5 N·m: it falls back onto the pawl at the last tooth and sags less
/// than a milliradian (couplings are as soft as joints, ~τ/(I·ω²)).
#[test]
fn ratchet_holds_against_back_torque() {
    let run = ratchet_holds().unwrap();
    assert!(run.clicks >= 18, "clicks {}", run.clicks);
    // Held at its tooth: 0 rad of slip, within ±1e-3 rad.
    assert!(
        (run.slipped - 0.0).abs() < 1e-3,
        "slipped {} rad",
        run.slipped
    );
}

/// Lift the pawl and the same torque runs the wheel back: the ratchet,
/// not friction, was what held it.
#[test]
fn a_released_ratchet_runs_back() {
    let run = ratchet_holds().unwrap();
    assert!(run.released_slip > 0.5, "ran back {}", run.released_slip);
}

/// The right key's bit lifts every lever to its own gate height (within
/// the lock's ½ mm tolerance), so the stump passes and the bolt is
/// thrown.
#[test]
fn right_key_lifts_every_lever_into_its_gate() {
    let (right, _) = keys();
    let run = try_key(&right).unwrap();
    for (lift, gate) in run.lifts.iter().zip(GATES) {
        assert!((lift - gate).abs() < 0.0005, "lift {lift} vs gate {gate}");
    }
    // 1: the bolt is thrown.
    assert_eq!(u8::from(run.thrown), 1, "bolt {} m", run.bolt_travel);
}

/// A key cut 1 mm high at one step lifts that lever past its gate: the
/// stump meets solid lever, the bolt stays home and the key stops part
/// way round, as a hand feels a wrong key stick.
#[test]
fn wrong_key_by_one_step_does_not_open() {
    let (_, wrong) = keys();
    let run = try_key(&wrong).unwrap();
    // 0: the bolt is not thrown.
    assert_eq!(u8::from(run.thrown), 0, "bolt {} m", run.bolt_travel);
    assert!(run.bolt_travel < 0.001, "bolt {} m", run.bolt_travel);
    assert!(run.key_angle < 1.5, "key {} rad", run.key_angle);
}

/// 0.2 kg at 0.3 m against 0.3 kg at 0.2 m: the moments cancel, so the
/// lever let go level stays level (no angular acceleration).
#[test]
fn counterweighted_lever_balances() {
    let alpha = counterweighted_lever_acceleration(&[(0.2, 0.3), (0.3, -0.2)]).unwrap();
    // 0 rad/s², within ±1e-6.
    assert!((alpha - 0.0).abs() < 1e-6, "alpha {alpha}");
}

/// Move the light weight in to 0.2 m and the heavy side wins: the net
/// moment about z is −g·Σmᵢxᵢ = −9.81·(0.04 − 0.06) = +0.196 N·m, so the
/// lever tips the positive way (its −x end, the heavy one, going down).
/// The balance test is not passing by accident.
#[test]
fn an_unbalanced_lever_tips() {
    let alpha = counterweighted_lever_acceleration(&[(0.2, 0.2), (0.3, -0.2)]).unwrap();
    assert!(alpha > 0.1, "alpha {alpha}");
}

/// A seconds pendulum (g/π² = 0.994 m) driving an anchor escapement ticks
/// once a second, its period 2π√(L/g) = 2 s split into two ticks, and
/// the weight keeps it swinging.
#[test]
fn escapement_ticks_with_a_seconds_pendulum() {
    let run = clock_ticks(20.0).unwrap();
    assert!(run.intervals.len() >= 12, "{} ticks", run.intervals.len());
    let mean = run.mean_interval();
    assert!((mean - 1.0).abs() < 0.005, "mean tick {mean} s");
    assert!(run.amplitude > 0.04, "amplitude {} rad", run.amplitude);
}

/// A 2 cm pinion turned one radian moves its rack x = r·θ = 2 cm.
#[test]
fn a_rack_moves_the_pinions_radius_per_radian() {
    let (theta, x) = rack_travel().unwrap();
    assert!(theta > 0.5, "theta {theta}");
    assert!((x - 0.02 * theta).abs() < 1e-4, "x {x} vs {}", 0.02 * theta);
}

/// A door latch drawn by a 20 mm/rad handle cam held at 0.5 rad is in
/// 10 mm; let go, its spring pushes it back out.
#[test]
fn a_latch_is_drawn_by_its_handle_and_springs_back() {
    let (held, after) = latch_drawn().unwrap();
    assert!((held - 0.010).abs() < 0.001, "held {held} m");
    assert!(after < 0.001, "after {after} m");
}

/// The same mechanism run twice gives bit-identical results: puzzle
/// checking and replay depend on it.
#[test]
fn mechanisms_are_deterministic() {
    assert_eq!(gear_pair_turns().unwrap(), gear_pair_turns().unwrap());
    let (_, wrong) = keys();
    assert_eq!(try_key(&wrong).unwrap(), try_key(&wrong).unwrap());
}

/// Two equal gears with 0.2 rad of backlash: the driver turns up to
/// 0.1 rad (half the gap) before the follower moves at all, then drives
/// it round with the follower somewhere inside the gap — never past it —
/// as in a worn clock train.
#[test]
fn backlash_lets_the_driver_turn_before_the_follower() {
    let mut w = World::new();
    let mut hinge = |at: Vec3| {
        let b = w.add_body(RigidBody::new_box(0.05, Vec3::new(0.02, 0.02, 0.005), at).unwrap());
        w.add_joint(Joint::hinge(&w.bodies, None, b, at, Vec3::Z).unwrap())
            .unwrap()
    };
    let driver = hinge(Vec3::ZERO);
    let follower = hinge(Vec3::new(0.2, 0.0, 0.0));
    w.joints[driver.index()] = w.joints[driver.index()]
        .clone()
        .with_motor(1.0, 1.0)
        .unwrap();
    let gear = Coupling::gear_pair(driver, follower, 10, 10)
        .unwrap()
        .with_backlash(0.2)
        .unwrap();
    let c = w.add_coupling(gear).unwrap();
    let q = |w: &World, j: crate::id::JointId| w.couplings[c.index()].coordinate(j).unwrap_or(0.0);
    // 1 rad/s for 3 steps: under 0.05 rad, inside the gap.
    for _ in 0..3 {
        w.step(DT).unwrap();
    }
    assert!(q(&w, driver) > 0.01, "driver {}", q(&w, driver));
    assert!(q(&w, follower).abs() < 1e-6, "follower {}", q(&w, follower));
    // Run on to a full radian: the follower is driven round, lagging by
    // no more than half the gap (a few mrad of give, as couplings are
    // soft like joints).
    for _ in 0..60 {
        w.step(DT).unwrap();
    }
    let lag = q(&w, driver) + q(&w, follower);
    assert!(lag > 0.0 && lag < 0.105, "lag {lag}");
    assert!(q(&w, follower) < -0.5, "follower {}", q(&w, follower));
    assert!(q(&w, driver) > 0.5 && q(&w, driver) < TAU);
}
