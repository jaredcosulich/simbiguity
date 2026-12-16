//! Physical acceptance and unit test suite for `simbiguity-wildfire`.

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;
use simbiguity_wildfire::{
    fireline_intensity, fireline_intensity_from_heat_per_area, flame_length, head_to_back_ratio,
    length_to_breadth_ratio, spread_rate, spread_rate_2d, CellBurnState, FireEllipse, FuelModel,
    FuelMoisture, TerrainGrid, Wildfire, WildfireError, WildfireInput, ANDERSON_13,
    NON_BURNABLE_FUEL, SCOTT_BURGAN_40,
};

/// Acceptance Value 1: Byram fireline intensity I = H * w * R = 900 kW/m (±1e-9).
#[test]
fn byram_fireline_intensity() {
    let intensity = fireline_intensity(18_000.0, 0.5, 0.1).expect("valid inputs");
    assert!(
        (intensity - 900.0).abs() <= 1e-9,
        "expected 900 kW/m, got {intensity}"
    );
    let from_ha = fireline_intensity_from_heat_per_area(9_000.0, 0.1).expect("valid H_A");
    assert!((from_ha - 900.0).abs() <= 1e-9);
    assert!(fireline_intensity(-1.0, 0.5, 0.1).is_err());
    assert!(fireline_intensity(f64::NAN, 0.5, 0.1).is_err());
}

/// Acceptance Value 2: Byram flame length L = 0.0775 * 900^0.46 = 1.771 m (±0.005).
#[test]
fn byram_flame_length() {
    let intensity = fireline_intensity(18_000.0, 0.5, 0.1).expect("valid intensity");
    let fl = simbiguity_wildfire::byram::flame_length(intensity).expect("valid intensity");
    assert!(
        (fl - 1.771).abs() <= 0.005,
        "expected 1.771 ± 0.005 m, got {fl}"
    );
    assert_eq!(flame_length(0.0).expect("zero"), 0.0);
    assert!(flame_length(-5.0).is_err());
}

/// Acceptance Value 3: No-wind flat fire expands isotropically as a circle (LB = 1.0 ± 0.05).
#[test]
fn no_wind_flat_fire_is_circular() {
    assert!((length_to_breadth_ratio(0.0) - 1.0).abs() <= 1e-12);
    assert!((head_to_back_ratio(1.0) - 1.0).abs() <= 1e-12);

    let grid = TerrainGrid::flat(65, 65, 4.0).expect("flat grid");
    let mut fire = Wildfire::uniform(grid, 1, 0xC1AC_0001).expect("wildfire");
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06).expect("moisture");
    fire.ignite_cell(32, 32).expect("ignite");

    for _ in 0..300 {
        fire.step(Seconds(5.0));
    }
    let lb = fire.measure_aspect_ratio();
    assert!(
        (lb - 1.0).abs() <= 0.05,
        "no-wind flat fire should be circular (1.0 ± 0.05), got LB = {lb}"
    );
    assert!(fire.state().affected_area_m2 > 2_000.0);
}

/// Acceptance Value 4: Spread rate drops to exact 0 at or above dead moisture of extinction M_x.
#[test]
fn fire_stops_at_moisture_of_extinction() {
    for model in ANDERSON_13.iter().chain(SCOTT_BURGAN_40.iter()) {
        let at_mx = spread_rate(
            model,
            FuelMoisture::uniform_dead(model.moisture_of_extinction, 1.2, 1.2),
            5.0,
            0.3,
        )
        .expect("spread at M_x");
        assert_eq!(
            at_mx.spread_rate_m_s, 0.0,
            "model {} must have exact 0 spread at M_x={}",
            model.name, model.moisture_of_extinction
        );

        let above_mx = spread_rate(
            model,
            FuelMoisture::uniform_dead(model.moisture_of_extinction + 0.05, 1.2, 1.2),
            5.0,
            0.3,
        )
        .expect("spread above M_x");
        assert_eq!(above_mx.spread_rate_m_s, 0.0);
    }

    // Ignition on wet fuel fails to sustain spread.
    let grid = TerrainGrid::flat(16, 16, 4.0).expect("grid");
    let mut fire = Wildfire::uniform(grid, 1, 7).expect("fire");
    fire.set_dead_moisture(0.12).expect("at M_x for FM1");
    assert!(!fire.ignite_cell(8, 8).expect("ignite"));
}

