//! Acceptance and physics verification tests for `simbiguity-locomotion`.
//!
//! Every entry in `crates/simbiguity-locomotion/capabilities.toml` and every
//! row of the plan acceptance table is verified here.

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_locomotion::{
    allometric_leg_stiffness, froude_number, max_walk_speed, natural_pendulum_omega,
    solve_two_link_fk, solve_two_link_ik, speed_for_froude, vault_height_offset, wrap_unit, Animal,
    AnimalInput, BodyPlan, CentralPatternGenerator, Gait, InvertedPendulum, KneeBend, LegId,
    LimbArrangement, LocomotionError, SlipModel, SlipPhase, Species, TwoLinkAngles, GRAVITY,
};
use simbiguity_math::Vec2;

/// Inverted-pendulum maximum walking speed equals `sqrt(g * L)` = 2.971 ± 0.005 m/s at L = 0.9 m.
#[test]
fn inverted_pendulum_max_walk_speed() {
    let v_max = max_walk_speed(0.9, GRAVITY).expect("valid max walk speed");
    assert!(
        (v_max - 2.971).abs() <= 0.005,
        "expected 2.971 ± 0.005 m/s at L=0.9m, got {v_max}"
    );
    let human = BodyPlan::human();
    // Below v_max, axial support acceleration at apex (angle=0) stays positive; above v_max it drops < 0.
    let sub = InvertedPendulum::new(human.leg_length_m, human.gravity, 0.0, 1.4 / 0.9)
        .expect("valid pendulum");
    assert!(sub.axial_support_accel() > 0.0);
    let over = InvertedPendulum::new(human.leg_length_m, human.gravity, 0.0, 3.2 / 0.9)
        .expect("valid pendulum");
    assert!(over.axial_support_accel() < 0.0);

    // Stepping an inverted pendulum from behind vertical vaults upward over mid-stance
    // and preserves specific mechanical energy within tight RK4 bounds.
    let mut p = InvertedPendulum::new(0.9, GRAVITY, -0.35, 1.8).expect("valid pendulum");
    let e0 = p.specific_energy();
    let mut max_y = p.height_above_foot();
    for _ in 0..80 {
        p.step(0.005);
        max_y = max_y.max(p.height_above_foot());
    }
    assert!(
        max_y > 0.895,
        "COM should vault near L = 0.9 m, got {max_y}"
    );
    let e1 = p.specific_energy();
    assert!(
        (e1 - e0).abs() < 1e-5,
        "pendulum energy drift {}",
        (e1 - e0).abs()
    );
    assert!(p.tangential_speed() > 0.0);
}

/// Human preset switches from walking to running at Froude number Fr = 0.5 ± 0.1.
#[test]
fn walk_to_run_froude_number() {
    let mut human = Animal::human(42);
    let l = human.body_plan().leg_length_m;
    let g = human.body_plan().gravity;
    let dt = Seconds(1.0 / 120.0);

    let mut transition_fr = None;
    for step_idx in 0..180 {
        let v = 0.8 + (step_idx as f64) * 0.025;
        human.set_target_speed(v);
        for _ in 0..120 {
            human.step(dt, |_, _| 0.0);
        }
        if human.gait() == Gait::Run {
            transition_fr = Some(froude_number(human.state().speed, l, g));
            break;
        }
    }

    let fr = transition_fr.expect("human must transition from walk to run");
    assert!(
        (fr - 0.5).abs() <= 0.1,
        "expected walk-to-run transition at Fr = 0.5 ± 0.1, got {fr}"
    );
}

