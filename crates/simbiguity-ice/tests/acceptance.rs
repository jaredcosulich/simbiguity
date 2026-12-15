//! Acceptance tests for `simbiguity-ice` covering every textbook benchmark,
//! conservation law, equation of state, safety threshold, and real-time budget.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_ice::{
    anderson_1961_thickness_cm, brine_volume_ppt, bulk_ice_salinity_psu, cox_weeks_segregation,
    effective_thickness_cm, flood_snow_to_snow_ice, free_drift_velocity, freeboard_m,
    freezing_point, gold_safe_load_kg, is_brine_permeable, lebedev_thickness_cm,
    load_class_for_ice, rejected_salt_g_m2, required_thickness_cm, snow_equivalent_ice_m,
    stefan_thickness_from_fdd, ColumnConfig, ColumnForcing, ColumnInput, IceColumn, IceError,
    IcePack, LoadClass, PackForcing, PackInput, PackParams, DEFAULT_AIR_DENSITY, DEFAULT_AIR_DRAG,
    DEFAULT_WATER_DRAG, GOLD_FAILURE_A, GOLD_RECOMMENDED_A, ICE_CONDUCTIVITY, ICE_DENSITY,
    LATENT_HEAT_FUSION, SEAWATER_DENSITY_REF, SECONDS_PER_DAY, SNOW_ICE_DENSITY,
};

/// Closed-form Stefan ice thickness after 100 °C·days of freezing matches
/// `√(2 k ΔT t / (ρ L)) = 0.3523 m` with textbook constants (`k = 2.2`,
/// `ρ = 917`, `L = 334 kJ/kg`).
#[test]
fn stefan_thickness_100_freezing_degree_days() {
    let h_fdd = simbiguity_ice::growth::stefan_thickness_from_fdd(100.0);
    let h_raw = simbiguity_ice::growth::stefan_thickness(
        10.0,
        10.0 * SECONDS_PER_DAY,
        ICE_CONDUCTIVITY,
        ICE_DENSITY,
        LATENT_HEAT_FUSION,
    );
    let expected = (2.0_f64 * 2.2 * 100.0 * 86_400.0 / (917.0 * 334_000.0)).sqrt();
    assert!(
        (h_fdd - 0.3523).abs() / 0.3523 < 1e-3,
        "expected ~0.3523 m, got {h_fdd}"
    );
    assert!(
        (h_fdd - expected).abs() / expected < 1e-4,
        "stefan_thickness_from_fdd={h_fdd}, expected={expected}"
    );
    assert!((h_fdd - h_raw).abs() < 1e-12);
    assert_eq!(stefan_thickness_from_fdd(0.0), 0.0);
    assert_eq!(stefan_thickness_from_fdd(-5.0), 0.0);
    let column =
        simbiguity_ice::column::IceColumn::new(ColumnConfig::default()).expect("default column");
    assert_eq!(column.state().total_ice_m(), 0.0);
}

/// The 1D finite-volume `IceColumn` solver matches the closed-form Stefan
/// square-root thickness within 3% after 100 °C·days of bare ice at −10 °C
/// over 0 °C water.
#[test]
fn column_solver_matches_stefan() {
    let mut column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        depth_m: 10.0,
        n_layers: 20,
        initial_temp_c: 0.0,
        initial_salinity_psu: 0.0,
        initial_black_ice_m: 0.0,
        ..ColumnConfig::default()
    })
    .expect("valid column config");

    let forcing = ColumnForcing {
        air_temp_c: -10.0,
        wind_speed_m_s: 0.0,
        snowfall_m_per_day: 0.0,
        ..ColumnForcing::default()
    };
    column.apply(ColumnInput::Forcing(forcing));
    column.step(Seconds(10.0 * SECONDS_PER_DAY));

    let h_col = column.state().total_ice_m();
    let h_stefan = simbiguity_ice::growth::stefan_thickness_from_fdd(100.0);
    let ratio = h_col / h_stefan;
    assert!(
        (ratio - 1.0).abs() <= 0.03,
        "column/Stefan ratio = {ratio:.5} (col={h_col:.5} m, stefan={h_stefan:.5} m)"
    );
}