/// Acceptance Value 5: Fire runs strictly faster uphill than downhill (uphill / downhill > 1.0).
#[test]
fn fire_runs_faster_uphill() {
    let grid = TerrainGrid::tilted_x(64, 32, 4.0, 0.45).expect("tilted grid");
    let mut fire = Wildfire::uniform(grid, 1, 0x510B_0001).expect("fire");
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06).expect("moisture");
    let start_col = 32usize;
    let start_row = 16usize;
    fire.ignite_cell(start_col, start_row).expect("ignite");

    for _ in 0..240 {
        fire.step(Seconds(2.0));
    }

    let mut max_uphill = 0usize;
    let mut max_downhill = 0usize;
    for (col, row) in fire.burned_cells() {
        if row == start_row {
            if col >= start_col {
                max_uphill = max_uphill.max(col - start_col);
            } else {
                max_downhill = max_downhill.max(start_col - col);
            }
        }
    }
    assert!(
        max_uphill > max_downhill && max_downhill > 0,
        "expected uphill ({max_uphill}) > downhill ({max_downhill}) > 0"
    );
    let ratio = (max_uphill as f64) / (max_downhill as f64);
    assert!(
        ratio > 1.0,
        "uphill/downhill ratio must exceed 1.0, got {ratio}"
    );
}

/// Acceptance Value 6: Anderson Fuel Model 1 spread rate matches published BehavePlus /
/// Anderson (1982) GTR-INT-122 Table 2 value (78 ch/h = 0.435864 m/s at 8% dead moisture,
/// 5 mi/h = 2.2352 m/s midflame wind, 0% slope) within ±5%.
#[test]
fn fuel_model_1_spread_matches_behaveplus() {
    let fm1 = FuelModel::anderson(1).expect("FM1");
    let wind_5mph_m_s = 5.0 * 0.447_04; // 2.2352 m/s
    let moisture = FuelMoisture::uniform_dead(0.08, 0.60, 1.00);
    let res = spread_rate(fm1, moisture, wind_5mph_m_s, 0.0).expect("spread");

    // Anderson (1982) GTR-INT-122 Table 2 & BehavePlus 6 published reference: 78 ch/h.
    let behaveplus_m_s = 78.0 * 0.005_588;
    let ratio = res.spread_rate_m_s / behaveplus_m_s;
    assert!(
        (ratio - 1.0).abs() <= 0.05,
        "FM1 spread {:.4} m/s ({:.1} ch/h) vs BehavePlus {:.4} m/s (78 ch/h), ratio = {:.4}",
        res.spread_rate_m_s,
        res.spread_rate_m_s / 0.005_588,
        behaveplus_m_s,
        ratio
    );
    assert!(res.reaction_intensity_kw_m2 > 100.0);
    assert!(res.residence_time_s > 0.0);
}

/// Verifies steady wind stretches flat grass fire into an elongated Anderson (1983) ellipse.
#[test]
fn wind_elongates_fire_into_anderson_ellipse() {
    let grid = TerrainGrid::flat(72, 48, 4.0).expect("grid");
    let mut fire = Wildfire::uniform(grid, 1, 0xE111_0002).expect("fire");
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06).expect("moisture");
    fire.set_wind(3.5, 0.0).expect("wind");
    fire.ignite_cell(14, 24).expect("ignite");

    for _ in 0..90 {
        fire.step(Seconds(1.0));
    }
    let lb = fire.measure_aspect_ratio();
    assert!(
        lb > 1.8,
        "wind-driven fire should stretch into an ellipse (LB > 1.8), got {lb}"
    );
}

/// Verifies a cleared firebreak holds in light wind while strong wind lofts embers across it.
#[test]
fn firebreak_holds_in_light_wind_and_spots_across_in_strong_wind() {
    // 1. Light wind below spotting threshold: firebreak holds cleanly.
    let grid = TerrainGrid::flat(64, 40, 4.0).expect("grid");
    let mut hold = Wildfire::uniform(grid.clone(), 1, 0xB4EA_0001).expect("hold");
    hold.set_dead_moisture(0.06).expect("moisture");
    hold.set_wind(1.5, 0.0).expect("light wind");
    let cleared = hold
        .cut_firebreak_line(128.0, 0.0, 128.0, 160.0, 6.0)
        .expect("cut firebreak");
    assert!(cleared > 40);
    for r in 14..26 {
        let _ = hold.ignite_cell(16, r).expect("ignite");
    }
    for _ in 0..240 {
        hold.step(Seconds(1.0));
    }
    let breached_hold = hold.burned_cells().iter().any(|&(c, _)| c > 34);
    assert!(
        !breached_hold,
        "firebreak should hold under light 1.5 m/s wind"
    );
    assert_eq!(hold.state().spot_ignitions, 0);

    // 2. Strong wind above spotting threshold: embers jump the break and ignite downwind.
    let mut breach = Wildfire::uniform(grid, 1, 0xB4EA_0002).expect("breach");
    breach.set_dead_moisture(0.06).expect("moisture");
    breach.set_wind(6.0, 0.0).expect("strong wind");
    breach
        .cut_firebreak_line(128.0, 0.0, 128.0, 160.0, 6.0)
        .expect("cut firebreak");
    for r in 10..30 {
        let _ = breach.ignite_cell(14, r).expect("ignite");
    }
    for _ in 0..140 {
        breach.step(Seconds(1.0));
    }
    assert!(
        breach.state().spot_ignitions > 0,
        "strong wind should produce spot ignitions"
    );
    let breached_far = breach.burned_cells().iter().any(|&(c, _)| c > 35);
    assert!(
        breached_far,
        "spot fires should ignite downwind of the firebreak"
    );
}

