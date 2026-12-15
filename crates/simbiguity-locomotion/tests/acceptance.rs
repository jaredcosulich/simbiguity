//! Acceptance and physics verification tests for `simbiguity-locomotion`.
//!
//! Every entry in `crates/simbiguity-locomotion/capabilities.toml` and every
//! row of the plan acceptance table is verified here.

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_locomotion::{
    allometric_leg_stiffness, blade_element_lift_coeff, froude_number, hydrodynamic_drag,
    lighthill_power, lighthill_thrust, max_walk_speed, minimum_flight_speed,
    natural_pendulum_omega, pennycuick_wingbeat_frequency, solve_two_link_fk, solve_two_link_ik,
    speed_for_froude, strouhal_number, vault_height_offset, wing_loading, wrap_unit, Animal,
    AnimalInput, BodyPlan, CentralPatternGenerator, FlightRegime, Flyer, FlyerInput, FlyerPlan,
    FlyerPreset, Gait, InvertedPendulum, KneeBend, LegId, LimbArrangement, LocomotionError,
    SlipModel, SlipPhase, Species, Swimmer, SwimmerInput, SwimmerPlan, SwimmerPreset, SwimmingMode,
    TwoLinkAngles, AIR_DENSITY_SEA_LEVEL, GRAVITY, MIDLINE_POINTS, STROUHAL_OPTIMAL_MAX,
    STROUHAL_OPTIMAL_MIN,
};
use simbiguity_math::{Vec2, Vec3};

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

/// Trout cruising at nominal tail-beat frequency settles inside the Strouhal band St = 0.3 ± 0.1,
/// and remains inside [0.2, 0.4] from cruise to sprint as well as across eel and tuna presets.
#[test]
fn cruising_swimmer_strouhal_in_band() {
    let mut trout = Swimmer::new(SwimmerPreset::Trout);
    let dt = Seconds(1.0 / 60.0);
    for _ in 0..300 {
        trout.step(dt);
    }
    let st_cruise = trout.strouhal();
    assert!(
        (st_cruise - 0.3).abs() <= 0.1,
        "trout cruising Strouhal must be 0.3 ± 0.1, got {st_cruise}"
    );
    assert!(
        (STROUHAL_OPTIMAL_MIN..=STROUHAL_OPTIMAL_MAX).contains(&st_cruise),
        "trout cruising St={st_cruise} outside [0.2, 0.4]"
    );

    // Sprint at 10 Hz: speed rises proportionally and St stays inside [0.2, 0.4].
    let u_cruise = trout.speed();
    trout.set_tail_beat(10.0, trout.plan().cruise_amp_m);
    for _ in 0..300 {
        trout.step(dt);
    }
    assert!(
        trout.speed() > 2.0 * u_cruise,
        "sprint speed {} should be > 2x cruise {}",
        trout.speed(),
        u_cruise
    );
    assert!(
        (STROUHAL_OPTIMAL_MIN..=STROUHAL_OPTIMAL_MAX).contains(&trout.strouhal()),
        "trout sprint St={} outside [0.2, 0.4]",
        trout.strouhal()
    );

    // Eel (anguilliform) and tuna (thunniform) also cruise inside [0.2, 0.4].
    for preset in [SwimmerPreset::Eel, SwimmerPreset::Tuna] {
        let mut fish = Swimmer::new(preset);
        for _ in 0..420 {
            fish.step(dt);
        }
        assert!(
            (STROUHAL_OPTIMAL_MIN..=STROUHAL_OPTIMAL_MAX).contains(&fish.strouhal()),
            "{preset:?} cruising St={} outside [0.2, 0.4]",
            fish.strouhal()
        );
    }
}