/// Walking has duty factor strictly above 0.5, both analytically and measured from foot contacts.
#[test]
fn walking_duty_factor_above_half() {
    let mut human = Animal::human(7);
    human.set_target_speed(1.35);
    let dt = Seconds(1.0 / 120.0);
    for _ in 0..240 {
        human.step(dt, |_, _| 0.0);
    }
    assert_eq!(human.gait(), Gait::Walk);
    assert!(human.duty_factor() > 0.5);

    let mut contact_ticks = [0usize; 2];
    let total = 600usize;
    for _ in 0..total {
        human.step(dt, |_, _| 0.0);
        for (i, fc) in human.foot_contacts().iter().enumerate() {
            if fc.in_contact {
                contact_ticks[i] += 1;
            }
        }
    }
    for (leg, &ticks) in contact_ticks.iter().enumerate() {
        let measured = ticks as f64 / total as f64;
        assert!(
            measured > 0.5,
            "walking leg {leg} duty factor must be > 0.5, got {measured}"
        );
    }
}

/// Running, trotting, and galloping have duty factor strictly below 0.5 (aerial phases exist).
#[test]
fn running_duty_factor_below_half() {
    let mut human = Animal::human(11);
    human.set_target_speed(3.8);
    let dt = Seconds(1.0 / 120.0);
    for _ in 0..240 {
        human.step(dt, |_, _| 0.0);
    }
    assert_eq!(human.gait(), Gait::Run);
    assert!(human.duty_factor() < 0.5);

    let mut contact_ticks = [0usize; 2];
    let mut flight_ticks = 0usize;
    let total = 600usize;
    for _ in 0..total {
        human.step(dt, |_, _| 0.0);
        let contacts = human.foot_contacts();
        if contacts.iter().all(|c| !c.in_contact) {
            flight_ticks += 1;
        }
        for (i, fc) in contacts.iter().enumerate() {
            if fc.in_contact {
                contact_ticks[i] += 1;
            }
        }
    }
    assert!(flight_ticks > 0, "running must exhibit aerial flight ticks");
    for (leg, &ticks) in contact_ticks.iter().enumerate() {
        let measured = ticks as f64 / total as f64;
        assert!(
            measured < 0.5,
            "running leg {leg} duty factor must be < 0.5, got {measured}"
        );
    }
}

/// In a quadruped trot, diagonal pairs (FL+HR, FR+HL) stay in phase and FL vs FR offset is 0.5 ± 0.05.
#[test]
fn trot_diagonal_pairs_in_phase() {
    let mut horse = Animal::horse(19);
    horse.set_target_speed(3.8);
    let dt = Seconds(1.0 / 120.0);
    for _ in 0..480 {
        horse.step(dt, |_, _| 0.0);
    }
    assert_eq!(horse.gait(), Gait::Trot);

    let cpg = horse.cpg();
    let fl_vs_fr = cpg.phase_offset(0, 1);
    assert!(
        (fl_vs_fr - 0.5).abs() <= 0.05,
        "expected FL vs FR trot phase offset 0.5 ± 0.05, got {fl_vs_fr}"
    );
    let fl_vs_hr = cpg.phase_offset(0, 3);
    let diag_err = fl_vs_hr.min(1.0 - fl_vs_hr);
    assert!(
        diag_err <= 0.05,
        "diagonal pair FL & HR must be in phase, err = {diag_err}"
    );
    let fr_vs_hl = cpg.phase_offset(1, 2);
    let diag2_err = fr_vs_hl.min(1.0 - fr_vs_hl);
    assert!(
        diag2_err <= 0.05,
        "diagonal pair FR & HL must be in phase, err = {diag2_err}"
    );

    // Verify Pace switches to lateral pairs (FL+HL in phase, FL vs FR = 0.5).
    horse
        .set_gait_override(Some(Gait::Pace))
        .expect("pace valid for horse");
    for _ in 0..480 {
        horse.step(dt, |_, _| 0.0);
    }
    let fl_vs_hl = horse.cpg().phase_offset(0, 2);
    let lat_err = fl_vs_hl.min(1.0 - fl_vs_hl);
    assert!(lat_err <= 0.05, "pace lateral pair FL & HL err = {lat_err}");
}

