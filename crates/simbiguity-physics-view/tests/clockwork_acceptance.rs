//! Acceptance tests for the clockwork bench on the Mechanisms page:
//! 21:9 gear pair ratio, five-lever lock rejection of the wrong key,
//! seconds-pendulum anchor escapement tick interval, and native frame cost.

use std::time::Instant;

use simbiguity_physics_view::mechanisms::{Action, Mechanisms, Preset, STEP_HZ};

/// Driving the 21-tooth crank via the `GearsTurning` preset turns the
/// 9-tooth follower at the textbook 21/9 = 2.333333 ratio within ±1e-3.
#[test]
fn clockwork_gear_readout_matches_ratio() {
    let mut m = Mechanisms::new().unwrap();
    m.preset(Preset::GearsTurning).unwrap();
    let r = m.readouts();
    let expected = 2.333333_f64;
    assert!(
        r.gear_driver_turns > 0.5,
        "driver turns={}",
        r.gear_driver_turns
    );
    assert!(
        (r.gear_ratio - expected).abs() <= 1e-3,
        "expected gear ratio {expected:.6} ± 1e-3, got {:.6}",
        r.gear_ratio
    );
}

/// Trying the wrong key (cut 1 mm high on lever 3) via `WrongKeyStopped`
/// keeps the bolt travel at or below 1 mm (0.001 m) and identifies lever 3
/// as the blocker, while `RightKeyOpen` throws the bolt open.
#[test]
fn clockwork_wrong_key_bolt_stays_home() {
    let mut m = Mechanisms::new().unwrap();
    m.preset(Preset::WrongKeyStopped).unwrap();
    let wrong = m.readouts();
    let bolt_m = wrong.lock_bolt_mm / 1000.0;
    assert!(
        bolt_m <= 0.001,
        "wrong key moved bolt {bolt_m:.6} m (limit <= 0.001 m)"
    );
    assert_eq!(wrong.lock_thrown, 0.0);
    assert_eq!(wrong.lock_blocked_lever, 3.0);
    assert!(
        (wrong.lock_blocked_mm - 1.0).abs() < 0.25,
        "blocked_mm={}",
        wrong.lock_blocked_mm
    );

    m.preset(Preset::RightKeyOpen).unwrap();
    let right = m.readouts();
    assert_eq!(right.lock_thrown, 1.0);
    assert!(
        right.lock_bolt_mm >= 10.0,
        "right bolt_mm={}",
        right.lock_bolt_mm
    );
}

/// Starting the seconds-pendulum clock via `ClockTicking` produces a mean
/// tick interval of 1.000 s within ±1% (`L = g / π² ≈ 0.994 m`).
#[test]
fn clockwork_clock_tick_interval() {
    let mut m = Mechanisms::new().unwrap();
    m.preset(Preset::ClockTicking).unwrap();
    let r = m.readouts();
    assert!(r.clock_ticks >= 10.0, "ticks={}", r.clock_ticks);
    assert!(
        (r.clock_interval_s - 1.0).abs() <= 0.01,
        "expected tick interval 1.0 ± 0.01 s, got {:.4} s",
        r.clock_interval_s
    );
    assert!(
        (r.clock_length_m - 0.9936).abs() < 0.002,
        "length_m={}",
        r.clock_length_m
    );
}

/// Advisory real-time budget: the extra per-frame cost added natively by
/// stepping all four active clockwork bench mechanisms on top of the
/// Mechanisms room stays within 2.0 ms when run serially.
#[test]
#[ignore = "realtime_budget"]
fn clockwork_bench_frame_cost() {
    let mut baseline = Mechanisms::new().unwrap();
    let mut active = Mechanisms::new().unwrap();
    active.act(Action::CrankGears);
    active.act(Action::WindRatchet);
    active.act(Action::TryWrongKey);
    active.act(Action::StartClock);
    // Warm up caches and let the idle room settle before interleaved sampling.
    for _ in 0..10 {
        baseline.run_for(1.0 / STEP_HZ).unwrap();
        active.run_for(1.0 / STEP_HZ).unwrap();
    }

    let mut added_ms = Vec::with_capacity(60);
    for _ in 0..60 {
        let t0 = Instant::now();
        baseline.run_for(1.0 / STEP_HZ).unwrap();
        let base = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        active.run_for(1.0 / STEP_HZ).unwrap();
        let with_bench = t1.elapsed().as_secs_f64() * 1000.0;

        added_ms.push((with_bench - base).max(0.0));
    }
    added_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = added_ms[added_ms.len() / 2];
    assert!(
        median_ms <= 2.0,
        "clockwork bench added median frame step took {median_ms:.3} ms (advisory budget <= 2.0 ms)"
    );
}
