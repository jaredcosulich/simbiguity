//! Unit tests covering all public types, validation errors, edge cases, and
//! physical helpers across `simbiguity-aurora`.

use std::f64::consts::{FRAC_PI_2, PI};

use simbiguity_aurora::{
    AuroraConfig, AuroraCurtainSim, AuroraError, AuroraInput, ChargedParticle, DipoleField,
    EmissionModel, TrajectoryOutcome, DEFAULT_ATMOSPHERE_ALT_KM, EARTH_EQUATORIAL_B0_T,
    EARTH_RADIUS_M,
};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec3;

/// `DipoleField` validates parameters, evaluates exact equatorial & polar
/// field vectors, L-shell geometry, mirror latitudes, and Kp oval scaling.
#[test]
fn dipole_field_geometry_and_validation() {
    let earth = DipoleField::default();
    assert_eq!(earth, DipoleField::earth());
    assert!(DipoleField::new(0.0, EARTH_RADIUS_M).is_err());
    assert!(DipoleField::new(EARTH_EQUATORIAL_B0_T, -1.0).is_err());
    assert!(DipoleField::new(f64::NAN, EARTH_RADIUS_M).is_err());
    let custom = DipoleField::new(5e-5, 5e6).expect("valid custom dipole");
    assert_eq!(custom.b0_t, 5e-5);

    // At magnetic equator (R_E, 0, 0), B = (0, 0, +B0).
    let b_eq = earth.field_at_m(Vec3::new(EARTH_RADIUS_M, 0.0, 0.0));
    assert!(b_eq.x.abs() < 1e-18 && b_eq.y.abs() < 1e-18);
    assert!((b_eq.z - EARTH_EQUATORIAL_B0_T).abs() < 1e-15);

    // At magnetic north pole (0, 0, +R_E), B = (0, 0, -2 B0).
    let b_pole = earth.field_at_re(Vec3::new(0.0, 0.0, 1.0));
    assert!((b_pole.z + 2.0 * EARTH_EQUATORIAL_B0_T).abs() < 1e-15);
    assert_eq!(earth.field_at_re(Vec3::ZERO), Vec3::ZERO);

    // Shell magnitude agrees with 3D dipole evaluation.
    let l = 5.0;
    let lat = 0.4;
    let p_re = earth.field_line_point_re(l, 1.1, lat);
    assert!(
        (earth.field_at_re(p_re).length() - earth.field_magnitude_on_shell(l, lat)).abs() < 1e-12
    );
    assert_eq!(earth.field_magnitude_on_shell(0.0, 0.0), 0.0);
    assert_eq!(earth.equatorial_field_t(-1.0), 0.0);
    assert!((earth.equatorial_field_t(2.0) - EARTH_EQUATORIAL_B0_T / 8.0).abs() < 1e-16);

    // Footprint and loss cone reject L <= r_atm.
    assert!(earth
        .footprint_latitude_rad(1.0, DEFAULT_ATMOSPHERE_ALT_KM)
        .is_err());
    assert!(earth
        .loss_cone_angle_rad(1.0, DEFAULT_ATMOSPHERE_ALT_KM)
        .is_err());

    // Mirror latitude: pitch = pi/2 mirrors at equator (0 rad); smaller pitch mirrors higher.
    assert_eq!(
        earth
            .mirror_latitude_rad(FRAC_PI_2)
            .expect("equatorial mirror"),
        0.0
    );
    let m30 = earth
        .mirror_latitude_rad(30.0_f64.to_radians())
        .expect("30 deg mirror");
    let m60 = earth
        .mirror_latitude_rad(60.0_f64.to_radians())
        .expect("60 deg mirror");
    assert!(m30 > m60 && m60 > 0.0);
    assert!(earth.mirror_latitude_rad(0.0).is_err());
    assert!(earth.mirror_latitude_rad(PI).is_err());

    // Higher Kp expands auroral oval equatorward (lower latitude, lower L-shell).
    let lat_quiet = DipoleField::auroral_oval_latitude_deg(1.0);
    let lat_storm = DipoleField::auroral_oval_latitude_deg(8.0);
    assert!(lat_storm < lat_quiet);
    assert!(DipoleField::auroral_oval_l_shell(8.0) < DipoleField::auroral_oval_l_shell(1.0));
}

