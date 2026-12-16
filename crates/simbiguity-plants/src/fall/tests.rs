use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{Quat, Vec3};

use crate::fall::{
    samara_descent_speed, terminal_velocity_broadside, FallField, FallInput, FallingPlate,
    FallingRegime, Samara, APW_FLUTTER_TUMBLE_I_STAR, MAPLE_SAMARA_CONING_RAD,
};
use crate::oscillator::AIR_DENSITY_KG_M3;
use crate::species::SpeciesKind;
use crate::types::Leaf;

/// Verifies broadside terminal velocity matches sqrt(2 m g / (rho Cd A)) = 1.827 m/s within 0.005 m/s and returns 0 for invalid inputs.
#[test]
fn broadside_terminal_velocity() {
    let vt = terminal_velocity_broadside(0.001_5, 0.006, 1.2, 1.225);
    assert!(
        (vt - 1.827).abs() <= 0.005,
        "expected broadside terminal velocity 1.827 +- 0.005 m/s, got {vt:.6}"
    );
    assert_eq!(terminal_velocity_broadside(0.0, 0.006, 1.2, 1.225), 0.0);
    assert_eq!(terminal_velocity_broadside(-1.0, 0.006, 1.2, 1.225), 0.0);
    assert_eq!(
        terminal_velocity_broadside(f64::NAN, 0.006, 1.2, 1.225),
        0.0
    );
    assert_eq!(terminal_velocity_broadside(0.001_5, 0.0, 1.2, 1.225), 0.0);
}

/// Verifies thin light plates stay below the APW I* boundary and flutter with bounded pitch while thick heavy plates exceed it and tumble end over end.
#[test]
fn thick_plate_tumbles_thin_plate_flutters() {
    let mut thin = FallingPlate::custom(
        0.088,
        0.000_075,
        0.075,
        480.0,
        Vec3::new(0.0, 14.0, 0.0),
        101,
    )
    .expect("valid thin plate");
    thin.set_heading(0.0);
    thin.set_angle(0.45);
    assert!(
        thin.dimensionless_inertia() < APW_FLUTTER_TUMBLE_I_STAR,
        "expected thin I* < {APW_FLUTTER_TUMBLE_I_STAR}, got {}",
        thin.dimensionless_inertia()
    );
    assert_eq!(thin.regime(), FallingRegime::Flutter);

    let mut thick = FallingPlate::custom(
        0.070,
        0.000_320,
        0.055,
        760.0,
        Vec3::new(0.0, 14.0, 0.0),
        202,
    )
    .expect("valid thick plate");
    thick.set_heading(0.0);
    thick.set_angle(0.55);
    assert!(
        thick.dimensionless_inertia() > APW_FLUTTER_TUMBLE_I_STAR,
        "expected thick I* > {APW_FLUTTER_TUMBLE_I_STAR}, got {}",
        thick.dimensionless_inertia()
    );
    assert_eq!(thick.regime(), FallingRegime::Tumble);
    let regimes_separated = u8::from(
        thin.regime() == FallingRegime::Flutter && thick.regime() == FallingRegime::Tumble,
    );
    assert_eq!(regimes_separated, 1);

    let mut thin_min_x = 0.0_f64;
    let mut thin_max_x = 0.0_f64;
    let mut thin_max_rot = 0.0_f64;
    for _ in 0..400 {
        thin.step(0.02, |_| Vec3::ZERO);
        thin_min_x = thin_min_x.min(thin.position().x);
        thin_max_x = thin_max_x.max(thin.position().x);
        thin_max_rot = thin_max_rot.max(thin.net_rotation_rad());
        if thin.is_landed() {
            break;
        }
    }
    assert!(
        thin_max_rot < PI,
        "thin fluttering plate should keep bounded pitch (< pi), got {thin_max_rot:.3} rad"
    );
    assert!(
        thin_max_x - thin_min_x > 0.15,
        "thin fluttering plate should glide side to side, span = {:.3} m",
        thin_max_x - thin_min_x
    );

    let mut thick_max_rot = 0.0_f64;
    for _ in 0..400 {
        thick.step(0.02, |_| Vec3::ZERO);
        thick_max_rot = thick_max_rot.max(thick.net_rotation_rad());
        if thick.is_landed() {
            break;
        }
    }
    assert!(
        thick_max_rot > 2.0 * TAU,
        "thick tumbling plate should complete > 2 full revolutions, got {:.2} rev",
        thick_max_rot / TAU
    );
}

