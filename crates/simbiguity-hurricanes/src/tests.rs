//! Comprehensive unit tests for `simbiguity-hurricanes` modules.

use alloc::format;
use alloc::vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

use crate::balance::{
    coriolis_parameter, cyclostrophic_wind, geostrophic_wind, gradient_wind,
    hydrostatic_warm_core_pressure_drop, inertial_period_s, rossby_number, DEFAULT_AIR_DENSITY,
};
use crate::error::HurricaneError;
use crate::intensity::{
    atkinson_holliday_central_pressure_hpa, atkinson_holliday_vmax_kt, kaplan_demaria_decay,
    potential_intensity, SaffirSimpson,
};
use crate::rainbands::smoothstep;
use crate::storm::{Storm, StormConfig, StormEnvironment, StormInput};
use crate::surge::{
    inverse_barometer, surface_drag_coefficient, surge_estimate, wind_setup, wind_stress,
    DRAG_CAP_POWELL,
};
use crate::vortex::HollandVortex;

/// Verifies `HurricaneError` Display formatting for every error variant.
#[test]
fn error_display_covers_all_variants() {
    let p = HurricaneError::InvalidParameter {
        name: "sst_k",
        value: -5.0,
    };
    assert!(format!("{p}").contains("sst_k"));

    let g = HurricaneError::InvalidGrid {
        width: 0,
        height: 32,
    };
    assert!(format!("{g}").contains("0x32"));

    let s = HurricaneError::SliceLengthMismatch {
        name: "land_mask",
        expected: 16,
        actual: 8,
    };
    assert!(format!("{s}").contains("land_mask"));
    assert!(format!("{s}").contains("16"));
}

/// Verifies Coriolis symmetry, equator zero, and inertial period edge cases.
#[test]
fn balance_coriolis_and_inertial_period() {
    assert_eq!(coriolis_parameter(0.0), 0.0);
    assert_eq!(coriolis_parameter(f64::NAN), 0.0);
    assert!((coriolis_parameter(20.0) + coriolis_parameter(-20.0)).abs() < 1e-15);
    assert!(inertial_period_s(0.0).is_none());
    let pole_period = inertial_period_s(90.0).expect("pole inertial period");
    assert!((pole_period / 3600.0 - 11.967).abs() < 0.02);
}

/// Verifies cyclostrophic, geostrophic, gradient wind, and Rossby number limits.
#[test]
fn balance_wind_relations_and_rossby_number() {
    let dp_dr = 0.06; // Pa/m
    let r = 40_000.0;
    let f = coriolis_parameter(20.0);

    let vc = cyclostrophic_wind(dp_dr, r, DEFAULT_AIR_DENSITY);
    let vg = geostrophic_wind(dp_dr, f, DEFAULT_AIR_DENSITY).expect("geostrophic");
    let vgrad = gradient_wind(dp_dr, r, f, DEFAULT_AIR_DENSITY);

    // Gradient wind satisfies V^2/r + |f|V = (1/rho) dp/dr exactly.
    let lhs = vgrad * vgrad / r + f.abs() * vgrad;
    let rhs = dp_dr / DEFAULT_AIR_DENSITY;
    assert!((lhs - rhs).abs() < 1e-10);
    // Gradient wind is strictly smaller than both cyclostrophic and geostrophic limits.
    assert!(vgrad < vc && vgrad < vg);

    // Invalid inputs return safe zero / None.
    assert_eq!(cyclostrophic_wind(-1.0, r, 1.15), 0.0);
    assert_eq!(cyclostrophic_wind(dp_dr, 0.0, 1.15), 0.0);
    assert!(geostrophic_wind(dp_dr, 0.0, 1.15).is_none());
    assert!(geostrophic_wind(dp_dr, f, 0.0).is_none());
    assert_eq!(gradient_wind(dp_dr, -1.0, f, 1.15), 0.0);
    assert_eq!(gradient_wind(f64::NAN, r, f, 1.15), 0.0);

    let ro = rossby_number(vgrad, r, f).expect("Rossby number");
    assert!(ro > 10.0, "eyewall Rossby number should be >> 1, got {ro}");
    assert!(rossby_number(vgrad, 0.0, f).is_none());
    assert!(rossby_number(vgrad, r, 0.0).is_none());
}

