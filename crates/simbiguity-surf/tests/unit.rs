//! Comprehensive unit tests covering every public function, type, error path,
//! trait implementation, and determinism invariant of `simbiguity-surf`.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_surf::{
    angular_frequency, angular_frequency_from_period, battjes_janssen_dissipation,
    battjes_janssen_fraction, breaking_onset_planar, classify_breaker, curl_profile,
    deep_phase_speed, deep_wavelength, deep_wavenumber, group_ratio_n, group_velocity,
    iribarren_from_period, iribarren_number, mccowan_max_height, phase_speed, planar_beach,
    radiation_stress, refract_angle, refraction_coefficient, sandbar_rip_beach,
    shoaling_coefficient, wave_energy_density, wave_setdown, wavelength, wavenumber, BreakerType,
    RadiationStress, SurfError, SurfInput, SurfParams, SurfZone, DEFAULT_BJ_ALPHA, GRAVITY,
    MCCOWAN_GAMMA, SEAWATER_DENSITY,
};

/// Verifies all dispersion helpers (angular frequency, wavelength, phase/group
/// velocities, shoaling, and Snell refraction) across typical and invalid inputs.
#[test]
fn dispersion_functions_and_edge_cases() {
    let omega = angular_frequency_from_period(10.0);
    assert!((omega - 2.0 * core::f64::consts::PI / 10.0).abs() < 1e-12);
    assert_eq!(angular_frequency_from_period(0.0), 0.0);
    assert_eq!(angular_frequency_from_period(f64::NAN), 0.0);

    let l0 = deep_wavelength(10.0);
    assert!((l0 - GRAVITY * 100.0 / (2.0 * core::f64::consts::PI)).abs() < 1e-10);
    assert_eq!(deep_wavelength(-1.0), 0.0);

    let k0 = deep_wavenumber(omega);
    assert!((k0 - omega * omega / GRAVITY).abs() < 1e-12);
    assert_eq!(deep_wavenumber(0.0), 0.0);

    let k = wavenumber(omega, 4.0);
    let omega_back = angular_frequency(k, 4.0);
    assert!((omega_back - omega).abs() < 1e-12);
    assert_eq!(angular_frequency(0.0, 4.0), 0.0);
    assert_eq!(wavenumber(omega, 0.0), 0.0);

    let l_local = wavelength(10.0, 4.0);
    assert!(l_local > 0.0 && l_local < l0);
    assert_eq!(wavelength(0.0, 4.0), 0.0);

    let c0 = deep_phase_speed(omega);
    let c = phase_speed(omega, 4.0);
    assert!(c > 0.0 && c < c0);
    assert_eq!(deep_phase_speed(0.0), 0.0);
    assert_eq!(phase_speed(0.0, 4.0), 0.0);

    let n_deep = group_ratio_n(k0, 1000.0);
    let n_shallow = group_ratio_n(1e-6, 0.1);
    assert!((n_deep - 0.5).abs() < 1e-12);
    assert!((n_shallow - 1.0).abs() < 1e-9);

    let cg = group_velocity(omega, 4.0);
    assert!(cg > 0.0 && cg <= c);
    assert_eq!(group_velocity(0.0, 4.0), 0.0);

    let ks_shallow = shoaling_coefficient(omega, 1.5);
    assert!(ks_shallow > 1.0);
    assert_eq!(shoaling_coefficient(0.0, 1.5), 1.0);

    let theta0 = 30.0_f64.to_radians();
    let theta = refract_angle(theta0, c0, c);
    assert!(theta > 0.0 && theta < theta0);
    assert_eq!(refract_angle(theta0, 0.0, c), 0.0);

    let kr = refraction_coefficient(theta0, theta);
    assert!(kr > 0.0 && kr <= 1.0);
}