/// Anderson (1961) empirical lake-ice equation `h² + 5.1 h = 6.7 · FDD` gives
/// `23.46 cm` at `100 °C·days`.
#[test]
fn anderson_1961_lake_ice() {
    let h = simbiguity_ice::growth::anderson_1961_thickness_cm(100.0);
    assert!(
        (h - 23.46).abs() <= 0.01,
        "Anderson 1961 at 100 FDD expected 23.46 cm, got {h:.4} cm"
    );
    assert_eq!(anderson_1961_thickness_cm(0.0), 0.0);
    assert!(anderson_1961_thickness_cm(400.0) > h);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_black_ice_m: h / 100.0,
        ..ColumnConfig::default()
    })
    .expect("column at Anderson thickness");
    assert!((column.state().total_ice_m() * 100.0 - h).abs() < 1e-9);
}

/// Lebedev (1938) empirical sea-ice equation `h = 1.33 · FDD^0.58` gives
/// `73.09 cm` at `1000 °C·days`.
#[test]
fn lebedev_sea_ice_1000_fdd() {
    let h = simbiguity_ice::growth::lebedev_thickness_cm(1000.0);
    assert!(
        (h - 73.09).abs() <= 0.01,
        "Lebedev 1938 at 1000 FDD expected 73.09 cm, got {h:.4} cm"
    );
    assert_eq!(lebedev_thickness_cm(0.0), 0.0);
    assert!(lebedev_thickness_cm(2000.0) > h);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_salinity_psu: 35.0,
        initial_black_ice_m: h / 100.0,
        ..ColumnConfig::default()
    })
    .expect("sea-ice column at Lebedev thickness");
    assert!((column.state().total_ice_m() * 100.0 - h).abs() < 1e-9);
}

/// Fresh-water density (Tanaka et al. 2001 CIPM) peaks at `3.98 °C` (`±0.05 °C`),
/// explaining why cold `0 °C` water floats above `4 °C` deep water.
#[test]
fn fresh_water_density_maximum() {
    let t_max = simbiguity_ice::water::temperature_of_max_density(0.0);
    assert!(
        (t_max - 3.98).abs() <= 0.05,
        "freshwater T_max expected 3.98 ± 0.05 °C, got {t_max:.4} °C"
    );
    let rho_0 = simbiguity_ice::water::fresh_water_density(0.0);
    let rho_4 = simbiguity_ice::water::fresh_water_density(t_max);
    let rho_8 = simbiguity_ice::water::fresh_water_density(8.0);
    assert!(rho_4 > rho_0 && rho_4 > rho_8);
    assert!((rho_4 - 999.975).abs() < 0.05);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_temp_c: t_max,
        initial_salinity_psu: 0.0,
        ..ColumnConfig::default()
    })
    .expect("freshwater column at T_max");
    assert!((column.state().layer_density(0) - rho_4).abs() < 1e-9);
}

/// UNESCO (1983) seawater freezing point at standard ocean salinity `35 psu`
/// and surface pressure is `-1.922 °C` (`±0.001 °C`).
#[test]
fn seawater_freezing_point_35_psu() {
    let tf = simbiguity_ice::water::freezing_point(35.0, 0.0);
    assert!(
        (tf - (-1.922)).abs() <= 0.001,
        "seawater T_f(35, 0) expected -1.922 ± 0.001 °C, got {tf:.6} °C"
    );
    assert!((freezing_point(0.0, 0.0)).abs() < 1e-12);
    // Pressure lowers the freezing point further (~7.53e-4 °C/dbar).
    assert!(freezing_point(35.0, 100.0) < tf);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_salinity_psu: 35.0,
        ..ColumnConfig::default()
    })
    .expect("35 psu column");
    assert!((column.state().surface_freezing_point_c() - tf).abs() < 1e-12);
}

/// Under UNESCO EOS-80, the temperature of maximum density crosses below the
/// freezing point near `24.7 psu` (`±0.5 psu`), so open ocean water (`35 psu`)
/// has no 4 °C bottom layer.
#[test]
fn max_density_meets_freezing_point() {
    let s_cross = simbiguity_ice::water::max_density_freezing_crossover_psu();
    assert!(
        (s_cross - 24.7).abs() <= 0.5,
        "T_rho_max = T_f crossover expected 24.7 ± 0.5 psu, got {s_cross:.3} psu"
    );
    assert!(
        simbiguity_ice::water::seawater_density(-1.9, 35.0)
            > simbiguity_ice::water::seawater_density(0.0, 35.0)
    );
}

