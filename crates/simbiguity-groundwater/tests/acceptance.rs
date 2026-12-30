//! Acceptance tests for `simbiguity-groundwater` pinning the physical laws,
//! analytical Darcy/Thiem/Dupuit benchmarks, carbonate equilibrium chemistry,
//! Dreybrodt–Palmer dissolution kinetics, karst breakthrough, speleothem
//! precipitation, deterministic snapshot replay, and 256×256 solver regression ratio.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_groundwater::{
    borehole_head, calcite_solubility_closed_form as closed_form_ca,
    calcite_solubility_open_system, cubic_law_discharge, deposition_rate_m_per_s,
    deposition_rate_mm_per_yr, dreybrodt_alpha_m_s, harmonic_mean, peaceman_radius, thiem_drawdown,
    wall_retreat_m_per_s, wall_retreat_mm_per_yr, Aquifer, AquiferConfig, AquiferMode,
    DissolutionKinetics, GroundwaterConfig, GroundwaterError, GroundwaterInput, GroundwaterSim,
    KarstConfig, KarstNetwork, SolverMethod, SpeleothemConfig, SpeleothemSite, WaterBalance, Well,
    SECONDS_PER_YEAR, WATER_VISCOSITY_10C_PA_S,
};

/// 1D homogeneous confined Darcy column (`K = 1e-4 m/s`, `Δh = 10 m` across
/// `L = 1000 m`): finite-volume horizontal specific discharge `q_x` matches
/// Darcy's law `K · Δh / L = 1.0e-6 m/s` within `±1e-12` relative error.
#[test]
fn darcy_flux_between_two_heads() {
    // 101 cell centres spaced by 10 m span exactly L = 1000 m between col 0 and col 100.
    let nx = 101;
    let dx = 10.0;
    let k = 1.0e-4;
    let cfg = AquiferConfig::new(nx, 1, dx, AquiferMode::Confined { thickness_m: 10.0 }, k);
    let mut aq = Aquifer::new(cfg).expect("1D Darcy column constructs");
    aq.set_left_head(20.0).expect("left head");
    aq.set_right_head(10.0).expect("right head");
    aq.solve_steady().expect("steady Darcy solve succeeds");

    let expected = 1.0e-6;
    for col in 0..(nx - 1) {
        let qx = aq.darcy_flux_x(col, 0).expect("interior face flux");
        let rel = (qx - expected).abs() / expected;
        assert!(
            rel <= 1.0e-12,
            "col {col}: Darcy flux {qx:.15e} deviated from {expected:.15e} (rel {rel:.3e})"
        );
    }
    assert!(aq.darcy_flux_x(nx - 1, 0).is_none());
    assert!(aq.darcy_flux_y(0, 0).is_none());

    // Confirm the composed GroundwaterSim entry point produces the identical Darcy profile.
    let sim_cfg = GroundwaterConfig {
        aquifer: AquiferConfig::new(nx, 1, dx, AquiferMode::Confined { thickness_m: 10.0 }, k),
        ..GroundwaterConfig::default()
    };
    let mut sim = GroundwaterSim::new(sim_cfg).expect("composed 1D Darcy sim");
    sim.aquifer_mut().set_left_head(20.0).unwrap();
    sim.aquifer_mut().set_right_head(10.0).unwrap();
    sim.step(Seconds(SECONDS_PER_YEAR));
    let mid_head = sim.head_at(50, 0).expect("midpoint head");
    assert!((mid_head - 15.0).abs() <= 1.0e-12);
    let sim_qx = sim.state().aquifer.darcy_flux_x(50, 0).unwrap();
    assert!((sim_qx - expected).abs() / expected <= 1.0e-12);
}