/// Undamped SLIP stance phase conserves total mechanical energy within 1e-6 relative error.
#[test]
fn slip_stance_conserves_energy() {
    let human = BodyPlan::human();
    let mut slip = SlipModel::new(
        human.mass_kg,
        human.leg_length_m,
        human.leg_stiffness_n_per_m,
        human.gravity,
        1.15,
        1.02,
        3.6,
    )
    .expect("valid SLIP");

    assert_eq!(slip.phase, SlipPhase::Flight);
    // Advance until touchdown enters Stance.
    let mut entered_stance = false;
    for _ in 0..400 {
        slip.step(0.002, |_| 0.0);
        if slip.phase == SlipPhase::Stance {
            entered_stance = true;
            break;
        }
    }
    assert!(entered_stance, "SLIP must touch down into stance");

    let e_start = slip.total_energy();
    let mut max_rel_err = 0.0_f64;
    let mut stance_steps = 0usize;
    let mut max_compression = 0.0_f64;
    while slip.phase == SlipPhase::Stance && stance_steps < 400 {
        slip.step(0.001, |_| 0.0);
        stance_steps += 1;
        max_compression = max_compression.max(slip.compression());
        let rel = (slip.total_energy() - e_start).abs() / e_start.abs();
        max_rel_err = max_rel_err.max(rel);
    }
    assert!(stance_steps > 20, "stance lasted {stance_steps} steps");
    assert!(
        max_compression > 0.02,
        "leg spring must compress during stance"
    );
    assert_eq!(
        slip.phase,
        SlipPhase::Flight,
        "SLIP must lift off back to flight"
    );
    assert!(
        max_rel_err <= 1e-6,
        "SLIP stance relative energy error {max_rel_err:.3e} exceeded 1e-6"
    );
}

/// Snapshot save/restore is bit-exact and `Lockstep` drives multiple animals deterministically.
#[test]
fn snapshot_restore_is_bit_exact() {
    let mut a = Animal::horse(99);
    a.apply(AnimalInput::SetTargetSpeed(6.2));
    a.apply(AnimalInput::SetHeading(0.25));
    let dt = Seconds(1.0 / 60.0);
    for _ in 0..90 {
        <Animal as Simulation>::step(&mut a, dt);
    }

    let snap = a.snapshot();
    for _ in 0..90 {
        <Animal as Simulation>::step(&mut a, dt);
    }
    let after_first_run = a.state().clone();

    a.restore(&snap);
    for _ in 0..90 {
        <Animal as Simulation>::step(&mut a, dt);
    }
    assert_eq!(
        a.state(),
        &after_first_run,
        "snapshot restore must produce bit-identical state"
    );

    // Lockstep composition with two animals stepping on a shared FixedClock.
    let mut h1 = Animal::human(5);
    h1.apply(AnimalInput::SetTargetSpeed(2.4));
    let mut d1 = Animal::dog(5);
    d1.apply(AnimalInput::SetTargetSpeed(2.4));
    let mut lockstep = Lockstep::new(FixedClock::new(dt));
    for _ in 0..60 {
        lockstep.advance(dt, &mut [&mut h1, &mut d1]);
    }
    assert_eq!(h1.state().time.to_bits(), d1.state().time.to_bits());
    assert!(
        h1.state().position.x > 0.5 && d1.state().position.x > 0.5,
        "expected x > 0.5 after 1s, got h1={} d1={}",
        h1.state().position.x,
        d1.state().position.x
    );
}