/// Verifies Iribarren classification, McCowan depth limit, planar breaking
/// onset, Battjes-Janssen dissipation, and plunging curl profile invariants.
#[test]
fn breaking_and_dissipation_invariants() {
    assert_eq!(BreakerType::Spilling.label(), "Spilling");
    assert_eq!(BreakerType::Plunging.label(), "Plunging");
    assert_eq!(BreakerType::Surging.label(), "Surging");
    assert_eq!(BreakerType::Spilling.code(), 0);
    assert_eq!(BreakerType::Plunging.code(), 1);
    assert_eq!(BreakerType::Surging.code(), 2);

    assert_eq!(iribarren_number(0.0, 1.0, 100.0), 0.0);
    assert_eq!(iribarren_from_period(0.1, 0.0, 10.0), 0.0);
    assert_eq!(classify_breaker(0.49), BreakerType::Spilling);
    assert_eq!(classify_breaker(0.50), BreakerType::Plunging);
    assert_eq!(classify_breaker(3.30), BreakerType::Plunging);
    assert_eq!(classify_breaker(3.31), BreakerType::Surging);

    assert!((mccowan_max_height(2.0, MCCOWAN_GAMMA) - 1.56).abs() < 1e-12);
    assert_eq!(mccowan_max_height(-1.0, MCCOWAN_GAMMA), 0.0);

    let (hb, hh) = breaking_onset_planar(1.2, 9.0, 0.2, MCCOWAN_GAMMA);
    assert!(hb > 0.0 && (hh / hb - MCCOWAN_GAMMA).abs() < 1e-9);
    assert_eq!(
        breaking_onset_planar(0.0, 9.0, 0.0, MCCOWAN_GAMMA),
        (0.0, 0.0)
    );

    let e = wave_energy_density(2.0);
    assert!((e - 0.5 * SEAWATER_DENSITY * GRAVITY).abs() < 1e-6);
    assert_eq!(wave_energy_density(-1.0), 0.0);

    assert_eq!(battjes_janssen_fraction(0.0, 1.0), 0.0);
    assert_eq!(battjes_janssen_fraction(1.2, 1.0), 1.0);
    let qb_small = battjes_janssen_fraction(0.2, 1.0);
    let qb_mid = battjes_janssen_fraction(0.7, 1.0);
    assert!(qb_small > 0.0 && qb_small < qb_mid && qb_mid < 1.0);

    let diss = battjes_janssen_dissipation(0.1, 0.8, 1.0, DEFAULT_BJ_ALPHA);
    assert!(diss > 0.0);
    assert_eq!(battjes_janssen_dissipation(0.0, 0.8, 1.0, 1.0), 0.0);

    let (_, curl_spill) = curl_profile(0.25, 0.9);
    let (skew_plunge, curl_plunge) = curl_profile(1.2, 0.9);
    let (_, curl_surge) = curl_profile(4.2, 0.9);
    assert!(skew_plunge > 0.5);
    assert!(curl_plunge > curl_spill && curl_plunge > curl_surge);
}

/// Verifies Longuet-Higgins & Stewart radiation stress components, offshore
/// wave setdown, and planar vs sandbar-rip bathymetry geometry.
#[test]
fn radiation_stress_setdown_and_bathymetry() {
    let zero = radiation_stress(0.0, 0.7, 0.3);
    assert_eq!(
        zero,
        RadiationStress {
            sxx: 0.0,
            sxy: 0.0,
            syy: 0.0
        }
    );

    // Normal incidence (theta = 0): Sxy = 0, Sxx = E * (2n - 0.5), Syy = E * (n - 0.5)
    let rs0 = radiation_stress(1000.0, 0.8, 0.0);
    assert!((rs0.sxx - 1100.0).abs() < 1e-9);
    assert!(rs0.sxy.abs() < 1e-12);
    assert!((rs0.syy - 300.0).abs() < 1e-9);

    // Oblique incidence generates non-zero shear radiation stress Sxy
    let rs_ob = radiation_stress(1000.0, 0.8, 0.4);
    assert!(rs_ob.sxy > 0.0);

    // Setdown is negative in finite depth and vanishes for invalid inputs
    let eta_bar = wave_setdown(0.1, 1.5, 5.0);
    assert!(eta_bar < 0.0);
    assert_eq!(wave_setdown(0.0, 1.5, 5.0), 0.0);
    assert_eq!(wave_setdown(1.0, 1.5, 50.0), 0.0);

    // Planar and sandbar bathymetries have expected shape
    let p_bed = planar_beach(16, 12, 1.0, 0.08, 0.75);
    assert_eq!(p_bed.len(), 192);
    assert!(p_bed[0] < 0.0 && p_bed[15] > 0.0);

    let r_bed = sandbar_rip_beach(40, 32, 1.0, 0.06, 1.4, 4.0);
    let bar_ix = (40.0 * 0.42) as usize;
    let center_iz = 16;
    let shoulder_iz = 2;
    assert!(
        r_bed[center_iz * 40 + bar_ix] < r_bed[shoulder_iz * 40 + bar_ix],
        "rip channel must be deeper than flanking sandbar shoulders"
    );
}