/// Analytical Thiem steady-state drawdown formula `Q / (2πT) · ln(r₂ / r₁)`
/// for `Q = 0.01 m³/s`, `T = 2e-3 m²/s`, `r₁ = 10 m`, `r₂ = 100 m` matches
/// `1.832339 m` within `±1e-4 m`.
#[test]
fn thiem_formula_drawdown() {
    let s = thiem_drawdown(0.01, 2.0e-3, 10.0, 100.0).expect("valid Thiem params");
    let exact = 0.01 / (2.0 * std::f64::consts::PI * 2.0e-3) * (100.0_f64 / 10.0).ln();
    assert!((s - exact).abs() <= 1.0e-4);
    assert!(
        (s - 1.832).abs() <= 5.0e-4,
        "expected ~1.832 m Thiem drawdown, got {s:.6} m"
    );

    // Confirm GroundwaterSim applies well pumping via GroundwaterInput::SetWellRate.
    let mut well_aq_cfg = AquiferConfig::new(
        9,
        9,
        10.0,
        AquiferMode::Confined { thickness_m: 20.0 },
        1.0e-4,
    );
    well_aq_cfg.initial_head_m = 50.0;
    let sim_cfg = GroundwaterConfig {
        aquifer: well_aq_cfg,
        ..GroundwaterConfig::default()
    };
    let mut sim = GroundwaterSim::new(sim_cfg).expect("well GroundwaterSim");
    for i in 0..9 {
        sim.aquifer_mut().set_fixed_head(i, 0, Some(50.0)).unwrap();
        sim.aquifer_mut().set_fixed_head(i, 8, Some(50.0)).unwrap();
        sim.aquifer_mut().set_fixed_head(0, i, Some(50.0)).unwrap();
        sim.aquifer_mut().set_fixed_head(8, i, Some(50.0)).unwrap();
    }
    let wid = sim
        .aquifer_mut()
        .add_well(Well::new(4, 4, 0.0, 0.15).unwrap())
        .unwrap();
    sim.apply(GroundwaterInput::SetWellRate {
        id: wid,
        rate_m3_s: 0.01,
    });
    sim.step(Seconds(SECONDS_PER_YEAR));
    assert!(sim.head_at(4, 4).unwrap() < 50.0);
}

/// 2D confined finite-volume aquifer (2 m cells, `T = 2e-3 m²/s`) around a
/// central well pumping `Q = 0.01 m³/s`: simulated head difference between
/// `r = 10 m` and `r = 100 m` matches Thiem's analytical `1.832 m` within `±3%`.
#[test]
fn grid_well_matches_thiem() {
    let n = 125;
    let dx = 2.0;
    let k = 1.0e-4;
    let b = 20.0; // T = K * b = 2e-3 m^2/s
    let mut cfg = AquiferConfig::new(n, n, dx, AquiferMode::Confined { thickness_m: b }, k);
    cfg.initial_head_m = 50.0;
    let mut aq = Aquifer::new(cfg).expect("125x125 Thiem grid");

    let mid = n / 2; // 62 -> distance to boundary = 62 * 2 = 124 m
    for r in 0..n {
        for c in 0..n {
            if r == 0 || r == n - 1 || c == 0 || c == n - 1 {
                aq.set_fixed_head(c, r, Some(50.0)).expect("perimeter head");
            }
        }
    }
    aq.add_well(Well::new(mid, mid, 0.01, 0.15).expect("well"))
        .expect("add central well");
    aq.solve_steady().expect("MGCG well solve");

    let ring_avg = |d: usize| -> f64 {
        0.25 * (aq.head_at(mid + d, mid).unwrap()
            + aq.head_at(mid - d, mid).unwrap()
            + aq.head_at(mid, mid + d).unwrap()
            + aq.head_at(mid, mid - d).unwrap())
    };
    let sim_diff = ring_avg(50) - ring_avg(5); // r2 = 100 m, r1 = 10 m
    let expected = 1.832;
    let rel = (sim_diff - expected).abs() / expected;
    assert!(
        rel <= 0.03,
        "simulated grid drawdown {sim_diff:.4} m vs Thiem {expected:.4} m (rel {:.2}% > 3%)",
        rel * 100.0
    );
}

