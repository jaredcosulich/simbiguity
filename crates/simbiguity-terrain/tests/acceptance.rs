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

/// Golden bit-identity pin: 10 steps of 1 000 years on the 512×512 Plateau
/// preset (seed 42) must produce the exact pre-optimisation 64-bit FNV-1a
/// `height_hash` with 0 differing bits.
#[test]
fn plateau_512_height_hash_unchanged_from_golden() {
    /// Recorded from pre-optimisation `HEAD` (`75a88b905`) for `Plateau`,
    /// `size = 512`, `seed = 42`, `10` × `step_years(1_000.0)`.
    const GOLDEN_512_10_STEPS_HASH: u64 = 0x4a71_7c84_9e26_cf39;

    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 512, 42).unwrap();
    for _ in 0..10 {
        sim.step_years(1_000.0);
    }
    let actual = sim.state().height_hash();
    assert_eq!(
        actual, GOLDEN_512_10_STEPS_HASH,
        "512x512 Plateau 10-step height_hash drifted: got 0x{actual:016x}, expected 0x{GOLDEN_512_10_STEPS_HASH:016x}"
    );
    let st = sim.state();
    let (filled, _) = priority_flood(st.width, st.height, &st.heights);
    assert_eq!(
        count_pits(st.width, st.height, &filled),
        0,
        "eroded 512x512 Plateau must be pit-free after Priority-Flood"
    );
}

/// Target performance acceptance check: a single 1 000-year geological step on
/// the 512×512 Plateau landscape costs at most half of the pre-optimisation
/// ~1.52× baseline (`<= 0.76×` of `throughput_reference_work_loop(5_000_000)`).
#[test]
#[ignore = "same_run_ratio"]
fn erode_512_step_cost_halved() {
    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 512, 42).unwrap();
    sim.step_years(1_000.0);
    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 1;
    const REF_ITERS: u32 = 5_000_000;
    const MAX_RATIO: f64 = 0.76;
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
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "erode_512_step_cost_halved",
    ) {
        panic!("{msg}");
    }
    std::eprintln!(
        "erode_512_step_cost_halved: median {:.3}x (range {:.3}x..{:.3}x; {STEPS_PER_ROUND} steps {:.2} ms vs ref {:.2} ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    let st = sim.state();
    let (filled, _) = priority_flood(st.width, st.height, &st.heights);
    assert_eq!(count_pits(st.width, st.height, &filled), 0);
}

/// Diagnostic stage-timing breakdown for a 512×512 Plateau erosion step
/// (prints p50 milliseconds for routing, flood, stream power, diffusion, and
/// talus relaxation).
#[test]
#[ignore = "diagnostic"]
fn erode_512_stage_timings() {
    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 512, 42).unwrap();
    let warmup = sim.step_years_timed(1_000.0);

    let mut routing_ms = Vec::new();
    let mut flood_ms = Vec::new();
    let mut sp_ms = Vec::new();
    let mut diff_ms = Vec::new();
    let mut talus_ms = Vec::new();
    let mut total_ms = Vec::new();

    for _ in 0..5 {
        let t = sim.step_years_timed(1_000.0);
        let r = t.routing as f64 / 1e6;
        let f = t.flood as f64 / 1e6;
        let sp = t.stream_power as f64 / 1e6;
        let d = t.diffusion as f64 / 1e6;
        let ta = t.talus as f64 / 1e6;
        routing_ms.push(r);
        flood_ms.push(f);
        sp_ms.push(sp);
        diff_ms.push(d);
        talus_ms.push(ta);
        total_ms.push(r + f + sp + d + ta);
    }

    let p50_r = simbiguity_core::timing::median(&routing_ms);
    let p50_f = simbiguity_core::timing::median(&flood_ms);
    let p50_sp = simbiguity_core::timing::median(&sp_ms);
    let p50_d = simbiguity_core::timing::median(&diff_ms);
    let p50_ta = simbiguity_core::timing::median(&talus_ms);
    let p50_tot = simbiguity_core::timing::median(&total_ms);

    std::eprintln!(
        "erode_512_stage_timings warmup: routing={:.2}ms flood={:.2}ms sp={:.2}ms diff={:.2}ms talus={:.2}ms",
        warmup.routing as f64 / 1e6,
        warmup.flood as f64 / 1e6,
        warmup.stream_power as f64 / 1e6,
        warmup.diffusion as f64 / 1e6,
        warmup.talus as f64 / 1e6,
    );
    std::eprintln!(
        "erode_512_stage_timings p50: routing={p50_r:.2}ms flood={p50_f:.2}ms sp={p50_sp:.2}ms diff={p50_d:.2}ms talus={p50_ta:.2}ms total={p50_tot:.2}ms (last_raw_pits={})",
        sim.flow_workspace().last_raw_pits,
    );
    assert!(p50_tot > 0.0);
}