/// `ChargedParticle` validates constructors, computes pitch/parallel/latitude/altitude,
/// responds to E×B drift, and handles timed-out traces cleanly.
#[test]
fn boris_particle_validation_and_diagnostics() {
    let dipole = DipoleField::earth();
    assert!(ChargedParticle::electron_at_equator(&dipole, 0.8, 2.0, 0.5).is_err());
    assert!(ChargedParticle::electron_at_equator(&dipole, 4.0, 0.0, 0.5).is_err());
    assert!(ChargedParticle::electron_at_equator(&dipole, 4.0, 2.0, f64::NAN).is_err());

    assert!(ChargedParticle::custom_at_equator(&dipole, 0.5, 0.0, 1e6, 0.5, -1e8, 1.0).is_err());
    assert!(ChargedParticle::custom_at_equator(&dipole, 4.0, 0.0, 0.0, 0.5, -1e8, 1.0).is_err());
    assert!(ChargedParticle::custom_at_equator(&dipole, 4.0, 0.0, 1e6, 0.5, 0.0, 1.0).is_err());
    assert!(ChargedParticle::custom_at_equator(&dipole, 4.0, 0.0, 1e6, 0.5, -1e8, 0.0).is_err());

    let pitch = 40.0_f64.to_radians();
    let mut p = ChargedParticle::electron_at_equator(&dipole, 4.0, 3.0, pitch).expect("electron");
    assert!((p.pitch_angle_rad(&dipole) - pitch).abs() < 1e-12);
    assert!(p.speed_m_s() > 1e7);
    assert!(p.v_parallel(&dipole) > 0.0);
    assert!(p.latitude_rad().abs() < 1e-12);
    assert!((p.altitude_km(&dipole) - 3.0 * EARTH_RADIUS_M * 1e-3).abs() < 1e-6);

    // Zero-step trace times out gracefully.
    let outcome = p.trace_mirror_or_precipitate(&dipole, DEFAULT_ATMOSPHERE_ALT_KM, 0.1, 0);
    assert!(matches!(outcome, TrajectoryOutcome::TimedOut { .. }));

    // Electric field in `step_boris_with_fields` accelerates the charged particle.
    let mut eb = ChargedParticle {
        pos_m: Vec3::ZERO,
        vel_m_s: Vec3::ZERO,
        charge_over_mass: -1.0e5,
        mass_kg: 1.0,
    };
    eb.step_boris_with_fields(
        Vec3::new(0.0, 10.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0e-4),
        1.0e-3,
    );
    assert!(eb.vel_m_s.y < 0.0 && eb.pos_m.length() > 0.0);

    // Degenerate zero-position / zero-velocity edge cases never return NaN.
    let zero = ChargedParticle {
        pos_m: Vec3::ZERO,
        vel_m_s: Vec3::ZERO,
        charge_over_mass: -1.0,
        mass_kg: 1.0,
    };
    assert_eq!(zero.pitch_angle_rad(&dipole), 0.0);
    assert_eq!(zero.v_parallel(&dipole), 0.0);
    assert_eq!(zero.magnetic_moment(&dipole), 0.0);
    assert_eq!(zero.latitude_rad(), 0.0);
}

