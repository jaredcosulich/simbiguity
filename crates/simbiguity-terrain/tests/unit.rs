//! Unit tests covering `Heightfield`, `Layers`, `LandscapePreset`,
//! `Simulation` / `Snapshot` contracts, MFD flow, and storm pipe erosion.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_terrain::{
    compute_mfd_accumulation, flow::d8_distance_factor, measure_slope_area_exponent, noise,
    step_stream_power, EvolutionMode, FlowWorkspace, Heightfield, LandscapeInput, LandscapeParams,
    LandscapePreset, LandscapeSim, Layers, PipeState, RockKind, RockLayer, StormParams,
    StreamPowerParams, TerrainError, SECONDS_PER_YEAR,
};

/// Validates grid size and cell_size checks, clamped accessors, range queries,
/// and canonical `-0.0` / `+0.0` height hashing.
#[test]
fn heightfield_validation_and_accessors() {
    assert_eq!(
        Heightfield::new(2, 10, 1.0),
        Err(TerrainError::InvalidGridSize)
    );
    assert_eq!(
        Heightfield::new(10, 2, 1.0),
        Err(TerrainError::InvalidGridSize)
    );
    assert_eq!(
        Heightfield::new(8, 8, 0.0),
        Err(TerrainError::InvalidParameter("cell_size"))
    );
    assert_eq!(
        Heightfield::new(8, 8, f64::NAN),
        Err(TerrainError::InvalidParameter("cell_size"))
    );

    let mut hf = Heightfield::new(4, 4, 10.0).unwrap();
    assert_eq!(hf.len(), 16);
    assert!(!hf.is_empty());
    hf.heights[5] = 42.0;
    hf.heights[0] = -0.0;
    assert_eq!(hf.get(1, 1), 42.0);
    assert_eq!(hf.get(99, 99), 0.0);
    assert_eq!(hf.elevation_range(), (0.0, 42.0));

    // -0.0 and +0.0 hash identically.
    let h_neg_zero = hf.height_hash();
    hf.heights[0] = 0.0;
    assert_eq!(hf.height_hash(), h_neg_zero);
}

/// Rejects empty strata, non-rock materials, and out-of-range overrides, and
/// verifies catalog erodibility ordering between hard granite and soft soil.
#[test]
fn layers_validation_and_catalog_ordering() {
    assert!(matches!(
        Layers::new(vec![]),
        Err(TerrainError::EmptyLayers)
    ));
    assert!(matches!(
        RockLayer::from_material_id("oak", 50.0),
        Err(TerrainError::UnknownRock)
    ));
    assert!(matches!(
        RockLayer::from_catalog(RockKind::Granite, 50.0).with_erodibility(-1.0),
        Err(TerrainError::InvalidParameter("erodibility"))
    ));
    assert!(matches!(
        RockLayer::from_catalog(RockKind::Granite, 50.0).with_talus_angle(0.0),
        Err(TerrainError::InvalidParameter("talus_angle"))
    ));

    let stack = Layers::sedimentary_stack();
    assert_eq!(stack.strata().len(), 4);
    assert_eq!(stack.at_elevation(10.0).0, RockKind::Granite.code());
    assert_eq!(stack.at_elevation(500.0).0, RockKind::Soil.code());

    // Granite is far harder than soil.
    let granite = RockLayer::from_catalog(RockKind::Granite, f64::INFINITY);
    let soil = RockLayer::from_catalog(RockKind::Soil, f64::INFINITY);
    assert!(granite.erodibility < soil.erodibility * 0.1);
}