/// Rock pigeon (m = 0.4 kg, S = 0.06 m^2, C_L,max = 1.5) has minimum flight speed 8.44 ± 0.01 m/s.
#[test]
fn pigeon_minimum_flight_speed() {
    let pigeon = Flyer::new(FlyerPreset::Pigeon);
    let v_min = pigeon.minimum_speed();
    assert!(
        (v_min - 8.44).abs() <= 0.01,
        "expected pigeon V_min = 8.44 ± 0.01 m/s, got {v_min}"
    );
    let direct = minimum_flight_speed(0.40, 0.060, 1.5, AIR_DENSITY_SEA_LEVEL, GRAVITY);
    assert!((direct - v_min).abs() < 1e-12);
    let ws = wing_loading(0.40, 0.060, GRAVITY);
    assert!((ws - pigeon.wing_loading()).abs() < 1e-12);
    assert!((ws - (0.40 * GRAVITY / 0.060)).abs() < 1e-12);
}

/// Pennycuick scaling ensures bigger birds flap slower: gull / pigeon wingbeat frequency < 1.0.
#[test]
fn bigger_bird_flaps_slower() {
    let gull = Flyer::new(FlyerPreset::Gull);
    let pigeon = Flyer::new(FlyerPreset::Pigeon);
    let hummingbird = Flyer::new(FlyerPreset::Hummingbird);

    let ratio = gull.wingbeat_frequency() / pigeon.wingbeat_frequency();
    assert!(
        ratio < 1.0,
        "gull ({:.2} Hz) must flap slower than pigeon ({:.2} Hz), ratio = {ratio}",
        gull.wingbeat_frequency(),
        pigeon.wingbeat_frequency()
    );
    assert!(
        pigeon.wingbeat_frequency() < hummingbird.wingbeat_frequency(),
        "pigeon ({:.2} Hz) must flap slower than hummingbird ({:.2} Hz)",
        pigeon.wingbeat_frequency(),
        hummingbird.wingbeat_frequency()
    );
}

/// Zero tail-beat frequency or amplitude yields zero Lighthill thrust (<= 1e-12) and coasts to rest.
#[test]
fn no_thrust_without_tail_beat() {
    // At rest with zero tail beat, thrust and speed remain <= 1e-12.
    let mut idle = Swimmer::new(SwimmerPreset::Trout);
    idle.set_tail_beat(0.0, 0.0);
    assert!(idle.thrust_n().abs() <= 1e-12);
    for _ in 0..60 {
        idle.step(Seconds(1.0 / 60.0));
        assert!(idle.thrust_n().abs() <= 1e-12);
        assert!(idle.speed().abs() <= 1e-12);
    }

    // Cruising swimmer that stops beating its tail gets zero thrust and coasts monotonically down.
    let mut coaster = Swimmer::new(SwimmerPreset::Trout);
    for _ in 0..240 {
        coaster.step(Seconds(1.0 / 60.0));
    }
    let u_initial = coaster.speed();
    assert!(u_initial > 0.5);
    coaster.set_tail_beat(0.0, coaster.plan().cruise_amp_m);
    assert!(coaster.thrust_n().abs() <= 1e-12);

    let mut prev_u = u_initial;
    for _ in 0..300 {
        coaster.step(Seconds(1.0 / 60.0));
        assert!(coaster.thrust_n().abs() <= 1e-12);
        assert!(coaster.speed() <= prev_u + 1e-12);
        prev_u = coaster.speed();
    }
    assert!(
        coaster.speed() < 0.25 * u_initial,
        "coasting fish should slow substantially, initial={u_initial}, after 5s={}",
        coaster.speed()
    );

    // Direct Lighthill formula zero-input guards.
    assert!(lighthill_thrust(3.4, 0.0, 0.06, 0.285, 0.8).abs() <= 1e-12);
    assert!(lighthill_thrust(3.4, 4.0, 0.0, 0.285, 0.8).abs() <= 1e-12);
}