/// Advisory routing-stage acceptance check: combined D8 routing + Priority-Flood
/// stage time (`t.routing + t.flood` from `step_years_timed`) on 512×512 Plateau
/// is at most 50% of the pre-optimisation `HEAD` baseline (`66.52 ms / 57.32 ms`
/// = `1.160x`, so 50% ceiling is `0.580x` of `throughput_reference_work_loop(5_000_000)`).
#[test]
fn erode_512_routing_stage_ms() {
    const BASELINE_ROUTE_FLOOD_RATIO: f64 = 66.52 / 57.32;
    const MAX_HALF_BASELINE_RATIO: f64 = 0.50 * BASELINE_ROUTE_FLOOD_RATIO;
    const REF_ITERS: u32 = 5_000_000;
    const ROUNDS: usize = 5;

    let mut sim = LandscapeSim::preset(LandscapePreset::Plateau, 512, 42).unwrap();
    // Warm up two steps so initial noise micro-pits drain into the valley network.
    sim.step_years(1_000.0);
    sim.step_years(1_000.0);

    let mut ratios = Vec::with_capacity(ROUNDS);
    let mut stage_ms = Vec::with_capacity(ROUNDS);
    for round in 0..ROUNDS {
        let (route_flood_ns, ref_ns) = if round % 2 == 0 {
            let t_ref = std::time::Instant::now();
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
            let r_ns = (t_ref.elapsed().as_nanos() as f64).max(1.0);

            let stages = sim.step_years_timed(1_000.0);
            (stages.routing.saturating_add(stages.flood) as f64, r_ns)
        } else {
            let stages = sim.step_years_timed(1_000.0);
            let rf_ns = stages.routing.saturating_add(stages.flood) as f64;

            let t_ref = std::time::Instant::now();
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
            let r_ns = (t_ref.elapsed().as_nanos() as f64).max(1.0);
            (rf_ns, r_ns)
        };
        assert!(route_flood_ns > 0.0);
        ratios.push(route_flood_ns / ref_ns);
        stage_ms.push(route_flood_ns / 1_000_000.0);
    }

    let p50_ratio = simbiguity_core::timing::median(&ratios);
    let p50_ms = simbiguity_core::timing::median(&stage_ms);
    let pct_of_baseline = 100.0 * (p50_ratio / BASELINE_ROUTE_FLOOD_RATIO);
    if cfg!(not(coverage)) {
        assert!(
            pct_of_baseline <= 50.0,
            "erode_512_routing_stage_ms: p50 route+flood is {pct_of_baseline:.1}% of baseline ({p50_ratio:.3}x, {p50_ms:.2} ms), exceeded 50.0% ceiling ({MAX_HALF_BASELINE_RATIO:.3}x)"
        );
    }
    let st = sim.state();
    let (filled, _) = priority_flood(st.width, st.height, &st.heights);
    assert_eq!(count_pits(st.width, st.height, &filled), 0);
}