/// Under a 30 cm ice cover after 60 cold days, a freshwater lake maintains
/// inverse stratification with `0 °C ± 0.05` water immediately under the ice
/// and `3.98 °C ± 0.1` water resting on the bed.
#[test]
fn ice_covered_lake_inverse_stratification() {
    let mut column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 24,
        initial_temp_c: 3.98,
        initial_salinity_psu: 0.0,
        initial_black_ice_m: 0.30,
        ..ColumnConfig::default()
    })
    .expect("valid lake config");

    let forcing = ColumnForcing {
        air_temp_c: -12.0,
        wind_speed_m_s: 2.0,
        snowfall_m_per_day: 0.0,
        ..ColumnForcing::default()
    };
    column.apply(ColumnInput::Forcing(forcing));
    column.step(Seconds(60.0 * SECONDS_PER_DAY));

    let t_top = column.state().surface_water_temp_c();
    let t_bed = column.state().bed_temp_c();
    assert!(
        t_top.abs() <= 0.05,
        "top water under ice expected 0 ± 0.05 °C, got {t_top:.4} °C"
    );
    assert!(
        (t_bed - 3.98).abs() <= 0.1,
        "bed water under ice expected 3.98 ± 0.1 °C, got {t_bed:.4} °C"
    );
}

/// As autumn air cools an 8 °C freshwater lake toward 4 °C, convective
/// adjustment overturns the entire water column so top-to-bottom spread drops
/// to `<= 0.05 °C` when the surface crosses 4 °C.
#[test]
fn autumn_cooling_turns_over_column() {
    let mut col = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 24,
        initial_temp_c: 8.0,
        initial_salinity_psu: 0.0,
        ..ColumnConfig::default()
    })
    .expect("valid autumn lake config");

    let forcing = ColumnForcing {
        air_temp_c: -6.0,
        wind_speed_m_s: 4.0,
        snowfall_m_per_day: 0.0,
        ..ColumnForcing::default()
    };
    col.apply(ColumnInput::Forcing(forcing));

    let mut min_spread_near_4 = f64::INFINITY;
    for _ in 0..800 {
        col.step(Seconds(3_600.0));
        let t_surf = col.state().surface_water_temp_c();
        if (t_surf - 4.0).abs() <= 0.25 {
            min_spread_near_4 = min_spread_near_4.min(col.state().temp_spread_c());
        }
        if t_surf < 3.5 {
            break;
        }
    }
    assert!(
        min_spread_near_4 <= 0.05,
        "expected full turnover spread <= 0.05 °C near 4 °C, got {min_spread_near_4:.5} °C"
    );
    assert!(col.state().turnover_events > 0);
}

/// 10 cm of dry snow (`k = 0.20 W/m·K`) insulates like `1.10 m` of clear
/// black ice (`k = 2.20 W/m·K`), slowing basal freeze by more than an order
/// of magnitude.
#[test]
fn snow_equivalent_ice_thickness() {
    let h_eq = simbiguity_ice::growth::snow_equivalent_ice_m(0.10, 0.20, 2.20);
    assert!(
        (h_eq - 1.10).abs() / 1.10 <= 1e-9,
        "expected 1.10 m ice-equivalent, got {h_eq}"
    );
    assert_eq!(snow_equivalent_ice_m(0.0, 0.20, 2.20), 0.0);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_snow_depth_m: 0.10,
        snow_conductivity_w_m_k: 0.20,
        ..ColumnConfig::default()
    })
    .expect("snow-covered column");
    assert!((column.state().snow_equivalent_ice_m() - h_eq).abs() < 1e-12);
}

/// On 30 cm of lake ice (`ρ_i = 917`) floating in freshwater (`ρ_w = 1000`),
/// a snow depth of `0.083 m` (`ρ_s = 300`) depresses freeboard exactly to the
/// waterline; heavier snow floods and forms white snow-ice.
#[test]
fn snow_flooding_threshold() {
    let h_s_crit = simbiguity_ice::snow_load::snow_flooding_threshold_m(0.30, 1000.0, 917.0, 300.0);
    assert!(
        (h_s_crit - 0.083).abs() / 0.083 <= 1e-9,
        "expected 0.083 m flooding threshold, got {h_s_crit}"
    );
    assert!(freeboard_m(0.30, h_s_crit, 1000.0, 917.0, 300.0).abs() < 1e-12);
    assert!(freeboard_m(0.30, 0.15, 1000.0, 917.0, 300.0) < 0.0);

    let (dh_si, rem_snow) =
        flood_snow_to_snow_ice(0.30, 0.20, 1000.0, 917.0, 300.0, SNOW_ICE_DENSITY);
    assert!(dh_si > 0.0 && rem_snow < 0.20);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_temp_c: 0.0,
        initial_black_ice_m: 0.30,
        initial_snow_depth_m: h_s_crit,
        snow_density_kg_m3: 300.0,
        ..ColumnConfig::default()
    })
    .expect("critical-snow column");
    assert!((column.state().flooding_threshold_m() - h_s_crit).abs() < 5e-4);
}