/// Verifies that Plateau, Mesa, LakeBasin, and StormSlope each produce their
/// characteristic geomorphological signatures without NaNs or negative depths.
#[test]
fn all_four_presets_demonstrate_their_geomorphology() {
    // 1. Plateau carves branching drainage network with relief.
    let mut plateau = LandscapeSim::preset(LandscapePreset::Plateau, 48, 42).unwrap();
    let h0 = plateau.state().height_hash();
    plateau.erode_years(500_000.0, 20);
    plateau.refresh_masks();
    assert_ne!(plateau.state().height_hash(), h0);
    assert!(
        plateau.state().max_flow_area()
            > plateau.state().cell_size * plateau.state().cell_size * 20.0
    );

    // 2. Mesa preserves hard granite caprock while eroding soft lower strata.
    let mut mesa = LandscapeSim::preset(LandscapePreset::Mesa, 48, 42).unwrap();
    mesa.erode_years(500_000.0, 20);
    let st = mesa.state();
    let granite_cells = st
        .layer_index
        .iter()
        .filter(|&&c| c == RockKind::Granite.code())
        .count();
    let soft_cells = st
        .layer_index
        .iter()
        .filter(|&&c| c == RockKind::Sandstone.code() || c == RockKind::Soil.code())
        .count();
    assert!(granite_cells > 20, "mesa should retain granite caprock");
    assert!(soft_cells > 20, "mesa should expose eroded soft flanks");

    // 3. LakeBasin starts with a deep standing alpine lake that overflows its
    // spillway notch and incises an outlet canyon as it evolves.
    let mut basin = LandscapeSim::preset(LandscapePreset::LakeBasin, 48, 42).unwrap();
    let initial_lake_cells = basin.state().lake_cell_count();
    let initial_basin_hash = basin.state().height_hash();
    assert!(
        initial_lake_cells > 30,
        "lake basin should fill with a standing lake before draining (got {initial_lake_cells})"
    );
    basin.erode_years(200_000.0, 12);
    assert_ne!(
        basin.state().height_hash(),
        initial_basin_hash,
        "lake basin spillway and flanks should evolve under overflow incision"
    );

    // 4. StormSlope carves gullies with strictly non-negative water and sediment.
    let mut storm = LandscapeSim::preset(LandscapePreset::StormSlope, 32, 42).unwrap();
    let sh0 = storm.state().height_hash();
    storm.step_storm(20.0);
    let sst = storm.state();
    assert_ne!(sst.height_hash(), sh0);
    assert!(sst.water_depth.iter().all(|&w| w >= 0.0 && w.is_finite()));
    assert!(sst.sediment.iter().all(|&s| s >= 0.0 && s.is_finite()));
    assert!(sst.water_depth.iter().any(|&w| w > 0.001));
    assert!(sst.sediment.iter().any(|&s| s > 1e-4));
}

/// Exercises `Simulation::apply`, `Simulation::step` in both geological and
/// storm modes, and bit-exact `Snapshot::snapshot` / `restore`.
#[test]
fn simulation_apply_step_and_snapshot_contract() {
    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 24, 5).unwrap();
    let snap = sim.snapshot();

    // Apply all input variants (plus invalid values that must be ignored).
    sim.apply(LandscapeInput::SetUpliftRate(2e-4));
    sim.apply(LandscapeInput::SetUpliftRate(f64::NAN));
    assert_eq!(sim.params().stream_power.uplift_rate, 2e-4);

    sim.apply(LandscapeInput::SetDiffusivity(0.08));
    sim.apply(LandscapeInput::SetDiffusivity(-1.0));
    assert_eq!(sim.params().diffusivity, 0.08);

    sim.apply(LandscapeInput::SetErodibilityScale(1.5));
    sim.apply(LandscapeInput::SetRainRate(0.02));
    assert_eq!(sim.params().stream_power.erodibility_scale, 1.5);
    assert_eq!(sim.params().storm.rain_rate, 0.02);

    // Stepping via Simulation::step in Geological mode advances elapsed_years.
    sim.step(Seconds(SECONDS_PER_YEAR * 1000.0));
    assert!((sim.state().elapsed_years - 1000.0).abs() < 1e-6);

    // Switching to Storm mode advances elapsed_storm_seconds.
    sim.apply(LandscapeInput::SetMode(EvolutionMode::Storm));
    sim.step(Seconds(1.5));
    assert!((sim.state().elapsed_storm_seconds - 1.5).abs() < 1e-9);

    // Restore brings back bit-exact initial state.
    sim.restore(&snap);
    assert_eq!(sim.state().height_hash(), snap.state().height_hash());
    assert_eq!(sim.state().elapsed_years, 0.0);
    assert_eq!(sim.state().elapsed_storm_seconds, 0.0);
}