/// Local 1-ring post-flood receiver updates match a full steepest-descent D8
/// rescan on `filled` with 0 differing receivers on all four presets (both
/// initially and after geological stepping).
#[test]
fn flood_receivers_match_rescan_on_every_preset() {
    const D8_DX: [isize; 8] = [-1, 0, 1, -1, 1, -1, 0, 1];
    const D8_DY: [isize; 8] = [-1, -1, -1, 0, 0, 1, 1, 1];
    const INV_SQRT_2: f64 = core::f64::consts::FRAC_1_SQRT_2;
    const D8_INV_DIST: [f64; 8] = [
        INV_SQRT_2, 1.0, INV_SQRT_2, 1.0, 1.0, INV_SQRT_2, 1.0, INV_SQRT_2,
    ];

    let full_rescan = |w: usize, h: usize, elev: &[f64]| -> Vec<u32> {
        let mut rec = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                    rec[i] = i as u32;
                    continue;
                }
                let hi = elev[i];
                let mut best_slope = 0.0;
                let mut best_idx = i;
                for k in 0..8 {
                    let nx = (x as isize + D8_DX[k]) as usize;
                    let ny = (y as isize + D8_DY[k]) as usize;
                    let ni = ny * w + nx;
                    let slope = (hi - elev[ni]) * D8_INV_DIST[k];
                    if slope > best_slope {
                        best_slope = slope;
                        best_idx = ni;
                    }
                }
                rec[i] = best_idx as u32;
            }
        }
        rec
    };

    for preset in [
        LandscapePreset::Plateau,
        LandscapePreset::Mesa,
        LandscapePreset::LakeBasin,
        LandscapePreset::StormSlope,
    ] {
        let mut sim = LandscapeSim::preset(preset, 48, 42).unwrap();
        for phase in 0..2 {
            if phase == 1 {
                sim.erode_years(5_000.0, 5);
            }
            let st = sim.state();
            let mut ws = FlowWorkspace::new(st.width, st.height);
            ws.route_d8(&st.heights);

            let (full_filled, _) = priority_flood(st.width, st.height, &st.heights);
            assert_eq!(
                ws.filled, full_filled,
                "preset {preset:?} phase {phase}: routed filled surface differed from standalone priority_flood"
            );

            let expected = full_rescan(st.width, st.height, &ws.filled);
            let differing = ws
                .receiver
                .iter()
                .zip(&expected)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(
                differing, 0,
                "preset {preset:?} phase {phase}: {differing} receivers differed from full D8 rescan"
            );
        }
    }
}

/// Pit-region-restricted Priority-Flood produces bit-identical `filled`,
/// `lake_level`, and `lake_depth` compared to full-grid Priority-Flood on
/// `LakeBasin` and on random noise heightfields.
#[test]
fn region_flood_matches_full_flood_bit_for_bit() {
    let mut grids: Vec<(&str, usize, usize, Vec<f64>)> = Vec::new();

    let mut basin = LandscapeSim::preset(LandscapePreset::LakeBasin, 48, 42).unwrap();
    grids.push((
        "LakeBasin initial",
        basin.state().width,
        basin.state().height,
        basin.state().heights.clone(),
    ));
    basin.erode_years(3_000.0, 3);
    grids.push((
        "LakeBasin eroded",
        basin.state().width,
        basin.state().height,
        basin.state().heights.clone(),
    ));

    // Random noise grids with dense interior pits at multiple seeds/amplitudes.
    for (label, size, seed) in [
        ("noise_32_a", 32usize, 101u64),
        ("noise_48_b", 48usize, 202u64),
        ("noise_48_c", 48usize, 303u64),
    ] {
        let mut rng = simbiguity_core::Rng::new(seed);
        let mut heights = vec![0.0; size * size];
        for y in 1..(size - 1) {
            for x in 1..(size - 1) {
                heights[y * size + x] = rng.range(-25.0, 75.0);
            }
        }
        grids.push((label, size, size, heights));
    }

    for (label, w, h, heights) in grids {
        let mut ws = FlowWorkspace::new(w, h);
        ws.route_d8(&heights);
        let (full_filled, full_depth) = priority_flood(w, h, &heights);

        let mut differing_bits = 0usize;
        for i in 0..(w * h) {
            if ws.filled[i].to_bits() != full_filled[i].to_bits() {
                differing_bits += 1;
            }
            if ws.lake_depth[i].to_bits() != full_depth[i].to_bits() {
                differing_bits += 1;
            }
            if full_depth[i] == 0.0 {
                if ws.lake_level[i].to_bits() != heights[i].to_bits() {
                    differing_bits += 1;
                }
            } else if (ws.lake_level[i] - heights[i]).max(0.0).to_bits() != full_depth[i].to_bits()
            {
                differing_bits += 1;
            }
        }
        assert_eq!(
            differing_bits, 0,
            "{label}: {differing_bits} cells differed between region flood and full flood"
        );
    }
}