/// Frankenstein & Garner (1967) brine-volume fraction at Golden's "rule of
/// fives" (`S_i = 5 ‰`, `T = -5 °C`) equals `51.85 ‰` (`±0.01 ‰`), just above
/// the 5% (`50 ‰`) gravity-drainage permeability threshold.
#[test]
fn rule_of_fives_brine_volume() {
    let vb = simbiguity_ice::brine::brine_volume_ppt(5.0, -5.0);
    assert!(
        (vb - 51.85).abs() <= 0.01,
        "expected 51.85 ± 0.01 ‰ at S=5, T=-5 °C, got {vb:.4} ‰"
    );
    assert!(is_brine_permeable(vb));
    assert!(!is_brine_permeable(brine_volume_ppt(5.0, -10.0)));

    // Cox & Weeks segregation increases with growth velocity and rejected salt is positive.
    assert!(cox_weeks_segregation(1e-5) > cox_weeks_segregation(1e-7));
    let s_ice = bulk_ice_salinity_psu(35.0, 1e-6);
    assert!(s_ice > 1.0 && s_ice < 20.0);
    assert!(rejected_salt_g_m2(0.10, ICE_DENSITY, 35.0, s_ice) > 0.0);
    let column = simbiguity_ice::column::IceColumn::new(ColumnConfig {
        initial_salinity_psu: 35.0,
        initial_black_ice_m: 0.20,
        ..ColumnConfig::default()
    })
    .expect("saline ice column");
    assert!(column.state().brine_volume_ppt() > 0.0);
}

/// Gold's (1971) recommended bearing-capacity formula `P = 3.5 · h²` yields
/// `1400 kg` for `20 cm` of clear black ice, while white snow-ice counts at
/// half its thickness.
#[test]
fn gold_safe_load_20_cm() {
    let p_clear = gold_safe_load_kg(0.20, 0.0, GOLD_RECOMMENDED_A);
    assert!(
        (p_clear - 1400.0).abs() / 1400.0 <= 1e-9,
        "expected 1400 kg at 20 cm black ice, got {p_clear}"
    );
    assert!((effective_thickness_cm(0.10, 0.20) - 20.0).abs() < 1e-12);
    assert!((gold_safe_load_kg(0.10, 0.20, GOLD_RECOMMENDED_A) - 1400.0).abs() < 1e-9);
    assert!(gold_safe_load_kg(0.20, 0.0, GOLD_FAILURE_A) > p_clear);
    assert_eq!(load_class_for_ice(0.05, 0.0), LoadClass::Unsafe);
    assert_eq!(load_class_for_ice(0.10, 0.0), LoadClass::Person);
    assert_eq!(load_class_for_ice(0.14, 0.0), LoadClass::Snowmobile);
    assert_eq!(load_class_for_ice(0.20, 0.0), LoadClass::Car);
    assert_eq!(load_class_for_ice(0.28, 0.0), LoadClass::LightTruck);
    assert!((required_thickness_cm(1400.0, GOLD_RECOMMENDED_A) - 20.0).abs() < 1e-12);
}

/// Free-drift wind-speed factor `√(ρ_a C_a / (ρ_w C_w))` with textbook polar
/// drag constants equals `0.01663` (`±1e-5`, Nansen's ~2% rule).
#[test]
fn free_drift_wind_factor() {
    let wf = simbiguity_ice::free_drift_wind_factor(
        DEFAULT_AIR_DENSITY,
        DEFAULT_AIR_DRAG,
        SEAWATER_DENSITY_REF,
        DEFAULT_WATER_DRAG,
    );
    assert!(
        (wf - 0.01663).abs() <= 1e-5,
        "free_drift_wind_factor expected 0.01663 ± 1e-5, got {wf:.7}"
    );
    let vel = free_drift_velocity(10.0, 0.0, wf, 25.0);
    let speed = (vel.x * vel.x + vel.y * vel.y).sqrt();
    assert!((speed - 10.0 * wf).abs() < 1e-12);
    assert!(
        vel.y < 0.0,
        "positive Northern Hemisphere Ekman angle turns right of +x wind"
    );
    let pack = IcePack::new(4, 4, 0.9, 1.0, PackParams::default()).expect("default pack");
    assert!((pack.wind_factor() - wf).abs() < 1e-12);
}