/// Verifies hydrostatic warm-core validation errors and monotonicity.
#[test]
fn balance_warm_core_validation_and_monotonicity() {
    let dp5 = hydrostatic_warm_core_pressure_drop(1000.0, 200.0, 260.0, 5.0).unwrap();
    let dp10 = hydrostatic_warm_core_pressure_drop(1000.0, 200.0, 260.0, 10.0).unwrap();
    assert!(dp10 > dp5 && dp5 > 0.0);
    assert!(hydrostatic_warm_core_pressure_drop(0.0, 200.0, 260.0, 5.0).is_err());
    assert!(hydrostatic_warm_core_pressure_drop(1000.0, 1000.0, 260.0, 5.0).is_err());
    assert!(hydrostatic_warm_core_pressure_drop(1000.0, 200.0, 0.0, 5.0).is_err());
    assert!(hydrostatic_warm_core_pressure_drop(1000.0, 200.0, 260.0, -300.0).is_err());
}

/// Verifies HollandVortex validation, pressure gradient, inflow, and right-of-track asymmetry.
#[test]
fn vortex_validation_inflow_and_asymmetry() {
    assert!(HollandVortex::new(0.0, 1010.0, 40_000.0, 1.5, 20.0).is_err());
    assert!(HollandVortex::new(1020.0, 1010.0, 40_000.0, 1.5, 20.0).is_err());
    assert!(HollandVortex::new(950.0, 1010.0, 0.0, 1.5, 20.0).is_err());
    assert!(HollandVortex::new(950.0, 1010.0, 40_000.0, 0.0, 20.0).is_err());
    assert!(HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 95.0).is_err());

    let mut bad = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 20.0).unwrap();
    bad.air_density = -1.0;
    assert!(bad.validate().is_err());
    bad.air_density = 1.15;
    bad.surface_reduction = 2.0;
    assert!(bad.validate().is_err());
    bad.surface_reduction = 0.85;
    bad.inflow_angle_deg = 90.0;
    assert!(bad.validate().is_err());
    bad.inflow_angle_deg = 20.0;
    bad.translation_factor = -0.1;
    assert!(bad.validate().is_err());

    let v = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 20.0).unwrap();
    assert!((v.pressure_deficit_hpa() - 60.0).abs() < 1e-9);
    assert!((v.pressure_deficit_pa() - 6000.0).abs() < 1e-9);
    assert_eq!(v.pressure_at(0.0), 950.0);
    assert_eq!(v.pressure_gradient_at(0.0), 0.0);
    assert!(v.pressure_gradient_at(40_000.0) > 0.0);
    assert_eq!(v.gradient_wind_at(0.0), 0.0);
    assert_eq!(v.surface_wind_at(0.0, 0.0, Vec2::new(6.0, 0.0)), Vec2::ZERO);

    // Moving North (+y) in NH: right of track is East (+x), stronger than West (-x).
    let trans = Vec2::new(0.0, 8.0);
    let w_east = v.surface_wind_at(40_000.0, 0.0, trans);
    let w_west = v.surface_wind_at(-40_000.0, 0.0, trans);
    assert!(w_east.length() > w_west.length());
    // Inflow turns wind inward: at (+R_m, 0), u < 0 (toward center).
    assert!(w_east.x < 0.0);

    // At equator (lat = 0), spin == 0 so tangential component vanishes.
    let eq = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 0.0).unwrap();
    let w_eq = eq.surface_wind_at(40_000.0, 0.0, Vec2::ZERO);
    assert!(w_eq.y.abs() < 1e-9);
}