/// Two-link analytical IK matches forward kinematics over bumpy terrain for both bend directions.
#[test]
fn two_link_ik_matches_fk_over_bumpy_ground() {
    let bumpy = |x: f64, _z: f64| 0.12 * (1.4 * x).sin() + 0.05 * (3.2 * x).cos();
    let mut dog = Animal::dog(13);
    dog.set_target_speed(2.4);
    let dt = Seconds(1.0 / 60.0);

    let plan = *dog.body_plan();
    let mut max_fk_err = 0.0_f64;
    let mut saw_pitch = false;
    for _ in 0..180 {
        dog.step(dt, bumpy);
        if dog.state().pitch_rad.abs() > 0.01 {
            saw_pitch = true;
        }
        for leg in dog.leg_angles() {
            let hip_2d = Vec2::new(leg.hip_position.x, leg.hip_position.y);
            let foot_2d = Vec2::new(leg.foot_position.x, leg.foot_position.y);
            let (_knee, fk_foot) = solve_two_link_fk(
                hip_2d,
                plan.upper_leg_m,
                plan.lower_leg_m,
                TwoLinkAngles {
                    hip_rad: leg.hip_rad,
                    knee_rad: leg.knee_rad,
                },
                plan.knee_bend,
            );
            let err = (fk_foot - foot_2d).length();
            max_fk_err = max_fk_err.max(err);
        }
    }
    assert!(saw_pitch, "dog torso must pitch over bumpy hills");
    assert!(
        max_fk_err < 1e-9,
        "FK(IK(foot)) must match solved foot position within 1e-9 m, got {max_fk_err}"
    );

    // Direct unit check of both KneeBend::Forward (human) and KneeBend::Backward (digitigrade).
    for bend in [KneeBend::Forward, KneeBend::Backward] {
        let hip = Vec2::new(0.0, 0.90);
        let target = Vec2::new(0.18, 0.08);
        let pose = solve_two_link_ik(hip, target, 0.48, 0.46, bend);
        let (fk_knee, fk_foot) = solve_two_link_fk(hip, 0.48, 0.46, pose.angles, bend);
        assert!((fk_foot - target).length() < 1e-9);
        assert!((fk_knee - pose.knee).length() < 1e-9);
    }
}