/// Verifies water drops extinguish active flames, zero heat/smoke outputs, and block spread.
#[test]
fn water_drop_extinguishes_and_blocks_spread() {
    let grid = TerrainGrid::flat(32, 32, 4.0).expect("grid");
    let mut fire = Wildfire::uniform(grid, 1, 42).expect("fire");
    fire.set_spotting_enabled(false);
    fire.ignite(64.0, 64.0).expect("ignite");
    fire.step(Seconds(2.0));
    assert!(fire.state().burning_cells > 0);
    assert!(fire.heat_release_at(64.0, 64.0) > 0.0);
    assert!(fire.smoke_source_at(64.0, 64.0) > 0.0);
    assert!(!fire.front().is_empty());

    let wetted = fire.drop_water(64.0, 64.0, 24.0, 0.40).expect("drop water");
    assert!(wetted > 20);
    assert_eq!(fire.state().burning_cells, 0);
    assert_eq!(fire.heat_release_at(64.0, 64.0), 0.0);
    assert_eq!(fire.smoke_source_at(64.0, 64.0), 0.0);
    let sample = fire.burn_state_at(64.0, 64.0).expect("in bounds");
    assert_eq!(sample.state, CellBurnState::Burned);
    assert!(fire.burn_state_at(-5.0, 0.0).is_none());
}

/// Verifies Snapshot save/restore is bit-exact and Lockstep steps Wildfire via Simulation.
#[test]
fn snapshot_restore_and_lockstep_are_bit_exact() {
    let grid = TerrainGrid::flat(40, 40, 4.0).expect("grid");
    let mut fire = Wildfire::uniform(grid.clone(), 1, 0x5AA9_0001).expect("fire");
    fire.set_wind(4.0, 1.0).expect("wind");
    fire.ignite(40.0, 80.0).expect("ignite");
    for _ in 0..20 {
        fire.step(Seconds(1.0));
    }

    let snap = fire.snapshot();
    for _ in 0..30 {
        fire.step(Seconds(1.0));
    }
    let state_a = fire.state().clone();
    let arrival_a = fire.arrival_times().to_vec();

    fire.restore(&snap);
    for _ in 0..30 {
        fire.step(Seconds(1.0));
    }
    assert_eq!(fire.state(), &state_a);
    for (x, y) in fire.arrival_times().iter().zip(arrival_a.iter()) {
        assert_eq!(x.to_bits(), y.to_bits());
    }

    // Lockstep integration + WildfireInput::apply coverage.
    let mut fire2 = Wildfire::uniform(grid, 1, 99).expect("fire");
    fire2.apply(WildfireInput::SetSpottingEnabled(false));
    fire2.apply(WildfireInput::SetUniformWind {
        wind_x: 2.0,
        wind_z: 0.0,
    });
    fire2.apply(WildfireInput::SetUniformMoisture(FuelMoisture::from_dead(
        0.06,
    )));
    fire2.apply(WildfireInput::Ignite {
        x_m: 40.0,
        z_m: 80.0,
    });
    fire2.apply(WildfireInput::CutFirebreak {
        x0_m: 120.0,
        z0_m: 20.0,
        x1_m: 120.0,
        z1_m: 140.0,
        half_width_m: 4.0,
    });
    fire2.apply(WildfireInput::DropWater {
        x_m: 140.0,
        z_m: 80.0,
        radius_m: 8.0,
        moisture_boost: 0.2,
    });
    let mut locked = Lockstep::new(FixedClock::new(Seconds(1.0)));
    let count = locked.advance(Seconds(5.5), &mut [&mut fire2]);
    assert_eq!(count.steps, 5);
    assert!(fire2.state().elapsed_s >= 5.0);
}

