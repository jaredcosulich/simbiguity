//! Unit tests covering every public function, validation branch, boundary
//! condition, Rankine earth-pressure regime, HLL flux symmetry, powder cloud
//! optical density, and error Display formatting in `simbiguity-avalanche`.

use simbiguity_avalanche::{
    apply_voellmy_friction, compute_bed_geometry, hll_flux_1d, impact_pressure_pa, optical_density,
    rankine_earth_pressure, slab_factor_of_safety, voellmy_basal_stress, voellmy_terminal_velocity,
    will_arrest, AvalancheError, AvalancheField, AvalancheInput, Boundary, PowderParams,
    VoellmyParams, DEG_TO_RAD,
};
use simbiguity_core::Simulation;

/// Voellmy rheology formulas handle dry, wet, rocky presets, zero depth,
/// sub-threshold slopes, and exact stick-stop clamping cleanly.
#[test]
fn voellmy_rheology_and_validation() {
    let dry = VoellmyParams::dry_snow();
    let wet = VoellmyParams::wet_snow();
    let rock = VoellmyParams::rocky_debris();
    assert_eq!(VoellmyParams::default(), dry);
    assert!(dry.validate().is_ok());
    assert!(wet.validate().is_ok());
    assert!(rock.validate().is_ok());
    assert!(dry.mu < wet.mu && wet.mu < rock.mu);
    assert!(dry.xi > wet.xi && wet.xi > rock.xi);
    assert!(dry.basal_friction_rad() > 0.0);
    assert!(dry.internal_friction_rad() > 0.0);

    // Basal stress and impact pressure.
    assert_eq!(voellmy_basal_stress(&dry, 0.0, 1.0, 10.0), 0.0);
    let tau = voellmy_basal_stress(&dry, 2.0, 0.8, 15.0);
    assert!(tau > 0.0);
    assert!((impact_pressure_pa(300.0, 20.0) - 60_000.0).abs() < 1e-6);

    // Terminal velocity & arrest criterion.
    assert_eq!(voellmy_terminal_velocity(0.3, 1000.0, 0.0, 0.5), 0.0);
    assert_eq!(
        voellmy_terminal_velocity(0.5, 1000.0, 2.0, 10.0 * DEG_TO_RAD),
        0.0
    );
    assert!(voellmy_terminal_velocity(0.155, 2000.0, 2.6, 38.0 * DEG_TO_RAD) > 40.0);
    assert!(will_arrest(0.3, 10.0 * DEG_TO_RAD));
    assert!(!will_arrest(0.15, 35.0 * DEG_TO_RAD));

    // Slab factor of safety.
    assert!(slab_factor_of_safety(650.0, 280.0, 0.0, 38.0 * DEG_TO_RAD, 26.0).is_infinite());
    let fs_flat = slab_factor_of_safety(650.0, 280.0, 2.0, 5.0 * DEG_TO_RAD, 26.0);
    let fs_steep = slab_factor_of_safety(650.0, 280.0, 3.0, 42.0 * DEG_TO_RAD, 26.0);
    assert!(fs_flat > 2.0 && fs_steep < 1.0);

    // Stick-stop friction clamps weak momentum to exact zero and damps fast flow.
    assert_eq!(
        apply_voellmy_friction(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.3, 1000.0, 0.1),
        (0.0, 0.0)
    );
    assert_eq!(
        apply_voellmy_friction(0.05, 0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 1000.0, 0.1),
        (0.0, 0.0)
    );
    let (qx_fast, qz_fast) =
        apply_voellmy_friction(40.0, 0.0, 2.0, 0.0, 0.0, 1.0, 0.2, 1000.0, 0.1);
    assert!(qx_fast > 0.0 && qx_fast < 40.0 && qz_fast == 0.0);

    // Validation catches every invalid field.
    type ParamMutator = fn(&mut VoellmyParams);
    let cases: [(&str, ParamMutator); 9] = [
        ("mu", |p| p.mu = -0.1),
        ("xi", |p| p.xi = 0.0),
        ("density", |p| p.density = f64::NAN),
        ("internal_friction_deg", |p| p.internal_friction_deg = 75.0),
        ("entrainment_rate", |p| p.entrainment_rate = -1.0),
        ("entrainment_threshold_speed", |p| {
            p.entrainment_threshold_speed = -0.5
        }),
        ("powder_entrainment", |p| p.powder_entrainment = -0.2),
        ("weak_layer_cohesion_pa", |p| {
            p.weak_layer_cohesion_pa = -10.0
        }),
        ("weak_layer_friction_deg", |p| {
            p.weak_layer_friction_deg = 90.0
        }),
    ];
    for (expected_name, mutate) in cases {
        let mut p = dry;
        mutate(&mut p);
        let err = p.validate().expect_err("expected validation failure");
        assert!(format!("{err}").contains(expected_name));
    }
}