/// Validates allometric scaling, presets, CPG transitions, and error handling on invalid inputs.
#[test]
fn presets_allometry_and_error_guards() {
    for sp in [Species::Human, Species::Dog, Species::Horse, Species::Cat] {
        let plan = BodyPlan::from_species(sp);
        plan.validate().expect("preset must be valid");
        let expected_k = allometric_leg_stiffness(plan.mass_kg);
        assert!((plan.leg_stiffness_n_per_m - expected_k).abs() / expected_k < 0.05);
        assert!(natural_pendulum_omega(plan.leg_length_m, plan.gravity) > 0.0);
    }
    // Check Farley scaling k = 715 * M^0.67 at M = 70 kg.
    assert!((allometric_leg_stiffness(70.0) - 715.0 * 70.0_f64.powf(0.67)).abs() < 1e-6);
    assert!((speed_for_froude(0.5, 0.9, GRAVITY) - (0.5 * GRAVITY * 0.9).sqrt()).abs() < 1e-12);
    assert!(vault_height_offset(0.9, 0.3, 0.5) > vault_height_offset(0.9, 0.3, 0.0));

    // Invalid body plans & incompatible gaits return typed errors.
    let mut bad = BodyPlan::human();
    bad.mass_kg = -1.0;
    assert!(matches!(
        Animal::new(bad, 1),
        Err(LocomotionError::InvalidBodyPlan(_))
    ));
    let mut human = Animal::human(1);
    assert!(matches!(
        human.set_gait_override(Some(Gait::Gallop)),
        Err(LocomotionError::IncompatibleGait { .. })
    ));
    assert!(matches!(
        CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Trot, 10.0),
        Err(LocomotionError::IncompatibleGait { .. })
    ));
    assert!(matches!(
        InvertedPendulum::new(-0.5, GRAVITY, 0.2, 1.0),
        Err(LocomotionError::InvalidParameter { .. })
    ));
    assert!(matches!(
        SlipModel::new(70.0, 0.9, -10.0, GRAVITY, 1.1, 1.0, 3.0),
        Err(LocomotionError::InvalidParameter { .. })
    ));

    // Horse progresses through Walk -> Trot -> Canter -> Gallop as speed increases.
    let mut horse = Animal::horse(77);
    let mut seen = Vec::new();
    for &spd in &[1.5, 3.8, 5.6, 8.8] {
        horse.set_target_speed(spd);
        for _ in 0..240 {
            horse.step(Seconds(1.0 / 120.0), |_, _| 0.0);
        }
        seen.push(horse.gait());
    }
    assert_eq!(
        seen,
        vec![Gait::Walk, Gait::Trot, Gait::Canter, Gait::Gallop]
    );

    // Direct checks on LimbArrangement, BodyPlan, LegId, Gait, CPG, SlipModel, and Animal helpers.
    assert_eq!(LimbArrangement::Biped.leg_count(), 2);
    assert_eq!(LimbArrangement::Quadruped.leg_count(), 4);
    assert_eq!(BodyPlan::human().leg_count(), 2);
    assert_eq!(BodyPlan::horse().leg_count(), 4);
    assert_eq!(
        LegId::for_arrangement(LimbArrangement::Biped)[0],
        LegId::Left
    );
    assert_eq!(
        LegId::for_arrangement(LimbArrangement::Quadruped)[3],
        LegId::HindRight
    );

    assert!(Gait::Run.is_valid_for(LimbArrangement::Biped));
    assert!(!Gait::Gallop.is_valid_for(LimbArrangement::Biped));
    assert!(!Gait::Walk.is_running());
    assert!(Gait::Trot.is_running());
    assert_eq!(
        Gait::select_by_froude(LimbArrangement::Quadruped, 1.1, Gait::Walk, false),
        Gait::Trot
    );
    let trot_offsets = Gait::Trot.target_phase_offsets(LimbArrangement::Quadruped);
    assert!((trot_offsets[0] - trot_offsets[3]).abs() < 1e-12);
    assert!(Gait::Trot.stride_frequency_hz(3.8, 1.35, GRAVITY) > 1.0);
    assert!((wrap_unit(-0.25) - 0.75).abs() < 1e-12);

    let mut cpg =
        CentralPatternGenerator::new(LimbArrangement::Quadruped, Gait::Walk, 12.0).expect("cpg");
    assert_eq!(cpg.leg_count(), 4);
    cpg.set_gait(Gait::Trot);
    cpg.perturb_phase(0, 0.05);
    cpg.step(0.05, 1.5);
    assert!((0.0..1.0).contains(&cpg.phase_cycle(0)));
    assert!(cpg.phase_rad(0).is_finite());

    let mut slip = SlipModel::new(70.0, 0.9, 12_000.0, GRAVITY, 1.15, 0.85, 3.0).expect("slip");
    slip.start_stance(0.2, 0.0);
    assert_eq!(slip.phase, SlipPhase::Stance);
    assert!(slip.leg_length() > 0.0 && slip.leg_length() < 0.9);

    let mut cat = Animal::cat(55);
    cat.set_heading(core::f64::consts::FRAC_PI_2);
    cat.set_target_speed(2.0);
    for _ in 0..60 {
        cat.step(Seconds(1.0 / 60.0), |_, _| 0.0);
    }
    assert!(
        cat.state().position.z > 0.3,
        "heading pi/2 should advance along +Z"
    );
}

/// Real-time herd budget: stepping 100 mixed animals over bumpy terrain stays <= 2.0 ms per frame
/// (raw p99 and max via `FramePacingStats::record`, no averaging).
#[test]
#[ignore = "realtime_budget"]
fn hundred_animals_step() {
    const BUDGET_MS: f64 = 2.0;
    const FRAMES: usize = 120;

    let mut herd: Vec<Animal> = (0..100)
        .map(|i| {
            let mut a = match i % 4 {
                0 => Animal::horse(100 + i as u64),
                1 => Animal::dog(100 + i as u64),
                2 => Animal::human(100 + i as u64),
                _ => Animal::cat(100 + i as u64),
            };
            a.set_target_speed(1.5 + (i % 7) as f64 * 0.6);
            a
        })
        .collect();
    let dt = Seconds(1.0 / 60.0);
    let ground = |x: f64, z: f64| 0.08 * (1.2 * x).sin() + 0.04 * (0.9 * z).cos();

    // Warm-up tick
    for animal in &mut herd {
        animal.step(dt, ground);
    }

    let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_frame| {
        for animal in &mut herd {
            animal.step(dt, ground);
        }
    });
    std::println!("{}", stats.summary("hundred_animals_step"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "hundred_animals_step")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