/// Unconfined Dupuit–Forchheimer water-table mound across a `L = 1000 m` strip
/// with edge heads `10 m`, recharge `R = 1e-8 m/s`, and `K = 1e-5 m/s`: peak
/// midpoint water table matches `√(10² + (R/K)·500²) ≈ 18.71 m` within `±1%`.
#[test]
fn dupuit_water_table_mound() {
    let nx = 101;
    let dx = 10.0; // (nx - 1) * dx = 1000 m
    let k = 1.0e-5;
    let r = 1.0e-8;
    let mut cfg = AquiferConfig::new(nx, 1, dx, AquiferMode::Unconfined, k);
    cfg.initial_head_m = 12.0;
    cfg.base_elevation_m = 0.0;
    let mut aq = Aquifer::new(cfg).expect("Dupuit strip");
    aq.set_left_head(10.0).expect("left river head");
    aq.set_right_head(10.0).expect("right river head");
    aq.set_uniform_recharge(r).expect("uniform recharge");
    aq.solve_steady().expect("Picard Dupuit solve");

    let h_mid = aq.water_table_at(nx / 2, 0).expect("midpoint head");
    let expected = 18.71;
    let exact = (100.0_f64 + (r / k) * 500.0 * 500.0).sqrt();
    let rel = (h_mid - expected).abs() / expected;
    assert!(
        rel <= 0.01 && (h_mid - exact).abs() / exact <= 0.01,
        "Dupuit midpoint head {h_mid:.4} m vs analytical {expected:.4} m (rel {:.3}% > 1%)",
        rel * 100.0
    );
}

/// Steady-state discrete water conservation on a mixed aquifer with areal
/// recharge, a pumping well, active seepage-face springs, and a fixed-head
/// valley boundary: `recharge − springs − wells − boundary_outflow == 0`
/// within `≤ 1e-9` relative error.
#[test]
fn steady_state_water_balance() {
    let nx = 20;
    let ny = 10;
    let mut cfg = AquiferConfig::new(nx, ny, 25.0, AquiferMode::Unconfined, 6.0e-6);
    cfg.initial_head_m = 18.0;
    let mut aq = Aquifer::new(cfg).expect("hillside aquifer");
    for r in 0..ny {
        for c in 0..nx {
            let u = c as f64 / (nx - 1) as f64;
            let z_surf = 12.2 + 24.0 * (1.0 - u) * (1.0 - u);
            if c == nx - 1 {
                aq.set_fixed_head(c, r, Some(12.0)).expect("valley head");
            } else {
                aq.set_ground_surface(c, r, Some(z_surf)).expect("surface");
            }
        }
    }
    aq.set_uniform_recharge(3.5e-8).expect("recharge");
    aq.add_well(Well::new(5, 5, 5.0e-4, 0.2).expect("well"))
        .expect("add well");
    aq.solve_steady().expect("steady hillside solve");

    let wb = aq.water_balance();
    assert!(
        wb.recharge_m3_s > 0.0,
        "expected positive recharge, got {}",
        wb.recharge_m3_s
    );
    assert!(
        wb.springs_m3_s > 0.0,
        "expected active seepage springs, got {}",
        wb.springs_m3_s
    );
    assert!(
        wb.wells_m3_s > 0.0,
        "expected well extraction, got {}",
        wb.wells_m3_s
    );
    assert!(
        wb.relative_error <= 1.0e-9,
        "water balance rel err {:.3e} > 1e-9 (residual {:.3e} m³/s)",
        wb.relative_error,
        wb.residual_m3_s
    );

    // Verify GroundwaterSim exposes matching spring discharge accounting.
    let mut wb_aq_cfg = AquiferConfig::new(nx, ny, 25.0, AquiferMode::Unconfined, 6.0e-6);
    wb_aq_cfg.initial_head_m = 18.0;
    let sim_cfg = GroundwaterConfig {
        aquifer: wb_aq_cfg,
        ..GroundwaterConfig::default()
    };
    let mut sim = GroundwaterSim::new(sim_cfg).expect("water balance GroundwaterSim");
    for r in 0..ny {
        for c in 0..nx {
            let u = c as f64 / (nx - 1) as f64;
            let z_surf = 12.2 + 24.0 * (1.0 - u) * (1.0 - u);
            if c == nx - 1 {
                sim.aquifer_mut().set_fixed_head(c, r, Some(12.0)).unwrap();
            } else {
                sim.aquifer_mut()
                    .set_ground_surface(c, r, Some(z_surf))
                    .unwrap();
            }
        }
    }
    sim.apply(GroundwaterInput::SetUniformRecharge(3.5e-8));
    sim.aquifer_mut()
        .add_well(Well::new(5, 5, 5.0e-4, 0.2).unwrap())
        .unwrap();
    sim.step(Seconds(SECONDS_PER_YEAR));
    assert!((sim.spring_discharge() - wb.springs_m3_s).abs() <= 1.0e-12);
}