/// Same seed produces bit-identical trajectories and bit-exact Snapshot restore for Swimmer & Flyer.
#[test]
fn swim_fly_deterministic() {
    let dt = Seconds(1.0 / 60.0);
    let mut s1 = Swimmer::with_seed(SwimmerPreset::Trout, 2026);
    let mut s2 = Swimmer::with_seed(SwimmerPreset::Trout, 2026);
    let mut f1 = Flyer::with_seed(FlyerPreset::Pigeon, 2026);
    let mut f2 = Flyer::with_seed(FlyerPreset::Pigeon, 2026);
    f1.start_takeoff();
    f2.start_takeoff();

    for _ in 0..180 {
        s1.step(dt);
        s2.step(dt);
        f1.step(dt, Vec3::new(-1.0, 0.0, 0.2));
        f2.step(dt, Vec3::new(-1.0, 0.0, 0.2));
    }
    assert_eq!(s1.state(), s2.state());
    assert_eq!(f1.state(), f2.state());

    // Snapshot save/restore bit-exactness for both engines.
    let s_snap = s1.snapshot();
    let f_snap = f1.snapshot();
    for _ in 0..60 {
        <Swimmer as Simulation>::step(&mut s1, dt);
        <Flyer as Simulation>::step(&mut f1, dt);
    }
    let s_after = s1.state().clone();
    let f_after = f1.state().clone();

    s1.restore(&s_snap);
    f1.restore(&f_snap);
    for _ in 0..60 {
        <Swimmer as Simulation>::step(&mut s1, dt);
        <Flyer as Simulation>::step(&mut f1, dt);
    }
    assert_eq!(s1.state(), &s_after);
    assert_eq!(f1.state(), &f_after);

    // Lockstep composition with Swimmer + Flyer on a shared FixedClock.
    let mut ls_swim = Swimmer::with_seed(SwimmerPreset::Eel, 7);
    let mut ls_fly = Flyer::with_seed(FlyerPreset::Hummingbird, 7);
    let mut lockstep = Lockstep::new(FixedClock::new(dt));
    for _ in 0..60 {
        lockstep.advance(dt, &mut [&mut ls_swim, &mut ls_fly]);
    }
    assert_eq!(
        ls_swim.state().time.to_bits(),
        ls_fly.state().time.to_bits()
    );
}

/// Validates swimming modes, midline point queries, ambient currents, formulas, and plan validation.
#[test]
fn swimmer_modes_envelopes_and_validation() {
    let eel_plan = SwimmerPlan::from_preset(SwimmerPreset::Eel);
    let trout_plan = SwimmerPlan::from_preset(SwimmerPreset::Trout);
    let tuna_plan = SwimmerPlan::from_preset(SwimmerPreset::Tuna);
    assert_eq!(eel_plan, SwimmerPlan::eel());
    assert_eq!(trout_plan, SwimmerPlan::trout());
    assert_eq!(tuna_plan, SwimmerPlan::tuna());
    assert_eq!(eel_plan.mode, SwimmingMode::Anguilliform);
    assert_eq!(trout_plan.mode, SwimmingMode::Carangiform);
    assert_eq!(tuna_plan.mode, SwimmingMode::Thunniform);
    assert!(trout_plan.added_mass_per_length() > 3.0);
    assert!((trout_plan.wavelength_m() - 0.95 * 0.30).abs() < 1e-12);

    // Eel undulates along its whole body (higher anterior envelope than trout and tuna).
    assert!(eel_plan.envelope(0.1) > trout_plan.envelope(0.1));
    assert!(trout_plan.envelope(0.3) > tuna_plan.envelope(0.3));
    assert!((eel_plan.envelope(1.0) - 1.0).abs() < 1e-12);
    assert!((trout_plan.envelope(1.0) - 1.0).abs() < 1e-12);
    assert!((tuna_plan.envelope(1.0) - 1.0).abs() < 1e-12);

    assert!(trout_plan.equilibrium_strouhal(trout_plan.cruise_amp_m) > 0.2);
    assert_eq!(trout_plan.equilibrium_strouhal(-1.0), 0.0);
    assert_eq!(strouhal_number(4.0, 0.06, 0.0), 0.0);
    assert!((strouhal_number(4.0, 0.06, 0.8) - 0.3).abs() < 1e-12);
    assert_eq!(lighthill_power(3.0, 0.0, 0.06, 0.3, 0.5), 0.0);
    assert!(lighthill_power(3.0, 4.0, 0.06, 0.3, 0.5) > 0.0);
    assert_eq!(hydrodynamic_drag(1000.0, 0.036, 0.024, -1.0), 0.0);
    assert!(hydrodynamic_drag(1000.0, 0.036, 0.024, 1.0) > 0.0);

    // Validation rejects invalid physical parameters.
    let mut bad = SwimmerPlan::trout();
    bad.mass_kg = 0.0;
    assert!(matches!(
        Swimmer::from_plan(bad, 1),
        Err(LocomotionError::InvalidBodyPlan(_))
    ));
    let mut custom = Swimmer::from_plan(SwimmerPlan::trout(), 9).expect("valid plan");
    custom.set_current(Vec3::new(0.2, 0.0, 0.0));
    custom.apply(SwimmerInput::SetTailBeat {
        freq_hz: 5.0,
        amp_m: 0.06,
    });
    custom.apply(SwimmerInput::SetHeading(core::f64::consts::FRAC_PI_2));
    custom.apply(SwimmerInput::SetCurrent(Vec3::new(0.2, 0.0, 0.0)));
    custom.step_in_flow(Seconds(0.1), |_| Vec3::new(0.2, 0.0, 0.0));
    assert_eq!(custom.midline().len(), MIDLINE_POINTS);
    let tail = custom.midline_at(1.0);
    assert!((tail.x - custom.plan().length_m).abs() < 1e-12);
    assert!(custom.drag_n() >= 0.0);
    assert!(custom.power_w() >= 0.0);
    assert!((0.0..=1.0).contains(&custom.efficiency()));
    assert!(custom.state().position.x > 0.0 && custom.state().position.z > 0.0);
}