/// Converging wind against a coastal land barrier piles ice into pressure
/// ridges while conserving total ice volume `Σ A · h` to within `1e-12`
/// relative error.
#[test]
fn ridging_conserves_ice_volume() {
    let mut pack = IcePack::new(16, 16, 0.92, 1.0, PackParams::default()).expect("valid pack");
    for y in 0..16 {
        pack.set_land(15, y, true);
    }
    let vol_before = pack.state().total_ice_volume();

    let forcing = PackForcing {
        wind_u: 14.0,
        wind_v: 0.0,
        wind_divergence_x: -6.0,
        air_temp_c: -10.0,
        refreeze_leads: false,
    };
    pack.apply(PackInput::Forcing(forcing));
    for _ in 0..12 {
        pack.step(Seconds(3_600.0));
    }

    let vol_after = pack.state().total_ice_volume();
    let rel_err = (vol_after - vol_before).abs() / vol_before.max(1e-12);
    assert!(
        rel_err <= 1e-12,
        "ridging relative volume error = {rel_err:.3e} (before={vol_before}, after={vol_after})"
    );
    assert!(
        pack.state().max_ridge_thickness_m() > 0.0,
        "converging wind against coast must create pressure ridges"
    );
}

/// Diverging wind pulls sea-ice floes apart and increases the open-water lead
/// fraction above its initial value, and cold air refreezes open leads.
#[test]
fn divergence_opens_leads() {
    let mut pack = IcePack::new(16, 16, 0.96, 1.1, PackParams::default()).expect("valid pack");
    let open_before = pack.state().open_water_fraction();

    pack.step_with_forcing(
        6.0 * 3_600.0,
        PackForcing {
            wind_u: 0.0,
            wind_v: 0.0,
            wind_divergence_x: 16.0,
            air_temp_c: -15.0,
            refreeze_leads: false,
        },
    );
    let open_after = pack.state().open_water_fraction();
    assert!(
        open_after > open_before,
        "expected open-water fraction to rise (before={open_before:.4}, after={open_after:.4})"
    );

    // Cold calm air refreezes part of the opened lead area.
    pack.step_with_forcing(
        12.0 * 3_600.0,
        PackForcing {
            wind_u: 0.0,
            wind_v: 0.0,
            wind_divergence_x: 0.0,
            air_temp_c: -20.0,
            refreeze_leads: true,
        },
    );
    assert!(pack.state().open_water_fraction() < open_after);
}

/// Snapshot save/restore and deterministic replay produce bit-exact identical
/// 64-bit fingerprints for both `IceColumn` and `IcePack`.
#[test]
fn ice_deterministic_replay() {
    let mut col = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 24,
        initial_temp_c: 5.0,
        initial_salinity_psu: 35.0,
        ..ColumnConfig::default()
    })
    .expect("valid column");
    col.apply(ColumnInput::Forcing(ColumnForcing {
        air_temp_c: -18.0,
        wind_speed_m_s: 6.0,
        snowfall_m_per_day: 0.02,
        ..ColumnForcing::default()
    }));
    col.step(Seconds(2.0 * SECONDS_PER_DAY));
    let snap_col = col.snapshot();
    col.step(Seconds(3.0 * SECONDS_PER_DAY));
    let fp_col_a = col.fingerprint();

    col.restore(&snap_col);
    col.step(Seconds(3.0 * SECONDS_PER_DAY));
    let fp_col_b = col.fingerprint();
    assert_eq!(
        fp_col_a ^ fp_col_b,
        0,
        "column snapshot replay must be bit-exact"
    );

    let mut pack = IcePack::new(16, 16, 0.9, 1.0, PackParams::default()).expect("valid pack");
    pack.perturb_floes(0.15);
    pack.step(Seconds(3_600.0));
    let snap_pack = pack.snapshot();
    pack.step(Seconds(3_600.0));
    let fp_pack_a = pack.fingerprint();

    pack.restore(&snap_pack);
    pack.step(Seconds(3_600.0));
    let fp_pack_b = pack.fingerprint();
    assert_eq!(
        fp_pack_a ^ fp_pack_b,
        0,
        "pack snapshot replay must be bit-exact"
    );
}