/// Closed-form calcite solubility at `25 °C` and atmospheric `P_CO₂ = 10⁻³·⁵ atm`
/// using Plummer & Busenberg (1982) equilibrium constants matches `0.4388 mmol/L`
/// within `±1e-3` relative error.
#[test]
fn calcite_solubility_closed_form() {
    let pco2 = 10.0_f64.powf(-3.5);
    let ca_mmol_l = closed_form_ca(25.0, pco2).expect("closed-form solubility") * 1000.0;
    let expected = 0.4388;
    let rel = (ca_mmol_l - expected).abs() / expected;
    assert!(
        rel <= 1.0e-3,
        "closed-form Ca_eq = {ca_mmol_l:.6} mmol/L vs {expected:.4} (rel {rel:.3e})"
    );

    // Verify GroundwaterSim propagates atmospheric pCO2 cleanly across karst & speleothems.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("carbonate sim");
    sim.apply(GroundwaterInput::SetPco2 {
        soil_atm: pco2,
        cave_atm: pco2,
    });
    assert!(sim.speleothem(0).unwrap().growth_rate_mm_yr().abs() <= 1.0e-15);
}

/// Full open-system charge-balance calcite solubility at `25 °C`: raising
/// `P_CO₂` by `10^1.5` (`10^-3.5` → `10^-2` atm) increases equilibrium `Ca²⁺`
/// by the cube-root scaling `10^(1.5/3) = √10 ≈ 3.162` within `±3%`.
#[test]
fn calcite_solubility_cube_root_of_pco2() {
    let lo = calcite_solubility_open_system(25.0, 10.0_f64.powf(-3.5), false)
        .expect("atmospheric open system");
    let hi = calcite_solubility_open_system(25.0, 1.0e-2, false).expect("soil open system");

    let ratio = hi.ca_mmol_l / lo.ca_mmol_l;
    let expected = 3.162;
    let rel = (ratio - expected).abs() / expected;
    assert!(
        rel <= 0.03,
        "Ca_eq ratio {ratio:.4} vs cube-root √10 = {expected:.4} (rel {:.2}%)",
        rel * 100.0
    );

    // Also verify exact electroneutrality & Davies activity mode.
    let davies = calcite_solubility_open_system(25.0, 1.0e-2, true).expect("Davies open system");
    assert!(davies.gamma_1 < 1.0 && davies.gamma_2 < davies.gamma_1);
    assert!(davies.ca_mmol_l > hi.ca_mmol_l);
    let charge = 2.0 * davies.ca_mol_l + davies.h_mol_l
        - davies.hco3_mol_l
        - 2.0 * davies.co3_mol_l
        - davies.oh_mol_l;
    assert!(
        charge.abs() <= 1.0e-12,
        "charge balance residual {charge:.3e} > 1e-12"
    );

    // Verify GroundwaterSim translates the soil-vs-cave pCO2 solubility ratio into positive deposition.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("pco2 scaling sim");
    sim.apply(GroundwaterInput::SetPco2 {
        soil_atm: 1.0e-2,
        cave_atm: 10.0_f64.powf(-3.5),
    });
    assert!(sim.speleothem(0).unwrap().growth_rate_mm_yr() > 0.0);
}

/// Parallel-plate fracture cubic law (`Q ∝ a³`): doubling fracture aperture
/// increases volumetric discharge by exactly `8.0` within `±1e-12` relative error.
#[test]
fn cubic_law_doubling_aperture() {
    let q1 = cubic_law_discharge(2.0e-4, 1.0, 5.0, 50.0, WATER_VISCOSITY_10C_PA_S)
        .expect("base aperture discharge");
    let q2 = cubic_law_discharge(4.0e-4, 1.0, 5.0, 50.0, WATER_VISCOSITY_10C_PA_S)
        .expect("doubled aperture discharge");
    let ratio = q2 / q1;
    let rel = (ratio - 8.0).abs() / 8.0;
    assert!(
        rel <= 1.0e-12,
        "doubling aperture gave ratio {ratio:.15} (rel {rel:.3e})"
    );

    // Verify GroundwaterSim initializes cubic-law fracture apertures cleanly.
    let sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("karst cubic sim");
    assert!(sim.conduit_aperture_at(0, 0).unwrap() > 0.0);
}