/// Verifies maple samara BEM equilibrium and dynamic drop match measured Acer descent speeds (1.0 +- 0.3 m/s) with rapid autorotation.
#[test]
fn maple_samara_descent_speed() {
    let vt_fn = samara_descent_speed(
        0.000_145,
        0.038,
        0.010_5,
        MAPLE_SAMARA_CONING_RAD,
        AIR_DENSITY_KG_M3,
    );
    assert!(
        (vt_fn - 1.0).abs() <= 0.3,
        "expected Acer samara descent speed 1.0 +- 0.3 m/s, got {vt_fn:.4}"
    );
    assert_eq!(samara_descent_speed(0.0, 0.038, 0.010_5, 0.35, 1.225), 0.0);

    let mut sam = Samara::maple();
    let seeded = Samara::maple_seeded(77);
    assert!(seeded.wing_span_m() > 0.03);
    assert!(seeded.wing_chord_m() > 0.008);
    assert!((seeded.coning_angle_rad() - MAPLE_SAMARA_CONING_RAD).abs() < 1e-12);
    assert!(seeded.equilibrium_spin_rate() > 30.0);
    assert!((sam.descent_speed() - 1.0).abs() <= 0.3);
    sam.set_ground_y(0.0);
    sam.set_position(Vec3::new(0.0, 12.0, 0.0));
    for _ in 0..200 {
        sam.step(0.02, |_| Vec3::ZERO);
    }
    assert!(
        !sam.is_landed(),
        "samara should still be descending from 12 m after 4 s"
    );
    assert!(sam.azimuth_rad().abs() > 10.0);
    let fall_speed = -sam.velocity().y;
    assert!(
        (fall_speed - sam.descent_speed()).abs() <= 0.12,
        "dynamic fall speed {fall_speed:.3} m/s should converge to BEM {:.3} m/s",
        sam.descent_speed()
    );
    assert!(
        sam.spin_rate_rad_s() > 30.0,
        "autorotating samara should spin rapidly, got {:.2} rad/s",
        sam.spin_rate_rad_s()
    );
}

/// Verifies ballistic dispersal distance equals H * U / v_t = 100 m to machine precision and handles non-positive or non-finite inputs.
#[test]
fn ballistic_dispersal_distance() {
    let d = crate::fall::ballistic_dispersal_distance(20.0, 5.0, 1.0);
    assert!(
        (d - 100.0).abs() <= 1e-9,
        "expected ballistic dispersal 100.0 +- 1e-9 m, got {d:.12}"
    );
    assert_eq!(
        crate::fall::ballistic_dispersal_distance(0.0, 5.0, 1.0),
        0.0
    );
    assert_eq!(
        crate::fall::ballistic_dispersal_distance(20.0, 5.0, 0.0),
        0.0
    );
    assert_eq!(
        crate::fall::ballistic_dispersal_distance(20.0, f64::NAN, 1.0),
        0.0
    );
}

/// Verifies falling leaves and maple samaras released into steady wind land downwind with a positive dot product along the wind direction.
#[test]
fn leaves_drift_downwind() {
    let wind = Vec3::new(4.0, 0.0, 1.5);
    let wind_dir = wind.normalize().expect("non-zero wind");
    let origin = Vec3::new(0.0, 6.0, 0.0);

    let mut field = FallField::new(42);
    field.spawn_leaf_canopy(SpeciesKind::Maple, 40, origin, 1.2, 1.5);
    field.spawn_samara_canopy(20, origin, 1.2, 1.5);
    for _ in 0..2000 {
        field.step_with(0.025, |_| wind);
        if field.state().airborne_plates == 0 && field.state().airborne_samaras == 0 {
            break;
        }
    }
    assert_eq!(
        field.state().airborne_plates,
        0,
        "all leaves should have landed"
    );
    assert_eq!(
        field.state().airborne_samaras,
        0,
        "all samaras should have landed"
    );
    let leaf_offset = field.mean_leaf_offset(origin);
    let samara_offset = field.mean_samara_offset(origin);
    let leaf_downwind = leaf_offset.x * wind_dir.x + leaf_offset.z * wind_dir.z;
    let samara_downwind = samara_offset.x * wind_dir.x + samara_offset.z * wind_dir.z;
    assert!(
        leaf_downwind > 1.0,
        "expected leaves to drift strongly downwind, got {leaf_downwind:.3} m"
    );
    assert!(
        samara_downwind > 1.0,
        "expected samaras to drift strongly downwind, got {samara_downwind:.3} m"
    );
    assert!(
        field.landed_count_near(
            Vec3::new(origin.x + leaf_offset.x, 0.0, origin.z + leaf_offset.z),
            30.0
        ) > 0
    );
}