/// Invalid configuration arguments are cleanly rejected with typed `IceError`
/// values rather than panicking or producing NaNs.
#[test]
fn constructors_validate_invalid_inputs() {
    assert!(matches!(
        IceColumn::new(ColumnConfig {
            depth_m: 0.0,
            ..ColumnConfig::default()
        }),
        Err(IceError::InvalidParameter {
            name: "depth_m",
            ..
        })
    ));
    assert!(matches!(
        IceColumn::new(ColumnConfig {
            n_layers: 1,
            ..ColumnConfig::default()
        }),
        Err(IceError::InvalidLayers(1))
    ));
    assert!(matches!(
        IcePack::new(1, 8, 0.9, 1.0, PackParams::default()),
        Err(IceError::InvalidGrid {
            width: 1,
            height: 8
        })
    ));
    assert!(matches!(
        IcePack::new(
            8,
            8,
            0.9,
            1.0,
            PackParams {
                ridge_factor: 1.0,
                ..PackParams::default()
            }
        ),
        Err(IceError::InvalidParameter {
            name: "ridge_factor",
            ..
        })
    ));
}

/// Public query methods on `IceColumn`, `ColumnState`, `IcePack`, `PackState`,
/// and `LoadClass` report consistent temperatures, salinities, densities,
/// snow-flooding thresholds, Gold loads, wind drift ratios, and mean thickness.
#[test]
fn state_query_helpers_return_consistent_physical_values() {
    let mut col = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 12,
        initial_temp_c: 3.98,
        initial_salinity_psu: 0.0,
        initial_black_ice_m: 0.20,
        initial_snow_ice_m: 0.0,
        initial_snow_depth_m: 0.05,
        ..ColumnConfig::default()
    })
    .expect("valid lake column");

    assert_eq!(col.temperature_profile().len(), 12);
    assert_eq!(col.salinity_profile().len(), 12);
    assert!((col.temperature_profile()[0] - 3.98).abs() < 1e-9);
    assert!((col.salinity_profile()[0]).abs() < 1e-12);
    assert!((col.state().surface_freezing_point_c()).abs() < 1e-12);
    assert!((col.state().layer_density(0) - 999.975).abs() < 0.05);
    assert!(col.state().flooding_threshold_m() > 0.05);
    assert!((col.state().effective_bearing_cm() - 20.0).abs() < 1e-9);
    assert!((col.state().safe_load_kg() - 1400.0).abs() < 1e-6);
    assert_eq!(col.state().load_class(), LoadClass::Car);
    assert!((LoadClass::Person.reference_mass_kg() - 350.0).abs() < 1e-9);
    assert!((LoadClass::Car.reference_mass_kg() - 1400.0).abs() < 1e-9);
    assert!(!LoadClass::Car.label().is_empty());
    assert!(col.state().snow_equivalent_ice_m() > 0.0);
    assert!(col.state().freeboard_m() > 0.0);

    col.step(Seconds(SECONDS_PER_DAY));
    assert!(col.forcing().air_temp_c.is_finite());

    let pack = IcePack::new(8, 8, 0.85, 1.2, PackParams::default()).expect("valid pack");
    assert!((pack.wind_factor() - 0.01663).abs() <= 1e-5);
    assert!((pack.state().mean_thickness_m() - 1.2).abs() < 1e-12);
    assert!((pack.state().thickness_at(2, 2) - 1.2).abs() < 1e-12);
    assert!((pack.state().concentration_at(2, 2) - 0.85).abs() < 1e-12);
    assert!(pack.params().cell_size_m > 0.0);
    assert!(pack.forcing().wind_u.is_finite());
}

/// Advisory real-time budget: one `256 × 256` sea-ice pack drift, ridging,
/// and lead-refreezing step completes within `4 ms` in release mode.
#[test]
#[ignore = "realtime_budget"]
fn ice_pack_256x256_step() {
    let mut pack = IcePack::new(256, 256, 0.88, 1.1, PackParams::default()).expect("valid 256x256");
    let forcing = PackForcing {
        wind_u: 10.0,
        wind_v: 3.0,
        wind_divergence_x: 2.0,
        air_temp_c: -18.0,
        refreeze_leads: true,
    };
    // Warm up caches.
    pack.step_with_forcing(1_800.0, forcing);

    let mut samples_ms = Vec::with_capacity(15);
    for _ in 0..15 {
        let t0 = Instant::now();
        pack.step_with_forcing(1_800.0, forcing);
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 4.0,
        "256x256 IcePack step p99 took {p99_ms:.3} ms (budget <= 4.0 ms)"
    );
}
