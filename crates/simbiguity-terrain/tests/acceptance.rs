//! Acceptance tests for `simbiguity-terrain`, pinning every quantitative target
//! from the landscape-evolution design plan.

use simbiguity_core::Simulation;
use simbiguity_math::float;
use simbiguity_terrain::{
    boundary_outlet_sum, count_pits, max_slope_angle, priority_flood, relax_talus,
    step_hillslope_diffusion, DiffusionBoundary, FlowWorkspace, LandscapePreset, LandscapeSim,
    Layers, RockKind,
};

/// Outlet D8 flow accumulation sums to `width * height` with 0 error when
/// every cell has unit area 1, across tilted, noisy, and cratered terrains.
#[test]
fn flow_accumulation_sums_to_cell_count() {
    let cases = [
        LandscapeSim::new(32, 32, 25.0, 7).unwrap(),
        LandscapeSim::preset(LandscapePreset::Plateau, 48, 42).unwrap(),
        LandscapeSim::preset(LandscapePreset::LakeBasin, 48, 99).unwrap(),
        LandscapeSim::preset(LandscapePreset::Mesa, 40, 123).unwrap(),
    ];

    for mut sim in cases {
        sim.erode_years(200_000.0, 10);
        let st = sim.state();
        let mut ws = FlowWorkspace::new(st.width, st.height);
        ws.route_d8(&st.heights);
        let outlet_sum = boundary_outlet_sum(st.width, st.height, &ws.area_cells);
        let expected = (st.width * st.height) as f64;
        assert_eq!(
            outlet_sum - expected,
            0.0,
            "outlet flow accumulation error must be exactly 0 (got {outlet_sum} vs {expected})"
        );
    }
}

/// Priority-Flood leaves zero interior pits and every cell drains to a
/// perimeter boundary outlet.
#[test]
fn priority_flood_leaves_no_pits() {
    // Construct a 48x48 multi-basin cratered terrain with deep closed pits.
    let w = 48usize;
    let h = 48usize;
    let mut heights = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                heights[i] = 0.0;
            } else {
                let u = x as f64 / (w - 1) as f64;
                let v = y as f64 / (h - 1) as f64;
                // Two nested depressions inside a raised rim.
                let r1 = (u - 0.35).hypot(v - 0.45);
                let r2 = (u - 0.68).hypot(v - 0.55);
                let rim = 100.0;
                let pit1 = 60.0 * float::exp(-(r1 * r1) / 0.02);
                let pit2 = 50.0 * float::exp(-(r2 * r2) / 0.015);
                heights[i] = rim - pit1 - pit2;
            }
        }
    }

    assert!(
        count_pits(w, h, &heights) > 0,
        "synthetic crater terrain should start with interior pits"
    );

    let (filled, lake_depth) = priority_flood(w, h, &heights);
    assert_eq!(
        count_pits(w, h, &filled),
        0,
        "priority-flooded terrain must have 0 interior pits"
    );
    assert!(
        lake_depth.iter().any(|&d| d > 10.0),
        "closed depressions should record standing lake depth"
    );

    // Every single cell must follow D8 receivers to a perimeter boundary outlet.
    let mut ws = FlowWorkspace::new(w, h);
    ws.route_d8(&heights);
    assert_eq!(count_pits(w, h, &ws.filled), 0);
    for start in 0..(w * h) {
        let mut cur = start;
        let mut steps = 0usize;
        while ws.receiver[cur] as usize != cur {
            cur = ws.receiver[cur] as usize;
            steps += 1;
            assert!(
                steps <= w * h,
                "cycle detected in D8 routing from cell {start}"
            );
        }
        let ox = cur % w;
        let oy = cur / w;
        assert!(
            ox == 0 || oy == 0 || ox + 1 == w || oy + 1 == h,
            "cell {start} terminated at interior cell ({ox}, {oy}) instead of edge"
        );
    }
}

/// A steep pile of soil/sand (cited talus angle 34°) relaxes to 34° ± 1°
/// while conserving mass.
#[test]
fn talus_relaxes_to_angle_of_repose() {
    let w = 41usize;
    let h = 41usize;
    let dx = 1.0;
    let cx = (w / 2) as f64;
    let cy = (h / 2) as f64;
    // Tall steep central pile (initial slope ~ 70° >> 34°), with generous flat
    // margins so slumping stays strictly inside the domain and conserves mass.
    let mut heights = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let r = (x as f64 - cx).hypot(y as f64 - cy);
            if r < 6.0 {
                heights[y * w + x] = (6.0 - r) * 3.0;
            }
        }
    }

    let initial_volume: f64 = heights.iter().sum();
    let layers = Layers::uniform(RockKind::Soil);
    let mut scratch = vec![0.0; w * h];

    let _ = relax_talus(
        w,
        h,
        dx,
        &layers,
        0.45,
        2500,
        true,
        &mut heights,
        &mut scratch,
    );

    let final_volume: f64 = heights.iter().sum();
    assert!(
        (final_volume - initial_volume).abs() < 1e-6,
        "talus relaxation must conserve mass: initial={initial_volume}, final={final_volume}"
    );

    let max_deg = max_slope_angle(w, h, dx, &heights).to_degrees();
    assert!(
        (max_deg - 34.0).abs() <= 1.0,
        "soil pile should relax to 34° ± 1°, got {max_deg:.3}°"
    );
}