/// Verifies FallField Simulation and Snapshot save/restore produce bit-identical replay, pack stride-12 instance buffers, and validate custom parameters.
#[test]
fn fall_field_simulation_snapshot_and_validation() {
    // Validation errors on custom plate and custom samara.
    assert!(FallingPlate::custom(0.0, 0.0001, 0.05, 500.0, Vec3::Y, 1).is_err());
    assert!(FallingPlate::custom(0.08, -1.0, 0.05, 500.0, Vec3::Y, 1).is_err());
    assert!(FallingPlate::custom(0.08, 0.0001, 0.0, 500.0, Vec3::Y, 1).is_err());
    assert!(FallingPlate::custom(0.08, 0.0001, 0.05, 1.0, Vec3::Y, 1).is_err());
    assert!(Samara::new(0.0, 0.038, 0.01, 0.35, 1).is_err());
    assert!(Samara::new(0.00015, 0.0, 0.01, 0.35, 1).is_err());
    assert!(Samara::new(0.00015, 0.038, 0.0, 0.35, 1).is_err());
    assert!(Samara::new(0.00015, 0.038, 0.01, 2.0, 1).is_err());

    let detached = Leaf {
        position: Vec3::new(1.0, 5.0, -0.5),
        rotation: Quat::IDENTITY,
        scale: 0.7,
        color: [0.9, 0.4, 0.1],
        transmitted_color: [0.8, 0.3, 0.05],
        exposure: 0.9,
        branch_id: 0,
    };
    let mut plate = FallingPlate::from_leaf(&detached, SpeciesKind::Birch, 7);
    assert_eq!(plate.position(), detached.position);
    assert_eq!(plate.color(), detached.color);
    plate.set_color([0.95, 0.55, 0.12]);
    assert_eq!(plate.color(), [0.95, 0.55, 0.12]);
    plate.set_ground_y(0.0);
    assert!(plate.thickness_ratio() > 0.0 && plate.thickness_ratio() < 0.01);
    plate.set_heading(0.25);
    assert!((plate.heading_rad() - 0.25).abs() < 1e-12);

    let mut field = FallField::new(99);
    field.apply(FallInput::SetGroundY(0.0));
    field.apply(FallInput::SetWind(Vec3::new(3.0, 0.0, 0.0)));
    field.apply(FallInput::SpawnPlate(plate));
    field.apply(FallInput::SpawnSamara(
        Samara::new(0.000_15, 0.038, 0.010, MAPLE_SAMARA_CONING_RAD, 11).expect("valid samara"),
    ));
    assert_eq!(field.plates_mut().len(), 1);
    assert_eq!(field.samaras_mut().len(), 1);
    assert_eq!(field.state().plate_count, 1);
    assert_eq!(field.state().samara_count, 1);

    for _ in 0..15 {
        field.step(Seconds::from_hz(60.0));
    }
    let snap = field.snapshot();
    for _ in 0..20 {
        field.step(Seconds::from_hz(60.0));
    }
    let mut buf_a = Vec::new();
    field.pack_instances(&mut buf_a);
    assert_eq!(buf_a.len(), 24);
    assert_eq!(buf_a[11], 0.0);
    assert_eq!(buf_a[23], 1.0);

    field.restore(&snap);
    for _ in 0..20 {
        field.step(Seconds::from_hz(60.0));
    }
    let mut buf_b = Vec::new();
    field.pack_instances(&mut buf_b);
    assert_eq!(
        buf_a, buf_b,
        "snapshot restore must produce bit-identical replay"
    );

    field.apply(FallInput::Clear);
    assert_eq!(field.state().plate_count, 0);
    assert_eq!(field.state().samara_count, 0);
}

/// Real-time budget: stepping 1,000 falling leaf plates at 60 Hz completes within 1 ms at p99.
#[test]
#[ignore = "realtime_budget"]
fn thousand_leaves_step() {
    let mut field = FallField::new(12345);
    field.spawn_leaf_canopy(
        SpeciesKind::Maple,
        1000,
        Vec3::new(0.0, 20.0, 0.0),
        8.0,
        6.0,
    );
    field.apply(FallInput::SetWind(Vec3::new(3.5, 0.0, 0.5)));
    // Warm up into steady flight (0.5 s) so leaves are mid-descent at wind speed.
    for _ in 0..30 {
        field.step(Seconds::from_hz(60.0));
    }

    let iterations = 30;
    let mut samples_ms = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = std::time::Instant::now();
        field.step(Seconds::from_hz(60.0));
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 1.0,
        "1000-leaf step p99 took {p99_ms:.3} ms (budget <= 1.0 ms)"
    );
}