/// Early-exit talus relaxation produces heights bit-for-bit identical (`0`
/// differing bits) to running the full fixed iteration count across steep
/// piles, gentle eroded plateaus, and stratified mesas.
#[test]
fn talus_early_exit_matches_fixed_sweeps() {
    let fixed_sweeps_ref = |w: usize,
                            h: usize,
                            dx: f64,
                            layers: &Layers,
                            rate: f64,
                            iterations: usize,
                            pin_boundary: bool,
                            heights: &mut [f64]| {
        let rate = rate.clamp(0.0, 0.5);
        let diag_dist = dx * core::f64::consts::SQRT_2;
        let mut delta = vec![0.0; w * h];
        for _ in 0..iterations {
            delta.fill(0.0);
            for y in 1..(h - 1) {
                let row = y * w;
                for x in 1..(w - 1) {
                    let i = row + x;
                    let hi = heights[i];
                    let tan_repose = float::tan(layers.at_elevation(hi).1.talus_angle);
                    let crit_card = dx * tan_repose;
                    let crit_diag = diag_dist * tan_repose;
                    let nbrs = [
                        i - w - 1,
                        i - w,
                        i - w + 1,
                        i - 1,
                        i + 1,
                        i + w - 1,
                        i + w,
                        i + w + 1,
                    ];
                    let crits = [
                        crit_diag, crit_card, crit_diag, crit_card, crit_card, crit_diag,
                        crit_card, crit_diag,
                    ];
                    let mut excess = [0.0; 8];
                    let mut max_excess = 0.0f64;
                    let mut total_excess = 0.0;
                    for k in 0..8 {
                        let ex = (hi - heights[nbrs[k]]) - crits[k];
                        if ex > 0.0 {
                            excess[k] = ex;
                            total_excess += ex;
                            if ex > max_excess {
                                max_excess = ex;
                            }
                        }
                    }
                    if total_excess > 1e-12 {
                        let moved = rate * max_excess;
                        delta[i] -= moved;
                        let scale = moved / total_excess;
                        for k in 0..8 {
                            if excess[k] > 0.0 {
                                delta[nbrs[k]] += excess[k] * scale;
                            }
                        }
                    }
                }
            }
            for y in 0..h {
                for x in 0..w {
                    if pin_boundary && (x == 0 || y == 0 || x + 1 == w || y + 1 == h) {
                        continue;
                    }
                    let i = y * w + x;
                    heights[i] += delta[i];
                }
            }
        }
    };

    // 1. Steep central soil pile that relaxes well before the sweep cap.
    let (w, h) = (25usize, 25usize);
    let mut pile = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let r = (x as f64 - 12.0).hypot(y as f64 - 12.0);
            if r < 5.0 {
                pile[y * w + x] = (5.0 - r) * 2.5;
            }
        }
    }
    let soil = Layers::uniform(RockKind::Soil);
    let mut pile_opt = pile.clone();
    let mut pile_ref = pile;
    let mut scratch = vec![123.0; w * h];
    let _ = relax_talus(
        w,
        h,
        1.0,
        &soil,
        0.45,
        400,
        true,
        &mut pile_opt,
        &mut scratch,
    );
    fixed_sweeps_ref(w, h, 1.0, &soil, 0.45, 400, true, &mut pile_ref);
    let pile_diffs = pile_opt
        .iter()
        .zip(&pile_ref)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    assert_eq!(pile_diffs, 0, "steep pile differed on {pile_diffs} cells");

    // 2. Stratified Mesa and Plateau after erosion.
    for preset in [LandscapePreset::Plateau, LandscapePreset::Mesa] {
        let mut sim = LandscapeSim::preset(preset, 48, 42).unwrap();
        sim.erode_years(50_000.0, 5);
        let st = sim.state();
        let layers = sim.layers().clone();
        let mut h_opt = st.heights.clone();
        let mut h_ref = st.heights.clone();
        let mut delta = vec![-7.0; st.len()];
        let _ = relax_talus(
            st.width,
            st.height,
            st.cell_size,
            &layers,
            0.35,
            25,
            true,
            &mut h_opt,
            &mut delta,
        );
        fixed_sweeps_ref(
            st.width,
            st.height,
            st.cell_size,
            &layers,
            0.35,
            25,
            true,
            &mut h_ref,
        );
        let diffs = h_opt
            .iter()
            .zip(&h_ref)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert_eq!(diffs, 0, "{preset:?} differed on {diffs} cells");
    }
}