/// `EmissionModel` validates ranges, decreases deposition altitude as electron
/// energy increases, and scales flux monotonically with Kp.
#[test]
fn emission_model_validation_and_scaling() {
    let def = EmissionModel::default();
    assert_eq!(def.kp_index, 2.0);
    assert!(EmissionModel::new(-0.1, 2.0).is_err());
    assert!(EmissionModel::new(9.5, 2.0).is_err());
    assert!(EmissionModel::new(2.0, 0.1).is_err());
    assert!(EmissionModel::new(2.0, 30.0).is_err());

    let soft = EmissionModel::new(2.0, 0.5).expect("soft");
    let hard = EmissionModel::new(2.0, 12.0).expect("hard");
    assert!(
        hard.deposition_peak_altitude_km() < soft.deposition_peak_altitude_km(),
        "higher-energy electrons must penetrate deeper"
    );
    assert!(hard.peak_altitude_green_km() < soft.peak_altitude_green_km());
    assert!(soft.peak_altitude_red_km() > 220.0);
    assert!(hard.peak_altitude_violet_km() <= hard.peak_altitude_green_km());

    let storm = EmissionModel::new(8.0, 2.5).expect("storm");
    assert!(storm.kp_flux_scale() > def.kp_flux_scale());

    let d100 = EmissionModel::thermosphere(100.0);
    let d300 = EmissionModel::thermosphere(300.0);
    assert!(d100.n2_m3 > d300.n2_m3 && d100.o_m3 > d300.o_m3);
    assert!(d300.o_m3 / d300.n2_m3 > d100.o_m3 / d100.n2_m3);
}

/// `AuroraConfig`, `AuroraCurtainSim`, `AuroraState`, and `AuroraError`
/// validate inputs, clamp runtime controls, decay substorm pulses, and format errors.
#[test]
fn curtain_config_inputs_and_error_display() {
    let bad = AuroraConfig {
        ray_count: 4,
        ..AuroraConfig::default()
    };
    let err = AuroraCurtainSim::new(bad).expect_err("too few rays");
    assert!(format!("{err}").contains("ray_count"));

    let bad_shear = AuroraConfig {
        shear_rate: -1.0,
        ..AuroraConfig::default()
    };
    let err_shear = AuroraCurtainSim::new(bad_shear).expect_err("negative shear");
    assert!(format!("{err_shear}").contains("shear_rate"));

    let bad_span = AuroraConfig {
        span: 0.0,
        ..AuroraConfig::default()
    };
    assert!(matches!(
        AuroraCurtainSim::new(bad_span),
        Err(AuroraError::InvalidParameter { name: "span", .. })
    ));

    let mut sim = AuroraCurtainSim::new(AuroraConfig::default()).expect("default sim");
    let fp0 = sim.fingerprint();
    // Non-positive or NaN dt is a no-op.
    sim.step(Seconds(0.0));
    sim.step(Seconds(-1.0));
    sim.step(Seconds(f64::NAN));
    assert_eq!(sim.fingerprint(), fp0);

    sim.apply(AuroraInput::SetKp(12.0));
    assert_eq!(sim.state().kp_index, 9.0);
    sim.apply(AuroraInput::SetElectronEnergyKev(0.01));
    assert_eq!(sim.state().electron_energy_kev, 0.2);
    sim.apply(AuroraInput::SetShearRate(9.0));
    assert_eq!(sim.state().shear_rate, 4.0);
    sim.apply(AuroraInput::TriggerSubstormPulse(2.0));
    assert!((sim.state().substorm_pulse - 2.0).abs() < 1e-12);

    assert!(sim.state().sample_emission(0, 120.0).is_some());
    assert!(sim.state().sample_emission(999, 120.0).is_none());
    let em = sim.state().emission_model();
    assert_eq!(em.kp_index, sim.state().kp_index);
    assert_eq!(em.electron_energy_kev, sim.state().electron_energy_kev);
    assert!(sim.state().oval_latitude_deg() < 60.0);
    assert!(sim.state().hemispheric_power_gw() > 100.0);
    assert!(sim.state().mean_flux() > 0.0);

    // Substorm pulse decays smoothly under stepping.
    let p_before = sim.state().substorm_pulse;
    sim.step(Seconds(2.0));
    assert!(sim.state().substorm_pulse < p_before);
}