/// Validates pigeon takeoff -> cruise -> stall, hummingbird hover, wingtip queries, and plan errors.
#[test]
fn flyer_regimes_hover_stall_and_validation() {
    let dt = Seconds(1.0 / 60.0);

    // Pigeon takeoff accelerates past V_min into attached-flow Cruise.
    let mut pigeon = Flyer::with_seed(FlyerPreset::Pigeon, 12);
    pigeon.start_takeoff();
    assert_eq!(pigeon.regime(), FlightRegime::Takeoff);
    for _ in 0..240 {
        pigeon.step(dt, Vec3::ZERO);
    }
    assert_eq!(pigeon.regime(), FlightRegime::Cruise);
    assert!(!pigeon.is_stalled());
    assert!(pigeon.airspeed() >= pigeon.minimum_speed());

    // Slowing the pigeon well below V_min triggers Stall and altitude loss.
    let y_before = pigeon.state().position.y;
    pigeon.apply(FlyerInput::SetTargetSpeed(4.5));
    pigeon.apply(FlyerInput::SetThrottle(0.5));
    for _ in 0..180 {
        pigeon.step(dt, Vec3::ZERO);
    }
    assert!(pigeon.is_stalled(), "pigeon below V_min must stall");
    assert_eq!(pigeon.regime(), FlightRegime::Stall);
    assert!(
        pigeon.state().position.y < y_before,
        "stalled pigeon must lose altitude"
    );

    // Hummingbird sustains symmetrical flapping hover at V = 0 m/s.
    let mut hum = Flyer::with_seed(FlyerPreset::Hummingbird, 33);
    for _ in 0..180 {
        hum.step(dt, Vec3::ZERO);
    }
    assert_eq!(hum.regime(), FlightRegime::Hover);
    assert!(!hum.is_stalled());
    assert!(hum.airspeed() < 0.2);
    assert!(hum.active_wingbeat_hz() > 35.0);
    assert!(hum.state().position.y > 0.5);
    assert!(hum.wing_angles().fold > 0.9);
    let left_tip = hum.wing_tip_offset(false);
    let right_tip = hum.wing_tip_offset(true);
    assert!((left_tip.z + right_tip.z).abs() < 1e-12);
    assert!(hum.lift_n() > 0.0 && hum.power_w() > 0.0);

    // Direct aerodynamic helpers and validation guards.
    assert!(blade_element_lift_coeff(0.15, 1.5) > 0.5);
    assert!(blade_element_lift_coeff(0.55, 1.5) < 1.5);
    assert!(blade_element_lift_coeff(-0.15, 1.5) < 0.0);
    assert_eq!(blade_element_lift_coeff(f64::NAN, 1.5), 0.0);
    assert_eq!(wing_loading(-1.0, 0.06, GRAVITY), 0.0);
    assert_eq!(minimum_flight_speed(0.4, 0.0, 1.5, 1.225, GRAVITY), 0.0);
    assert_eq!(
        pennycuick_wingbeat_frequency(0.4, 0.67, 0.0, 1.225, GRAVITY),
        0.0
    );

    let mut bad = FlyerPlan::from_preset(FlyerPreset::Pigeon);
    assert_eq!(bad, FlyerPlan::pigeon());
    assert_eq!(FlyerPlan::from_preset(FlyerPreset::Gull), FlyerPlan::gull());
    assert_eq!(
        FlyerPlan::from_preset(FlyerPreset::Hummingbird),
        FlyerPlan::hummingbird()
    );
    bad.wing_area_m2 = -0.1;
    assert!(matches!(
        Flyer::from_plan(bad, 1),
        Err(LocomotionError::InvalidBodyPlan(_))
    ));

    let mut gull = Flyer::from_plan(FlyerPlan::gull(), 5).expect("valid gull plan");
    gull.set_throttle(1.0);
    gull.apply(FlyerInput::SetHeading(0.3));
    gull.apply(FlyerInput::SetWind(Vec3::new(-1.0, 0.0, 0.0)));
    gull.set_position(Vec3::new(0.0, 10.0, 0.0));
    gull.set_velocity(Vec3::new(11.0, 0.0, 0.0));
    <Flyer as Simulation>::step(&mut gull, dt);
    assert!(gull.drag_n() > 0.0 && gull.thrust_n() >= 0.0);
    assert!(gull.plan().aspect_ratio() > 5.0);
}