/// Verifies Freeman MFD accumulation routes downhill and conserves total
/// contributing cell count across the perimeter boundary.
#[test]
fn mfd_accumulation_distributes_downhill_and_conserves_total_cells() {
    let w = 16usize;
    let h = 16usize;
    let mut filled = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let cx = x as f64 - 7.5;
            let cy = y as f64 - 7.5;
            filled[y * w + x] = (100.0 - (cx * cx + cy * cy)).max(0.0);
        }
    }
    let mut out = vec![0.0; w * h];
    compute_mfd_accumulation(w, h, &filled, 1.1, &mut out);

    // Sum of all boundary cell accumulations equals total cell count.
    let mut edge_sum = 0.0;
    for y in 0..h {
        for x in 0..w {
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                edge_sum += out[y * w + x];
            }
        }
    }
    assert!(
        (edge_sum - (w * h) as f64).abs() < 1e-6,
        "MFD boundary sum should equal cell count: got {edge_sum}"
    );
}

/// Ensures zero-dt pipe steps are no-ops and `PipeState::clear` zeroes all
/// stored fluxes and velocities.
#[test]
fn pipe_state_clear_and_zero_dt_noop() {
    let mut pipe = PipeState::new(16);
    let layers = Layers::uniform(RockKind::Sandstone);
    let mut h = vec![10.0; 16];
    let mut w = vec![0.0; 16];
    let mut s = vec![0.0; 16];
    let mut l = vec![0u8; 16];
    pipe.step(
        4,
        4,
        2.0,
        &StormParams::default(),
        &layers,
        &mut h,
        &mut w,
        &mut s,
        &mut l,
        0.0,
    );
    assert!(w.iter().all(|&v| v == 0.0));
    pipe.step(
        4,
        4,
        2.0,
        &StormParams::default(),
        &layers,
        &mut h,
        &mut w,
        &mut s,
        &mut l,
        0.2,
    );
    pipe.clear();
    assert!(pipe.flux_l.iter().all(|&v| v == 0.0));
    assert!(pipe.vel_x.iter().all(|&v| v == 0.0));
}

/// Directly exercises public helpers across noise, layers, flow, stream_power,
/// and LandscapeSim constructors/accessors.
#[test]
fn public_engine_helpers_and_direct_solvers_work() {
    // Noise helpers are deterministic and bounded in [0, 1].
    let h0 = noise::hash_2d(3, -5, 42);
    assert_eq!(h0, noise::hash_2d(3, -5, 42));
    assert!((0.0..1.0).contains(&h0));
    let vn = noise::value_noise_2d(1.25, 2.75, 42);
    let fb = noise::fbm_2d(1.25, 2.75, 4, 42);
    assert!((0.0..=1.0).contains(&vn));
    assert!((0.0..=1.0).contains(&fb));

    // D8 cardinal vs diagonal distance multipliers.
    assert!((d8_distance_factor(0) - core::f64::consts::SQRT_2).abs() < 1e-12);
    assert!((d8_distance_factor(1) - 1.0).abs() < 1e-12);

    // Custom layers, mesa_cap, and erodibility scaling.
    let mut custom = Layers::uniform_custom(RockKind::Sandstone, 2.0e-5, 0.6).unwrap();
    custom.scale_erodibility(2.0).unwrap();
    assert!((custom.strata()[0].erodibility - 4.0e-5).abs() < 1e-12);
    let mesa_layers = Layers::mesa_cap();
    assert_eq!(mesa_layers.strata().len(), 4);

    // LandscapeSim::from_heights, layers_mut, flow_workspace, sync_flow_and_layers,
    // plus direct step_stream_power and measure_slope_area_exponent.
    let size = 12usize;
    let mut heights = vec![0.0; size * size];
    for y in 1..(size - 1) {
        for x in 1..(size - 1) {
            let dx = x.min(size - 1 - x) as f64;
            let dy = y.min(size - 1 - y) as f64;
            heights[y * size + x] = 20.0 * dx.min(dy);
        }
    }
    let mut sim = LandscapeSim::from_heights(
        size,
        size,
        20.0,
        heights.clone(),
        mesa_layers,
        LandscapeParams::default(),
        11,
    )
    .unwrap();
    sim.layers_mut().scale_erodibility(1.5).unwrap();
    sim.sync_flow_and_layers();
    assert_eq!(sim.flow_workspace().width, size);

    let mut ws = FlowWorkspace::new(size, size);
    ws.route_d8(&heights);
    let mut layer_codes = vec![0u8; size * size];
    step_stream_power(
        &mut heights,
        &mut layer_codes,
        &ws,
        &custom,
        20.0,
        &StreamPowerParams::default(),
        None,
        5_000.0,
    );
    ws.route_d8(&heights);
    let theta = measure_slope_area_exponent(&heights, &ws, 20.0, 2.0);
    assert!(theta.is_finite());
}