/// Limestone wall retreat rate `F · M_CaCO₃ / ρ_calcite` for dissolution flux
/// `F = 1e-6 mol m⁻² s⁻¹`, `M = 100.09 g/mol`, `ρ = 2710 kg/m³` matches
/// `1.166 mm/yr` within `±1e-3` relative error.
#[test]
fn wall_retreat_from_flux() {
    let retreat = wall_retreat_mm_per_yr(1.0e-6);
    let expected = 1.166;
    let rel = (retreat - expected).abs() / expected;
    assert!(
        rel <= 1.0e-3,
        "wall retreat {retreat:.6} mm/yr vs {expected:.3} mm/yr (rel {rel:.3e})"
    );
    let retreat_m_s = wall_retreat_m_per_s(1.0e-6);
    assert!((retreat_m_s * SECONDS_PER_YEAR * 1000.0 - retreat).abs() <= 1.0e-12);

    // Verify wall retreat widens karst conduits when GroundwaterSim steps in time.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("retreat sim");
    let a0 = sim.conduit_aperture_at(0, 0).unwrap();
    sim.step(Seconds(100.0 * SECONDS_PER_YEAR));
    assert!(sim.conduit_aperture_at(0, 0).unwrap() > a0);
}

/// Two-regime Dreybrodt–Palmer dissolution kinetics near saturation: at
/// `c = 0.9 c_eq` (the fourth-order switch threshold), `F / k_n` equals
/// `(1 − 0.9)^4 = 1.0e-4` within `±1e-12` relative error, and vanishes at
/// saturation (`c >= c_eq`).
#[test]
fn fourth_order_kinetics_slow_near_saturation() {
    let kin = DissolutionKinetics::default();
    let f = kin.flux_mol_m2_s(0.9 * 2.0, 2.0);
    let normalized = f / kin.kn;
    let expected = 1.0e-4;
    let rel = (normalized - expected).abs() / expected;
    assert!(
        rel <= 1.0e-12,
        "F / k_n at c = 0.9 c_eq was {normalized:.15e}, expected {expected:.15e}"
    );
    assert_eq!(kin.flux_mol_m2_s(2.0, 2.0), 0.0);
    assert_eq!(kin.flux_mol_m2_s(2.5, 2.0), 0.0);

    // Verify composed GroundwaterSim remains finite and bounded under near-saturation stepping.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("kinetics sim");
    sim.step(Seconds(10.0 * SECONDS_PER_YEAR));
    assert!(sim.conduit_aperture_at(0, 0).unwrap().is_finite());
}

/// Seeded 2D karst fracture network dissolving over 10,000 years under an
/// imposed hydraulic gradient: positive cubic-law feedback triggers conduit
/// breakthrough with outlet flow gain `>= 1000×`.
#[test]
fn karst_breakthrough_flow_gain() {
    let mut rng = Rng::new(7);
    let mut net = KarstNetwork::new(KarstConfig::default(), &mut rng).expect("karst network");
    net.step_years(10_000.0).expect("10 kyr karst dissolution");
    assert!(
        net.flow_gain() >= 1000.0,
        "expected karst breakthrough flow gain >= 1000, got {:.2}",
        net.flow_gain()
    );
    assert!(
        net.breakthrough_year().is_some(),
        "expected recorded breakthrough year once flow gain >= 1000"
    );

    // Confirm composed GroundwaterSim exposes evolving conduit apertures via conduit_aperture_at.
    let mut sim = GroundwaterSim::new(GroundwaterConfig {
        seed: 7,
        ..GroundwaterConfig::default()
    })
    .expect("karst GroundwaterSim");
    let a0 = sim.conduit_aperture_at(0, 0).expect("initial aperture");
    sim.step(Seconds(500.0 * SECONDS_PER_YEAR));
    assert!(sim.conduit_aperture_at(0, 0).unwrap() > a0);
}