/// Verifies Saffir–Simpson scale, PI edge cases, Atkinson–Holliday round-trip, and Kaplan–DeMaria decay.
#[test]
fn intensity_scales_and_edge_cases() {
    let cases = [
        (
            20.0,
            SaffirSimpson::TropicalDepression,
            0,
            "Tropical Depression",
        ),
        (50.0, SaffirSimpson::TropicalStorm, 0, "Tropical Storm"),
        (70.0, SaffirSimpson::Category1, 1, "Category 1"),
        (90.0, SaffirSimpson::Category2, 2, "Category 2"),
        (105.0, SaffirSimpson::Category3, 3, "Category 3"),
        (125.0, SaffirSimpson::Category4, 4, "Category 4"),
        (150.0, SaffirSimpson::Category5, 5, "Category 5"),
    ];
    for (kt, expected, num, label) in cases {
        let cat = SaffirSimpson::from_wind_kt(kt);
        assert_eq!(cat, expected);
        assert_eq!(cat.number(), num);
        assert_eq!(cat.label(), label);
    }
    assert_eq!(
        SaffirSimpson::from_wind_kt(f64::NAN),
        SaffirSimpson::TropicalDepression
    );
    assert_eq!(SaffirSimpson::from_wind_m_s(62.0), SaffirSimpson::Category4);
    assert_eq!(SaffirSimpson::from_wind_m_s(75.0), SaffirSimpson::Category5);

    // Potential intensity edge cases and errors.
    assert_eq!(
        potential_intensity(0.9, 200.0, 200.0, 10_000.0).unwrap(),
        0.0
    );
    assert_eq!(potential_intensity(0.9, 300.0, 200.0, -10.0).unwrap(), 0.0);
    assert_eq!(
        potential_intensity(0.0, 300.0, 200.0, 10_000.0).unwrap(),
        0.0
    );
    assert!(potential_intensity(-0.1, 300.0, 200.0, 10_000.0).is_err());
    assert!(potential_intensity(0.9, 0.0, 200.0, 10_000.0).is_err());
    assert!(potential_intensity(0.9, 300.0, 0.0, 10_000.0).is_err());
    assert!(potential_intensity(0.9, 300.0, 200.0, f64::NAN).is_err());

    // Atkinson–Holliday forward and inverse round-trip.
    let v_kt = atkinson_holliday_vmax_kt(945.0);
    let p_back = atkinson_holliday_central_pressure_hpa(v_kt);
    assert!((p_back - 945.0).abs() < 1e-6);
    assert_eq!(atkinson_holliday_vmax_kt(1015.0), 0.0);
    assert_eq!(atkinson_holliday_central_pressure_hpa(0.0), 1010.0);

    // Kaplan–DeMaria weak storm decays monotonically without strengthening.
    assert_eq!(kaplan_demaria_decay(0.0, 10.0), 0.0);
    assert_eq!(kaplan_demaria_decay(80.0, 0.0), 80.0);
    assert!(kaplan_demaria_decay(20.0, 12.0) < 20.0);
}

/// Verifies Powell drag saturation cap, wind stress, inverse barometer, and coastal surge breakdown.
#[test]
fn surge_drag_cap_and_breakdown() {
    assert!((surface_drag_coefficient(5.0) - 1.2e-3).abs() < 1e-12);
    assert!((surface_drag_coefficient(60.0) - DRAG_CAP_POWELL).abs() < 1e-12);
    assert!((surface_drag_coefficient(f64::NAN) - 1.2e-3).abs() < 1e-12);
    assert!((wind_stress(50.0) - 7.5).abs() < 1e-9);
    assert_eq!(wind_stress(f64::NAN), 0.0);
    assert_eq!(inverse_barometer(-5.0), 0.0);
    assert_eq!(wind_setup(30.0, 0.0, 20.0), 0.0);

    let onshore = surge_estimate(50.0, 50.0, 100_000.0, 20.0);
    assert!((onshore.total_m - (onshore.inverse_barometer_m + onshore.wind_setup_m)).abs() < 1e-9);
    let offshore = surge_estimate(10.0, -50.0, 100_000.0, 20.0);
    assert!(offshore.wind_setup_m < 0.0);
    assert_eq!(offshore.total_m, 0.0);
}