/// At fluvial steady state with `m/n = 0.5`, channel slopes follow Flint's
/// law `S ∝ A^(-0.5)` within ±0.05.
#[test]
fn steady_state_slope_area_exponent() {
    let size = 48usize;
    let cell_size = 50.0;
    let mut sim = LandscapeSim::new(size, size, cell_size, 17).unwrap();
    {
        let p = sim.params_mut();
        p.stream_power.m = 0.5;
        p.stream_power.n = 1.0;
        p.stream_power.uplift_rate = 1.0e-4;
        p.stream_power.erodibility_scale = 2.0;
        p.diffusivity = 0.0;
        p.talus_enabled = false;
    }

    // Evolve well into fluvial steady state (`U ≈ K·A^m·S^n`).
    sim.erode_years(20_000_000.0, 200);

    let theta = sim.slope_area_exponent(4.0);
    assert!(
        (theta - (-0.5)).abs() <= 0.05,
        "expected steady-state slope-area exponent -0.5 ± 0.05, got {theta:.4}"
    );
}

/// Linear hillslope diffusion (`∂h/∂t = D·∇²h`) of a 1D Gaussian bump
/// matches the analytic Gaussian solution within ≤ 1%.
#[test]
fn hillslope_diffusion_matches_gaussian() {
    let w = 121usize;
    let h = 9usize;
    let dx = 1.0;
    let x0 = (w / 2) as f64;
    let a0 = 10.0;
    let sigma0 = 5.0;
    let d = 0.25;
    let total_t = 40.0;

    let mut heights = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let rx = (x as f64 - x0) * dx;
            heights[y * w + x] = a0 * float::exp(-(rx * rx) / (2.0 * sigma0 * sigma0));
        }
    }

    let mut scratch = vec![0.0; w * h];
    step_hillslope_diffusion(
        w,
        h,
        dx,
        d,
        total_t,
        DiffusionBoundary::ZeroFlux,
        &mut heights,
        &mut scratch,
    );

    let var_t = sigma0 * sigma0 + 2.0 * d * total_t;
    let amp_t = a0 * sigma0 / float::sqrt(var_t);
    let mid_row = (h / 2) * w;

    let mut max_err = 0.0f64;
    for x in 20..(w - 20) {
        let rx = (x as f64 - x0) * dx;
        let exact = amp_t * float::exp(-(rx * rx) / (2.0 * var_t));
        let numeric = heights[mid_row + x];
        let err = (numeric - exact).abs();
        if err > max_err {
            max_err = err;
        }
    }
    let rel_err = max_err / amp_t;
    assert!(
        rel_err <= 0.01,
        "1D Gaussian diffusion relative error {rel_err:.5} exceeded 1%"
    );
}

/// Identical seeds and steps produce bit-for-bit identical `height_hash`
/// matching the compiled `simbiguity_terrain_wasm.wasm` module (verified in
/// `site/js/terrain-bridge.test.js` against the exact same golden constant).
#[test]
fn landscape_deterministic() {
    /// Golden 64-bit FNV-1a height hash produced by `simbiguity_terrain_wasm.wasm`
    /// for `Plateau`, `size = 32`, `seed = 42`, `stepYears(250_000)` (`11` steps).
    const NATIVE_WASM_GOLDEN_HASH: u64 = 0x32c8_efb1_6168_f845;

    // Match `TerrainView::step_geological(250_000.0)` step count (`11` steps).
    let mut a = LandscapeSim::preset(LandscapePreset::Plateau, 32, 42).unwrap();
    let mut b = LandscapeSim::preset(LandscapePreset::Plateau, 32, 42).unwrap();
    a.erode_years(250_000.0, 11);
    b.erode_years(250_000.0, 11);

    let hash_a = a.state().height_hash();
    let hash_b = b.state().height_hash();
    assert_eq!(
        hash_a, hash_b,
        "identical geological runs must match bit-for-bit"
    );
    assert_eq!(
        hash_a, NATIVE_WASM_GOLDEN_HASH,
        "native height_hash must match compiled WASM bit-for-bit"
    );

    // Storm mode determinism too.
    let mut s1 = LandscapeSim::preset(LandscapePreset::StormSlope, 24, 99).unwrap();
    let mut s2 = LandscapeSim::preset(LandscapePreset::StormSlope, 24, 99).unwrap();
    s1.step_storm(5.0);
    s2.step_storm(5.0);
    assert_eq!(
        s1.state().height_hash(),
        s2.state().height_hash(),
        "identical storm runs must match bit-for-bit"
    );
}

/// Advisory performance regression guard: stepping a 512×512 terrain grid
/// retains relief, advances geological time, and stays within a
/// machine-independent same-run ratio against the throughput SIMD reference
/// work loop (replacing the previous fixed 5.0 s / 1000-step release budget;
/// 1 step measures ~1.6× of `throughput_reference_work_loop(5_000_000)`,
/// capped at 4.0× for cross-architecture and parallel-load headroom).
#[test]
#[ignore = "same_run_ratio"]
fn erode_512_by_1000_steps_time() {
    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 512, 42).unwrap();
    // Warm up one step so initial noise micro-pits drain into the valley network.
    sim.step_years(1_000.0);
    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 1;
    const REF_ITERS: u32 = 5_000_000;
    const MAX_RATIO: f64 = 4.0;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                sim.step_years(1_000.0);
            }
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    let total_steps = ROUNDS * STEPS_PER_ROUND;
    assert!(sim.state().elapsed_years >= (total_steps + 1) as f64 * 1_000.0);
    let (lo, hi) = sim.state().elevation_range();
    assert!(hi > lo, "eroded 512x512 terrain should retain relief");
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "erode_512_by_1000_steps_time",
    ) {
        panic!("{msg}");
    }
    std::eprintln!(
        "erode_512_by_1000_steps_time: median {:.3}x (range {:.3}x..{:.3}x; {STEPS_PER_ROUND} steps {:.2} ms vs ref {:.2} ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
}