/// Dreybrodt thin-film stalagmite growth rate for `α = 2e-5 cm/s` (`2e-7 m/s`)
/// and supersaturation `c − c_eq = 0.5 mmol/L` (`0.5 mol/m³`) matches
/// `0.1166 mm/yr` within `±1e-3` relative error.
#[test]
fn stalagmite_growth_rate() {
    let rate = deposition_rate_mm_per_yr(2.0e-7, 0.5);
    let expected = 0.1166;
    let rel = (rate - expected).abs() / expected;
    assert!(
        rel <= 1.0e-3,
        "stalagmite growth rate {rate:.6} mm/yr vs {expected:.4} mm/yr (rel {rel:.3e})"
    );

    let rate_m_s = deposition_rate_m_per_s(2.0e-7, 0.5);
    assert!((rate_m_s * SECONDS_PER_YEAR * 1000.0 - rate).abs() <= 1.0e-12);
    let alpha_10c = dreybrodt_alpha_m_s(10.0, 1.0e-4).expect("alpha at 10 C");
    assert!((alpha_10c - 2.0e-7).abs() / 2.0e-7 <= 1.0e-12);

    // Verify composed GroundwaterSim grows its speleothem site at realistic ~0.1 mm/yr scale.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("speleothem sim");
    sim.step(Seconds(100.0 * SECONDS_PER_YEAR));
    let site = sim.speleothem(0).unwrap();
    assert!(site.growth_rate_mm_yr() > 0.0 && site.stalagmite_height_m() > 0.0);
}

/// When cave air `P_CO₂` equals or exceeds soil `P_CO₂`, incoming drip water
/// cannot degas `CO₂`, so calcite deposition is identically `0` (`±1e-15`).
#[test]
fn no_growth_when_cave_pco2_matches_soil() {
    let mut site = SpeleothemSite::new(SpeleothemConfig {
        soil_pco2_atm: 0.015,
        cave_pco2_atm: 0.015,
        ..SpeleothemConfig::default()
    })
    .expect("matched pCO2 site");
    site.step_years(5_000.0).expect("5 kyr step");
    assert!((site.growth_rate_mm_yr() - 0.0).abs() <= 1.0e-15);
    assert!((site.stalactite_length_m() - 0.0).abs() <= 1.0e-15);
    assert!((site.stalagmite_height_m() - 0.0).abs() <= 1.0e-15);

    // Confirm composed GroundwaterSim also deposits nothing when cave and soil pCO2 match.
    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("matched pCO2 sim");
    sim.apply(GroundwaterInput::SetPco2 {
        soil_atm: 0.015,
        cave_atm: 0.015,
    });
    sim.step(Seconds(5_000.0 * SECONDS_PER_YEAR));
    let sim_site = sim.speleothem(0).unwrap();
    assert!(sim_site.growth_rate_mm_yr().abs() <= 1.0e-15);
    assert!(sim_site.stalagmite_height_m().abs() <= 1.0e-15);
}

/// Deterministic `Simulation` + `Snapshot` replay: stepping `GroundwaterSim`,
/// saving a snapshot, stepping further, restoring the snapshot, and replaying
/// produces a bit-exact `0` hash difference.
#[test]
fn groundwater_deterministic_replay() {
    let mut cfg = GroundwaterConfig::default();
    cfg.aquifer.nx = 12;
    cfg.aquifer.ny = 6;
    let mut sim = GroundwaterSim::new(cfg).expect("composed GroundwaterSim");
    sim.aquifer_mut().set_left_head(24.0).unwrap();
    sim.aquifer_mut().set_right_head(12.0).unwrap();
    sim.apply(GroundwaterInput::SetUniformRecharge(1.5e-8));
    sim.step(Seconds(500.0 * SECONDS_PER_YEAR));

    let snap = sim.snapshot();
    sim.apply(GroundwaterInput::SetPco2 {
        soil_atm: 0.025,
        cave_atm: 0.0005,
    });
    sim.step(Seconds(1_500.0 * SECONDS_PER_YEAR));
    let hash_after_first_run = sim.state_hash();

    sim.restore(&snap);
    sim.apply(GroundwaterInput::SetPco2 {
        soil_atm: 0.025,
        cave_atm: 0.0005,
    });
    sim.step(Seconds(1_500.0 * SECONDS_PER_YEAR));
    let hash_after_replay = sim.state_hash();

    assert_eq!(
        hash_after_first_run ^ hash_after_replay,
        0,
        "snapshot restore + replay must match bit-for-bit"
    );
    assert!(sim.head_at(6, 3).is_some());
    assert!(sim.water_table_at(6, 3).is_some());
    assert!(sim.conduit_aperture_at(0, 0).is_some());
    assert!(sim.speleothem(0).is_some());
}