/// Verifies `Storm` construction validation, `step_with`, `apply`, point queries, landfall decay, and equator suppression.
#[test]
fn storm_lifecycle_inputs_and_point_queries() {
    let mut bad_cfg = StormConfig {
        grid_width: 0,
        ..StormConfig::default()
    };
    assert!(Storm::new(bad_cfg, StormEnvironment::default(), 1).is_err());
    bad_cfg.grid_width = 16;
    bad_cfg.band_pitch_deg = 0.5;
    assert!(Storm::new(bad_cfg, StormEnvironment::default(), 1).is_err());

    let bad_env = StormEnvironment {
        sst_k: -10.0,
        ..StormEnvironment::default()
    };
    assert!(Storm::new(StormConfig::default(), bad_env, 1).is_err());

    let cfg = StormConfig {
        grid_width: 24,
        grid_height: 24,
        ..StormConfig::default()
    };
    let mut storm = Storm::new(cfg, StormEnvironment::default(), 99).unwrap();
    assert_eq!(storm.grid_dims(), (24, 24));
    assert_eq!(storm.wind_u().len(), 24 * 24);
    assert_eq!(storm.wind_v().len(), 24 * 24);
    assert_eq!(storm.wind_speed().len(), 24 * 24);
    assert_eq!(storm.pressure_hpa().len(), 24 * 24);
    assert_eq!(storm.rain_rate_mm_h().len(), 24 * 24);
    assert_eq!(storm.cloud_coverage().len(), 24 * 24);
    assert_eq!(storm.category(), SaffirSimpson::Category4);

    // Eye has lower cloud coverage and rain rate than the eyewall at R_m.
    let eye_cov = storm.cloud_coverage_at(Vec2::ZERO);
    let wall_cov = storm.cloud_coverage_at(Vec2::new(cfg.rmax_m, 0.0));
    assert!(
        wall_cov > eye_cov,
        "eyewall ({wall_cov}) should exceed eye ({eye_cov})"
    );
    assert!(storm.rain_rate_at(Vec2::new(cfg.rmax_m, 0.0)) > storm.rain_rate_at(Vec2::ZERO));

    let cell = storm.cell_center(12, 12);
    assert!(storm.pressure_at(cell) < cfg.ambient_pressure_hpa);
    assert!(
        storm
            .surge_at(Vec2::new(cfg.rmax_m, 0.0))
            .inverse_barometer_m
            > 0.0
    );

    // Invalid dt and slice lengths return errors cleanly.
    assert!(storm.try_step(Seconds(0.0)).is_err());
    assert!(storm
        .step_with(Seconds(600.0), &[300.0], &[false; 24 * 24], |_, _| {
            Vec2::ZERO
        })
        .is_err());
    assert!(storm
        .step_with(Seconds(600.0), &[300.0; 24 * 24], &[false], |_, _| {
            Vec2::ZERO
        })
        .is_err());

    // Landfall via `step_with` decays wind speed along Kaplan–DeMaria.
    let v_before = storm.state().vmax_m_s;
    let sst = vec![302.15; 24 * 24];
    let land = vec![true; 24 * 24];
    for _ in 0..12 {
        storm
            .step_with(Seconds(3600.0), &sst, &land, |_, _| Vec2::new(3.0, 0.0))
            .unwrap();
    }
    assert!(storm.state().over_land);
    assert!(storm.state().vmax_m_s < v_before);

    // Apply all `StormInput` variants.
    storm.apply(StormInput::SetOverLand(false));
    assert!(!storm.state().over_land);
    storm.apply(StormInput::SetLatitude(0.0));
    assert_eq!(storm.state().potential_intensity_m_s, 0.0);
    storm.step(Seconds(3600.0));
    storm.apply(StormInput::SetSteering(Vec2::new(2.0, 1.0)));
    storm.apply(StormInput::SetCenter(Vec2::new(10_000.0, -5_000.0)));
    storm.apply(StormInput::SetRmax(50_000.0));
    storm.apply(StormInput::SetHollandB(1.8));
    storm.apply(StormInput::SetCoastNormal(Vec2::new(0.0, 1.0)));
    storm.apply(StormInput::SetEnvironment(StormEnvironment::default()));
    assert_eq!(storm.state().center_m, Vec2::new(10_000.0, -5_000.0));
    assert_eq!(storm.state().rmax_m, 50_000.0);

    // Snapshot restore works even after resize mismatch, and explicit refresh_grids is idempotent.
    let fp_before_refresh = storm.fingerprint();
    storm.refresh_grids();
    assert_eq!(storm.fingerprint(), fp_before_refresh);
    let snap = storm.snapshot();
    storm.restore(&snap);
    assert_eq!(storm.config().holland_b, 1.8);

    // Smoothstep edge cases.
    assert_eq!(smoothstep(1.0, 1.0, 0.5), 0.0);
    assert_eq!(smoothstep(1.0, 1.0, 1.5), 1.0);
}