/// Rankine earth pressure satisfies `K_act <= 1 <= K_pass` and equals `1.0` in
/// the inviscid limit `phi == 0`; HLL flux handles dry, supersonic, and static states.
#[test]
fn rankine_bed_geometry_and_hll_flux() {
    let phi = 35.0 * DEG_TO_RAD;
    let delta = 20.0 * DEG_TO_RAD;
    assert_eq!(rankine_earth_pressure(0.0, 0.0, 1.0), 1.0);
    let k_act = rankine_earth_pressure(phi, delta, 5.0);
    let k_pass = rankine_earth_pressure(phi, delta, -5.0);
    assert!(k_act < 1.0 && k_pass > 1.0);

    // Bed geometry on tilted plane.
    let bed = vec![10.0, 5.0, 0.0, 10.0, 5.0, 0.0, 10.0, 5.0, 0.0];
    let geom = compute_bed_geometry(&bed, 3, 3, 5.0);
    assert_eq!(geom.cos_theta.len(), 9);
    // 45° slope -> cos_theta = 1/sqrt(2), gx > 0, gz = 0.
    assert!((geom.cos_theta[4] - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert!(geom.gx[4] > 6.9 && geom.gz[4].abs() < 1e-12);

    // HLL flux edge cases: dry-dry, supercritical right, supercritical left, static balanced.
    assert_eq!(
        hll_flux_1d(0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0),
        (0.0, 0.0, 0.0)
    );
    let (fh_r, fqn_r, _) = hll_flux_1d(1.0, 30.0, 2.0, 1.0, 1.0, 1.0, 30.0, 2.0, 1.0, 1.0);
    assert!((fh_r - 30.0).abs() < 1e-9 && fqn_r > 900.0);
    let (fh_l, _, _) = hll_flux_1d(1.0, -30.0, 0.0, 1.0, 1.0, 1.0, -30.0, 0.0, 1.0, 1.0);
    assert!((fh_l + 30.0).abs() < 1e-9);
    let (fh_eq, fqn_eq, fqt_eq) = hll_flux_1d(2.0, 0.0, 0.0, 1.0, 1.0, 2.0, 0.0, 0.0, 1.0, 1.0);
    assert!(fh_eq.abs() < 1e-12 && fqn_eq > 19.0 && fqt_eq.abs() < 1e-12);
}

/// Powder optical density follows Beer-Lambert `1 - exp(-kappa * rho)` and
/// `AvalancheField` validates inputs, handles `Open` boundaries, `ClearFlow`,
/// `sample_at`, and `AvalancheError` display formatting.
#[test]
fn powder_optics_field_errors_and_inputs() {
    let pp = PowderParams::default();
    assert_eq!(optical_density(0.0, pp.optical_kappa), 0.0);
    assert_eq!(optical_density(1.0, 0.0), 0.0);
    let od1 = optical_density(1.0, 0.72);
    let od2 = optical_density(4.0, 0.72);
    assert!(od1 > 0.5 && od2 > od1 && od2 < 1.0);

    // Construction errors + Display coverage.
    let e_grid =
        AvalancheField::new(1, 4, &[0.0; 4], 5.0, VoellmyParams::default(), 1).unwrap_err();
    assert!(matches!(e_grid, AvalancheError::InvalidGridSize { .. }));
    assert!(format!("{e_grid}").contains("grid size"));

    let e_dx = AvalancheField::new(4, 4, &[0.0; 16], 0.0, VoellmyParams::default(), 1).unwrap_err();
    assert!(matches!(e_dx, AvalancheError::InvalidCellSize(_)));
    assert!(format!("{e_dx}").contains("cell size"));

    let e_len =
        AvalancheField::new(4, 4, &[0.0; 10], 5.0, VoellmyParams::default(), 1).unwrap_err();
    assert!(matches!(e_len, AvalancheError::BufferLengthMismatch { .. }));
    assert!(format!("{e_len}").contains("buffer length"));

    let mut bad_bed = vec![0.0; 16];
    bad_bed[3] = f64::INFINITY;
    let e_bed = AvalancheField::new(4, 4, &bad_bed, 5.0, VoellmyParams::default(), 1).unwrap_err();
    assert!(format!("{e_bed}").contains("bed"));

    // Valid field exercises setters, try_step, Open outflow, sample_at, ClearFlow.
    let mut bed = vec![0.0; 64];
    for iz in 0..8 {
        for ix in 0..8 {
            bed[iz * 8 + ix] = 100.0 - (ix as f64) * 6.0;
        }
    }
    let mut field = AvalancheField::new(8, 8, &bed, 10.0, VoellmyParams::dry_snow(), 7).unwrap();
    assert!(field.set_depth(&[0.0; 5]).is_err());
    assert!(field.set_depth(&[-1.0; 64]).is_err());
    assert!(field.set_snowpack(&[0.0; 5]).is_err());
    assert!(field.set_snowpack(&[-1.0; 64]).is_err());
    assert!(field.set_uniform_velocity(f64::NAN, 0.0).is_err());
    let e_dt = field.try_step(-0.1).unwrap_err();
    assert!(matches!(e_dt, AvalancheError::InvalidTimestep(_)));
    assert!(format!("{e_dt}").contains("timestep"));

    field.set_boundary(Boundary::Open);
    field.set_snowpack(&vec![1.0; 64]).unwrap();
    field.apply(AvalancheInput::TriggerCrown {
        x: 25.0,
        z: 40.0,
        radius_m: 18.0,
    });
    assert!(field.state().total_volume_m3 > 0.0);
    field.apply(AvalancheInput::SetParams(VoellmyParams::wet_snow()));
    field.try_step(0.2).unwrap();

    let s = field.sample_at(25.0, 40.0);
    assert!(s.bed_m > 50.0 && s.slope_deg > 20.0);

    field.apply(AvalancheInput::ClearFlow);
    assert_eq!(field.state().total_volume_m3, 0.0);
    assert_eq!(field.mean_active_speed(), 0.0);
}

/// Public powder-cloud API (`PowderParams::validate`, `set_powder_params`,
/// `set_powder_cloud`, `powder_moments`, `powder_velocity_at`) validates inputs
/// atomically and reports exact moments and bounded cell velocities.
#[test]
fn powder_cloud_public_api_validation_and_queries() {
    let mut field = AvalancheField::new(4, 4, &[0.0; 16], 5.0, VoellmyParams::dry_snow(), 9)
        .expect("valid field");

    // Empty cloud moments and initial zero velocity; out-of-bounds returns None.
    assert_eq!(field.powder_moments(), (0.0, 0.0, 0.0, 0.0, 0.0));
    assert_eq!(field.powder_velocity_at(0, 0), Some((0.0, 0.0)));
    assert_eq!(field.powder_velocity_at(3, 3), Some((0.0, 0.0)));
    assert_eq!(field.powder_velocity_at(4, 0), None);
    assert_eq!(field.powder_velocity_at(0, 4), None);

    // Valid powder params update succeeds; invalid values leave params unchanged.
    let custom = PowderParams {
        settling_rate: 0.0,
        diffusivity_m2_s: 20.0,
        ..PowderParams::default()
    };
    assert!(custom.validate().is_ok());
    field.set_powder_params(custom).expect("valid params");
    assert_eq!(field.state().powder_params, custom);

    let bad_params = PowderParams {
        diffusivity_m2_s: -1.0,
        ..custom
    };
    assert!(field.set_powder_params(bad_params).is_err());
    assert_eq!(field.state().powder_params, custom);

    // Valid cloud initializer writes density and uniform velocity.
    let mut density = vec![0.0; 16];
    density[5] = 2.0; // (ix=1, iz=1) -> (7.5, 7.5)
    density[7] = 2.0; // (ix=3, iz=1) -> (17.5, 7.5)
    field
        .set_powder_cloud(&density, (6.0, -2.0))
        .expect("valid powder cloud");
    assert_eq!(field.powder_velocity_at(1, 1), Some((6.0, -2.0)));
    assert_eq!(field.powder_velocity_at(3, 3), Some((6.0, -2.0)));
    let (mass, cx, cz, vx, vz) = field.powder_moments();
    assert!((mass - 4.0 * 25.0).abs() < 1e-12);
    assert!((cx - 12.5).abs() < 1e-12);
    assert!((cz - 7.5).abs() < 1e-12);
    assert!((vx - 25.0).abs() < 1e-12);
    assert!(vz.abs() < 1e-12);

    // Invalid cloud calls fail atomically without clobbering existing cloud state.
    assert!(field.set_powder_cloud(&[0.0; 5], (1.0, 0.0)).is_err());
    assert!(field.set_powder_cloud(&density, (f64::NAN, 0.0)).is_err());
    assert!(field
        .set_powder_cloud(&density, (0.0, f64::INFINITY))
        .is_err());
    let mut bad_density = density.clone();
    bad_density[10] = -0.1;
    assert!(field.set_powder_cloud(&bad_density, (1.0, 1.0)).is_err());
    assert_eq!(field.powder_velocity_at(1, 1), Some((6.0, -2.0)));
    assert!((field.powder_moments().0 - 100.0).abs() < 1e-12);
}