/// Advisory performance regression guard: solving a 256×256 steady-state Darcy
/// aquifer stays within a machine-independent same-run ratio against
/// `throughput_reference_work_loop` across interleaved rounds.
///
/// Reference iterations (`1_500_000`) are sized to ~64% of one 256×256 solve
/// (~17.7 ms vs ~27.5 ms on 2.20 GHz Broadwell x86_64) across 5 interleaved
/// rounds so parallel test contention lands evenly on both sides.
/// Measured x86_64 baseline: ~1.54× (`MAX_RATIO = 3.5`, ~2.3× headroom).
#[test]
#[ignore = "same_run_ratio"]
fn aquifer_256x256_steady_solve() {
    let n = 256;
    let mut cfg = AquiferConfig::new(
        n,
        n,
        10.0,
        AquiferMode::Confined { thickness_m: 20.0 },
        1.0e-4,
    );
    cfg.solver = SolverMethod::Auto;
    let mut aq = Aquifer::new(cfg).expect("256x256 aquifer");
    aq.set_left_head(30.0).unwrap();
    aq.set_right_head(10.0).unwrap();
    aq.set_uniform_recharge(1.0e-8).unwrap();
    aq.add_well(Well::new(n / 2, n / 2, 0.01, 0.2).unwrap())
        .unwrap();

    // Warm-up solve, then measure interleaved solves from perturbed well rates.
    aq.solve_steady().expect("warm-up solve");
    const ROUNDS: usize = 5;
    const REF_ITERS: u32 = 1_500_000;
    // Measured on Broadwell x86_64 (~1.54× median; ~27.5 ms vs ~17.7 ms ref);
    // 3.5× gives ~2.3× headroom across x86_64/ARM and parallel CI load.
    const MAX_RATIO: f64 = 3.5;

    let mut round = 0usize;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            aq.set_well_rate(
                simbiguity_groundwater::WellId(0),
                0.01 + (round as f64) * 1.0e-4,
            )
            .unwrap();
            round += 1;
            aq.solve_steady().expect("steady 256x256 solve");
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    let mid_h = aq.head_at(n / 2, n / 2).expect("256x256 well-cell head");
    assert!(mid_h.is_finite() && mid_h > 0.0 && mid_h < 30.0);
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "aquifer_256x256_steady_solve",
    ) {
        panic!("{msg}");
    }
}