/// Real-time school & flock budget: stepping 50 swimmers + 50 flapping birds with point queries
/// stays <= 2.0 ms per frame (raw p99 and max via `FramePacingStats::record`, no averaging).
#[test]
#[ignore = "realtime_budget"]
fn hundred_swimmers_and_flyers_step() {
    const BUDGET_MS: f64 = 2.0;
    const FRAMES: usize = 120;

    let mut school: Vec<Swimmer> = (0..50)
        .map(|i| {
            let preset = match i % 3 {
                0 => SwimmerPreset::Trout,
                1 => SwimmerPreset::Eel,
                _ => SwimmerPreset::Tuna,
            };
            Swimmer::with_seed(preset, 500 + i as u64)
        })
        .collect();
    let mut flock: Vec<Flyer> = (0..50)
        .map(|i| {
            let preset = match i % 3 {
                0 => FlyerPreset::Pigeon,
                1 => FlyerPreset::Gull,
                _ => FlyerPreset::Hummingbird,
            };
            Flyer::with_seed(preset, 700 + i as u64)
        })
        .collect();

    let dt = Seconds(1.0 / 60.0);
    let wind = Vec3::new(-1.5, 0.0, 0.4);
    let flow = |p: Vec3| Vec3::new(0.15 * p.z.sin(), 0.0, 0.05);

    // Warm-up tick
    for fish in &mut school {
        fish.step_in_flow(dt, flow);
    }
    for bird in &mut flock {
        bird.step(dt, wind);
    }

    let mut acc = 0.0_f64;
    let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_frame| {
        for fish in &mut school {
            fish.step_in_flow(dt, flow);
            acc += fish.midline_at(1.0).y;
        }
        for bird in &mut flock {
            bird.step(dt, wind);
            acc += bird.wing_tip_offset(true).y;
        }
    });
    assert!(acc.is_finite());
    std::println!("{}", stats.summary("hundred_swimmers_and_flyers_step"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, false, "hundred_swimmers_and_flyers_step")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