/// Verifies all 53 standard fuel models, dynamic curing, FireEllipse polar rays, and input errors.
#[test]
fn fuel_models_catalog_ellipse_and_error_validation() {
    assert_eq!(ANDERSON_13.len(), 13);
    assert_eq!(SCOTT_BURGAN_40.len(), 40);
    assert!(!NON_BURNABLE_FUEL.is_burnable());
    assert_eq!(FuelModel::by_code(0).expect("NB").code, 0);
    assert!(matches!(
        FuelModel::by_code(999),
        Err(WildfireError::UnknownFuelModel { code: 999 })
    ));
    assert!(FuelModel::anderson(0).is_err());
    assert!(FuelModel::anderson(14).is_err());

    // Dynamic herbaceous curing: drier live_herb transfers load to dead 1h -> faster spread.
    let gr2 = FuelModel::by_code(102).expect("GR2");
    assert!(gr2.dynamic && gr2.total_load_kg_m2() > 0.0);
    let cured =
        spread_rate(gr2, FuelMoisture::uniform_dead(0.06, 0.30, 1.0), 3.0, 0.0).expect("cured");
    let green =
        spread_rate(gr2, FuelMoisture::uniform_dead(0.06, 1.20, 1.0), 3.0, 0.0).expect("green");
    assert!(cured.spread_rate_m_s > green.spread_rate_m_s);

    // 2D Rothermel alignment and FireEllipse polar rates.
    let (res2d, dx, dz) = spread_rate_2d(
        FuelModel::anderson(1).expect("FM1"),
        FuelMoisture::from_dead(0.06),
        3.0,
        4.0,
        0.0,
        0.0,
    )
    .expect("2d");
    assert!((dx - 0.6).abs() < 1e-9 && (dz - 0.8).abs() < 1e-9);
    let ellipse = FireEllipse::from_head_and_wind(res2d.spread_rate_m_s, res2d.effective_wind_m_s);
    assert!((ellipse.rate_at_angle(0.0) - ellipse.head_rate_m_s).abs() < 1e-9);
    assert!((ellipse.rate_at_angle(core::f64::consts::PI) - ellipse.back_rate_m_s).abs() < 1e-9);
    assert!((ellipse.rate_for_cos(1.0) - ellipse.head_rate_m_s).abs() < 1e-9);
    assert!((ellipse.rate_for_cos(-1.0) - ellipse.back_rate_m_s).abs() < 1e-9);
    assert!(ellipse.rate_for_cos(0.0) > ellipse.back_rate_m_s);
    assert!(ellipse.head_rate_m_s > ellipse.flank_rate_m_s);
    assert!(ellipse.flank_rate_m_s > ellipse.back_rate_m_s);

    // Validation error paths.
    assert!(TerrainGrid::flat(1, 10, 4.0).is_err());
    assert!(TerrainGrid::flat(10, 10, 0.0).is_err());
    assert!(TerrainGrid::new(4, 4, 4.0, vec![0.0; 3]).is_err());
    assert!(TerrainGrid::new(2, 2, 4.0, vec![0.0, f64::NAN, 0.0, 0.0]).is_err());
    let grid = TerrainGrid::flat(8, 8, 4.0).expect("grid");
    let mut fire = Wildfire::uniform(grid, 1, 1).expect("fire");
    assert!(fire.set_wind(f64::INFINITY, 0.0).is_err());
    assert!(fire.set_wind_field(&[0.0; 4], &[0.0; 64]).is_err());
    assert!(fire
        .set_moisture_field(&[FuelMoisture::from_dead(0.06); 3])
        .is_err());
    assert!(fire.ignite_cell(99, 0).is_err());
    assert!(fire.clear_fuel_circle(16.0, 16.0, 4.0).expect("clear") > 0);
    fire.set_wind_from_fn(|_x, _z| Vec2::new(1.0, 0.5))
        .expect("wind fn");
    assert_eq!(fire.width(), 8);
    assert_eq!(fire.height(), 8);
    assert!((fire.cell_size_m() - 4.0).abs() <= 1e-12);
    assert_eq!(fire.wind_x().len(), 64);
    assert_eq!(fire.wind_z().len(), 64);
    assert_eq!(fire.heights().len(), 64);
    assert_eq!(fire.fuel_codes().len(), 64);
    assert_eq!(fire.burn_states().len(), 64);
    assert_eq!(fire.intensity_map().len(), 64);
    assert_eq!(fire.flame_length_map().len(), 64);
    assert_eq!(fire.moisture().len(), 64);
    assert!(fire.spotting_enabled());
}