/// Peaceman equivalent radius and borehole head conversion match analytical
/// formulas and reject invalid parameters cleanly.
#[test]
fn peaceman_borehole_and_transient_stepping() {
    let r0 = peaceman_radius(10.0, 10.0).expect("square block r0");
    assert!((r0 - 1.979_898_987_322).abs() <= 1.0e-9);
    let hw = borehole_head(25.0, 0.01, 2.0e-3, 0.15, 10.0, 10.0).expect("borehole head");
    assert!(hw < 25.0);

    // Harmonic mean edge cases.
    assert_eq!(harmonic_mean(0.0, 5.0), 0.0);
    assert!((harmonic_mean(2.0, 6.0) - 3.0).abs() <= 1.0e-14);

    // Backward-Euler transient step relaxes monotonically toward steady state.
    let mut cfg = AquiferConfig::new(
        11,
        1,
        20.0,
        AquiferMode::Confined { thickness_m: 10.0 },
        1.0e-4,
    );
    cfg.initial_head_m = 10.0;
    cfg.storativity = 1.0e-3;
    let mut aq = Aquifer::new(cfg).unwrap();
    aq.set_left_head(20.0).unwrap();
    aq.set_right_head(10.0).unwrap();
    aq.step_transient(86_400.0).expect("1-day transient step");
    let h_mid = aq.head_at(5, 0).unwrap();
    assert!(
        h_mid > 10.0 && h_mid < 15.0,
        "transient midpoint head {h_mid} should lie strictly between initial 10 m and steady 15 m"
    );

    // Validation errors and Display formatting.
    let err = Aquifer::new(AquiferConfig::new(
        1,
        1,
        10.0,
        AquiferMode::Unconfined,
        1e-4,
    ))
    .expect_err("nx < 2 rejected");
    assert!(matches!(
        err,
        GroundwaterError::InvalidGridSize { nx: 1, ny: 1 }
    ));
    assert!(!format!("{err}").is_empty());
    assert!(matches!(
        DissolutionKinetics::new(1e-7, 1e-4, 1.5),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
}

/// Heterogeneous conductivity setters, base elevation, cell recharge, well
/// clearing, spring outflow queries, and `WaterBalance::from_flows` closure.
#[test]
fn aquifer_heterogeneous_controls_and_spring_accounting() {
    let mut cfg = AquiferConfig::new(8, 4, 20.0, AquiferMode::Unconfined, 1.0e-5);
    cfg.initial_head_m = 16.0;
    let mut aq = Aquifer::new(cfg).expect("heterogeneous aquifer");
    aq.set_conductivity(3, 2, 4.0e-5)
        .expect("cell conductivity");
    let field = vec![2.0e-6; 32];
    aq.set_conductivity_field(&field).expect("full K field");
    aq.set_base_elevation(2, 1, 1.5).expect("base elevation");
    aq.set_recharge(4, 2, 3.0e-8).expect("cell recharge");
    for r in 0..4 {
        aq.set_fixed_head(7, r, Some(10.0)).expect("outlet head");
        for c in 0..7 {
            aq.set_ground_surface(c, r, Some(10.2 + (7 - c) as f64 * 0.6))
                .expect("surface");
        }
    }
    aq.set_uniform_recharge(8.0e-8).expect("rain");
    aq.add_well(Well::new(2, 2, 1.0e-4, 0.2).unwrap()).unwrap();
    aq.clear_wells();
    assert!(aq.wells().is_empty());
    aq.solve_steady().expect("heterogeneous steady solve");
    assert!(!aq.spring_outflows().is_empty());

    let wb = WaterBalance::from_flows(2.0, 0.5, 0.5, 1.0);
    assert!(wb.residual_m3_s.abs() <= 1.0e-15);
    assert!(wb.relative_error <= 1.0e-15);

    let scaled = DissolutionKinetics::default()
        .with_rate_scale(2.5)
        .expect("rate scale");
    let f_base = DissolutionKinetics::default().flux_mol_m2_s(0.5, 2.0);
    let f_scaled = scaled.flux_mol_m2_s(0.5, 2.0);
    assert!((f_scaled - 2.5 * f_base).abs() <= 1.0e-15);
}

/// Karst fracture network accessors, soil P_CO2 updates, speleothem lathe
/// profiles, drip-interval updates, and `GroundwaterSim` mutators.
#[test]
fn karst_speleothem_and_sim_accessors_work_end_to_end() {
    let mut rng = Rng::new(19);
    let mut karst = KarstNetwork::new(KarstConfig::default(), &mut rng).expect("karst");
    let q0 = karst.initial_outlet_discharge();
    assert!(q0 > 0.0);
    assert!((karst.outlet_discharge() - q0).abs() <= 1.0e-15);
    let ceq_before = karst.equilibrium_ca_mol_m3();
    karst.set_soil_pco2(0.01).expect("lower soil pCO2");
    assert!(karst.equilibrium_ca_mol_m3() < ceq_before);
    karst.step_years(200.0).expect("200 yr karst");
    assert_eq!(karst.node_heads().len(), karst.nx() * karst.ny());
    assert_eq!(karst.node_ca_mol_m3().len(), karst.nx() * karst.ny());
    assert!(karst.max_aperture() >= karst.config().initial_aperture_m * 0.5);
    assert!(karst.aperture_at(0, 0).is_some());

    let mut site = SpeleothemSite::new(SpeleothemConfig::default()).expect("site");
    site.set_drip_interval(20.0).expect("drip interval");
    site.step_years(2_000.0).expect("2 kyr growth");
    assert!(site.stalagmite_radius_m() > 0.0);
    assert!(site.stalactite_profile().len() >= 3);
    assert!(site.stalagmite_profile().len() >= 3);

    let mut sim = GroundwaterSim::new(GroundwaterConfig::default()).expect("sim");
    sim.aquifer_mut().set_left_head(20.0).unwrap();
    sim.aquifer_mut().set_right_head(10.0).unwrap();
    sim.karst_mut().set_soil_pco2(0.025).unwrap();
    sim.speleothem_mut(0)
        .unwrap()
        .set_drip_interval(25.0)
        .unwrap();
    sim.step(Seconds(100.0 * SECONDS_PER_YEAR));
    assert!(sim.spring_discharge() >= 0.0);
}