/// Verifies SurfZone parameter validation, error formatting, interactive inputs,
/// point queries, slice accessors, snapshot restore, and bit-exact determinism.
#[test]
fn surf_zone_validation_inputs_queries_snapshot_and_determinism() {
    // Error handling paths
    let bad_dims = SurfParams {
        width: 2,
        ..SurfParams::default()
    };
    assert!(matches!(
        SurfZone::planar(bad_dims),
        Err(SurfError::InvalidDimensions { .. })
    ));

    let bad_h0 = SurfParams {
        offshore_height: -1.0,
        ..SurfParams::default()
    };
    assert!(matches!(
        SurfZone::planar(bad_h0),
        Err(SurfError::InvalidParameter {
            name: "offshore_height",
            ..
        })
    ));

    let valid = SurfParams {
        width: 32,
        height: 24,
        cell_size: 1.5,
        offshore_height: 1.4,
        wave_period: 8.5,
        offshore_angle_rad: 0.4,
        beach_slope: 0.07,
        ..SurfParams::default()
    };
    let err_len = SurfZone::new(valid, vec![-1.0; 10]);
    assert!(matches!(
        err_len,
        Err(SurfError::SliceLengthMismatch { .. })
    ));

    let mut bad_bed = planar_beach(32, 24, 1.5, 0.07, 0.78);
    bad_bed[5] = f64::NAN;
    let err_nan = SurfZone::new(valid, bad_bed);
    assert!(matches!(
        err_nan,
        Err(SurfError::InvalidCellValue { index: 5, .. })
    ));
    let msg = format!("{}", err_nan.unwrap_err());
    assert!(msg.contains("index 5"));

    // Determinism & Snapshot round-trip
    let mut a = SurfZone::planar(valid).expect("sim a");
    let mut b = SurfZone::planar(valid).expect("sim b");
    for _ in 0..60 {
        a.step(Seconds(0.15));
        b.step(Seconds(0.15));
    }
    assert_eq!(a.surface_elevation(), b.surface_elevation());
    assert_eq!(a.vel_x(), b.vel_x());
    assert_eq!(a.vel_z(), b.vel_z());
    assert!(a.state().max_longshore_speed > 0.05);
    assert!(a.state().max_setup > 0.0);

    let snap = a.snapshot();
    a.inject_dye(20.0, 18.0, 3.0, 1.2);
    assert!(a.dye_at(20.0, 18.0) > 0.5);
    a.apply(SurfInput::ClearDye);
    assert_eq!(a.dye_at(20.0, 18.0), 0.0);

    a.apply(SurfInput::InjectDye {
        x_m: 18.0,
        z_m: 14.0,
        radius_m: 3.0,
        amount: 1.0,
    });
    assert!(a.dye_at(18.0, 14.0) > 0.4);
    a.apply(SurfInput::ClearDye);

    a.set_swell(2.0, 11.0, 0.0).expect("valid swell update");
    assert!((a.params().offshore_height - 2.0).abs() < 1e-12);
    assert!(a.set_swell(-0.5, 11.0, 0.0).is_err());
    a.recompute_wave_field();
    a.apply(SurfInput::SetSwell {
        offshore_height: 1.8,
        wave_period: 10.0,
        offshore_angle_rad: 0.1,
    });
    assert!((a.params().offshore_height - 1.8).abs() < 1e-12);
    a.step(Seconds(0.2));

    // Restore snapshot brings state back identically
    a.restore(&snap);
    assert_eq!(a.surface_elevation(), b.surface_elevation());
    assert_eq!(a.foam(), b.foam());
    assert_eq!(a.wetness(), b.wetness());

    // Query and slice accessors are consistent and finite
    assert_eq!(a.bed().len(), 32 * 24);
    assert_eq!(a.wave_height().len(), 32 * 24);
    assert_eq!(a.setup().len(), 32 * 24);
    assert_eq!(a.phase().len(), 32 * 24);
    assert_eq!(a.breaker_intensity().len(), 32 * 24);
    assert_eq!(a.curl_amount().len(), 32 * 24);
    assert_eq!(a.dye().len(), 32 * 24);
    assert!(a.elevation_at(15.0, 12.0).is_finite());
    assert!(a.breaker_intensity_at(25.0, 12.0).is_finite());
    assert!(a.foam_at(25.0, 12.0).is_finite());
    assert!(a.wetness_at(38.0, 12.0).is_finite());
    assert!(a.bed_at(10.0, 12.0) < 0.0);

    // Bathymetry mutation rejects bad lengths/slopes and accepts valid beds
    assert!(a.set_bathymetry(0.08, vec![0.0; 5]).is_err());
    assert!(a
        .set_bathymetry(-0.1, planar_beach(32, 24, 1.5, 0.08, 0.78))
        .is_err());
    assert!(a
        .set_bathymetry(0.09, planar_beach(32, 24, 1.5, 0.09, 0.78))
        .is_ok());
}
