//! Unit, bit-identity, incremental-rebuild, and timing tests for [`Breakage`].

extern crate std;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_render::{FrameBuf, Look, Scene};

use crate::room_kit::place_room_preset_tracked;

use super::render::kitchen_room_preset;
use super::scenes::{build_world, showcase_steps};
use super::*;

/// Reproduces the pre-optimization full-rebuild boot sequence (constructor +
/// `load_preset` + optional setters, each rebuilding `Scene` and `FrameBuf`
/// from scratch) as a test-only reference for bit-identity and timing checks.
fn legacy_full_rebuild_boot(config: BreakageConfig) -> Breakage {
    let mut demo = Breakage::new().expect("legacy new");
    let force_full = |d: &mut Breakage| {
        d.kitchen_built = false;
        d.frame_buf = FrameBuf::with_shadow_cache();
    };

    force_full(&mut demo);
    demo.load_preset(config.preset).expect("legacy load_preset");
    if let Some(floor) = config.floor {
        force_full(&mut demo);
        demo.set_floor(floor).expect("legacy set_floor");
    }
    if let Some(height) = config.drop_height {
        force_full(&mut demo);
        demo.set_drop_height(height)
            .expect("legacy set_drop_height");
    }
    if let Some(seed) = config.seed {
        force_full(&mut demo);
        demo.set_seed(seed).expect("legacy set_seed");
    }
    if let Some(steps) = config.steps {
        force_full(&mut demo);
        demo.seek_steps(steps).expect("legacy seek_steps");
    }
    demo
}

fn diff_breakage_boots(fast: &mut Breakage, legacy: &mut Breakage) -> usize {
    let mut diffs = 0usize;
    if fast.paused != legacy.paused {
        diffs += 1;
    }
    if fast.state_hash() != legacy.state_hash() {
        diffs += 1;
    }

    let r_fast = fast.readouts();
    let r_legacy = legacy.readouts();
    for slot in 0..=10 {
        let a = r_fast.slot(slot).map(f64::to_bits);
        let b = r_legacy.slot(slot).map(f64::to_bits);
        if a != b {
            diffs += 1;
        }
    }

    if fast.scene.meshes.len() != legacy.scene.meshes.len() {
        diffs += fast.scene.meshes.len().abs_diff(legacy.scene.meshes.len());
    } else {
        for (ma, mb) in fast.scene.meshes.iter().zip(legacy.scene.meshes.iter()) {
            if ma.vertices.len() != mb.vertices.len() {
                diffs += ma.vertices.len().abs_diff(mb.vertices.len());
            } else {
                diffs += ma
                    .vertices
                    .iter()
                    .zip(mb.vertices.iter())
                    .filter(|(va, vb)| va.to_bits() != vb.to_bits())
                    .count();
            }
            if ma.indices != mb.indices {
                diffs += 1;
            }
        }
    }

    let words_fast = fast.encode(320, 200).to_vec();
    let words_legacy = legacy.encode(320, 200).to_vec();
    if words_fast.len() != words_legacy.len() {
        diffs += words_fast.len().abs_diff(words_legacy.len());
    } else {
        diffs += words_fast
            .iter()
            .zip(words_legacy.iter())
            .filter(|(a, b)| a != b)
            .count();
    }
    diffs
}

/// Glass knocked off a 0.75 m table shatters on granite stone and survives
/// intact on wool carpet with the exact same seed.
#[test]
fn glass_shatters_on_stone_and_survives_on_carpet() {
    let mut demo = Breakage::new().unwrap();
    let r_stone = demo.readouts();
    assert!(
        r_stone.glass_pieces > 1.0,
        "expected glass shards on stone, got {}",
        r_stone.glass_pieces
    );
    assert!(r_stone.fracture_count >= 1.0);
    assert!(r_stone.peak_stress_mpa > r_stone.strength_mpa);
    assert!(!demo.encode(320, 200).is_empty());
    assert!(demo.idle(320, 200));

    demo.load_preset(BreakagePreset::GlassOnCarpet).unwrap();
    let r_carpet = demo.readouts();
    assert_eq!(r_carpet.glass_pieces, 1.0);
    assert_eq!(r_carpet.fracture_count, 0.0);
    assert_eq!(r_carpet.floor_id, 2.0);
}

/// Porcelain heights preset breaks cups cleanly, window pane shatters from
/// the steel ball, and the drop bench breaks glass/porcelain while leaving
/// brass intact.
#[test]
fn porcelain_window_and_drop_bench_presets_behave_physically() {
    let mut demo = Breakage::new().unwrap();

    demo.load_preset(BreakagePreset::PorcelainHeights).unwrap();
    let rp = demo.readouts();
    assert!(rp.porcelain_pieces > 3.0);
    assert!(rp.fracture_count >= 1.0);

    demo.load_preset(BreakagePreset::WindowPane).unwrap();
    let rw = demo.readouts();
    assert!(rw.glass_pieces > 1.0);
    assert!(rw.fracture_count >= 1.0);

    demo.load_preset(BreakagePreset::DropBench).unwrap();
    let rb = demo.readouts();
    assert!(rb.glass_pieces > 1.0);
    assert_eq!(rb.brass_pieces, 1.0);
}

/// Interactive controls (drop height, floor, seed, seek, drop, pause,
/// orbit, zoom) update state cleanly and keep deterministic hashing.
#[test]
fn controls_and_determinism_hash() {
    let mut a = Breakage::new().unwrap();
    let mut b = Breakage::new().unwrap();
    assert_eq!(a.state_hash(), b.state_hash());

    a.load_preset(BreakagePreset::DropBench).unwrap();
    a.set_floor(FloorKind::Oak).unwrap();
    a.set_drop_height(1.5).unwrap();
    a.set_seed(99).unwrap();
    a.seek_steps(40).unwrap();
    let ra = a.readouts();
    assert_eq!(ra.floor_id, 1.0);
    assert!((ra.drop_height - 1.5).abs() < 1e-12);
    assert_eq!(ra.brass_pieces, 1.0);
    assert!(ra.slot(0).is_some());
    assert!(ra.slot(10).is_some());
    assert!(ra.slot(11).is_none());

    a.reset_live().unwrap();
    assert!(!a.paused);
    assert!(a.frame(1.0 / 30.0).unwrap() >= 1);
    a.set_paused(true);
    assert_eq!(a.frame(1.0 / 30.0).unwrap(), 0);
    let yaw0 = a.camera.yaw;
    let dist0 = a.camera.distance;
    a.orbit(0.25, 0.1);
    a.zoom(1.1);
    assert!((a.camera.yaw - (yaw0 + 0.25)).abs() < 1e-12);
    assert!((a.camera.distance - dist0 * 1.1).abs() < 1e-12);
    assert!(!a.world().bodies.is_empty());

    assert_eq!(FloorKind::from_index(0), Some(FloorKind::Stone));
    assert_eq!(FloorKind::from_index(1), Some(FloorKind::Oak));
    assert_eq!(FloorKind::from_index(2), Some(FloorKind::Carpet));
    assert_eq!(FloorKind::from_index(9), None);
    assert_eq!(
        BreakagePreset::from_index(4),
        Some(BreakagePreset::DropBench)
    );
    assert_eq!(BreakagePreset::from_index(9), None);
    assert_eq!(
        BreakagePreset::GlassOnStone.default_floor(),
        FloorKind::Stone
    );
    assert_eq!(
        BreakagePreset::GlassOnCarpet.default_floor(),
        FloorKind::Carpet
    );
    assert_eq!(
        BreakagePreset::PorcelainHeights.default_floor(),
        FloorKind::Oak
    );
    assert_eq!(BreakagePreset::WindowPane.default_floor(), FloorKind::Stone);
    assert_eq!(BreakagePreset::DropBench.default_floor(), FloorKind::Stone);
    b.encode(200, 150);
    assert!(!b.commands().is_empty());
}

/// Required acceptance test (`breakage_single_build_boot_matches_legacy_boot == 0`):
/// verifies zero differing frame words, mesh bytes, readouts, or state hashes
/// between single-build `Breakage::with_config` and the legacy multi-rebuild
/// boot sequence across the preset × floor × height × steps boot matrix.
#[test]
fn breakage_single_build_boot_matches_legacy_boot() {
    let presets = [
        BreakagePreset::GlassOnStone,
        BreakagePreset::GlassOnCarpet,
        BreakagePreset::PorcelainHeights,
        BreakagePreset::WindowPane,
        BreakagePreset::DropBench,
    ];
    let floors = [
        None,
        Some(FloorKind::Stone),
        Some(FloorKind::Oak),
        Some(FloorKind::Carpet),
    ];
    let heights = [None, Some(1.80)];
    let steps_opts = [None, Some(24)];

    let mut total_diffs = 0usize;
    let mut checked = 0usize;
    for &preset in &presets {
        for &floor in &floors {
            for &drop_height in &heights {
                for &steps in &steps_opts {
                    // Cover every default preset boot, every floor override,
                    // custom height, custom steps, and combined shared links.
                    let active_overrides = usize::from(floor.is_some())
                        + usize::from(drop_height.is_some())
                        + usize::from(steps.is_some());
                    if active_overrides > 1
                        && !matches!(
                            (preset, floor, drop_height, steps),
                            (
                                BreakagePreset::GlassOnStone,
                                Some(FloorKind::Oak),
                                Some(_),
                                None
                            ) | (BreakagePreset::DropBench, Some(_), Some(_), Some(_))
                                | (
                                    BreakagePreset::WindowPane,
                                    Some(FloorKind::Carpet),
                                    None,
                                    Some(_)
                                )
                        )
                    {
                        continue;
                    }
                    let cfg = BreakageConfig {
                        preset,
                        floor,
                        drop_height,
                        seed: None,
                        steps,
                    };
                    let mut fast = Breakage::with_config(cfg).expect("single-build boot");
                    assert_eq!(
                        fast.kitchen_build_count(),
                        1,
                        "expected exactly 1 kitchen build for {cfg:?}"
                    );
                    let mut legacy = legacy_full_rebuild_boot(cfg);
                    let diffs = diff_breakage_boots(&mut fast, &mut legacy);
                    assert_eq!(diffs, 0, "boot mismatch for {cfg:?}: {diffs} diffs");
                    total_diffs += diffs;
                    checked += 1;
                }
            }
        }
    }

    // Also check explicit seed override.
    let seeded_cfg = BreakageConfig {
        preset: BreakagePreset::GlassOnStone,
        floor: Some(FloorKind::Stone),
        drop_height: None,
        seed: Some(77),
        steps: Some(36),
    };
    let mut fast_seed = Breakage::with_config(seeded_cfg).expect("seeded single-build");
    let mut legacy_seed = legacy_full_rebuild_boot(seeded_cfg);
    total_diffs += diff_breakage_boots(&mut fast_seed, &mut legacy_seed);
    checked += 1;

    assert!(
        checked >= 30,
        "expected broad boot matrix, checked {checked}"
    );
    assert_eq!(total_diffs, 0);
}

/// Target acceptance test (`breakage_preset_switch_keeps_kitchen == 0`):
/// switching presets, drop heights, floors, seeds, or seeking steps after boot
/// triggers zero additional full kitchen builds and preserves kitchen meshes.
#[test]
fn breakage_preset_switch_keeps_kitchen() {
    let mut demo = Breakage::new().expect("initial boot");
    let initial_builds = demo.kitchen_build_count();
    let initial_meshes = demo.scene.meshes.len();
    let initial_kitchen_nodes = demo.kitchen_nodes;
    assert_eq!(initial_builds, 1);

    // Prime shadow cache before incremental changes.
    let _ = demo.encode(320, 200);

    for preset in [
        BreakagePreset::GlassOnCarpet,
        BreakagePreset::PorcelainHeights,
        BreakagePreset::WindowPane,
        BreakagePreset::DropBench,
        BreakagePreset::GlassOnStone,
    ] {
        demo.load_preset(preset).expect("load_preset");
    }
    demo.set_drop_height(1.85).expect("set_drop_height");
    demo.set_floor(FloorKind::Oak).expect("set_floor oak");
    demo.set_floor(FloorKind::Carpet).expect("set_floor carpet");
    demo.set_seed(123).expect("set_seed");
    demo.seek_steps(20).expect("seek_steps");
    demo.reset_live().expect("reset_live");

    let extra_kitchen_builds = demo.kitchen_build_count() - initial_builds;
    assert_eq!(
        extra_kitchen_builds, 0,
        "expected 0 kitchen rebuilds after boot, got {extra_kitchen_builds}"
    );
    assert_eq!(demo.scene.meshes.len(), initial_meshes);
    assert_eq!(demo.kitchen_nodes, initial_kitchen_nodes);
}

/// Target acceptance test (`breakage_boot_cost_ratio <= 0.5`): interleaved
/// native same-run ratio comparing single-build `Breakage::with_config` boot
/// against the legacy two-build (`new` + full-rebuild `load_preset`) boot.
#[test]
#[ignore = "same_run_ratio"]
fn breakage_boot_cost_ratio() {
    const ROUNDS: usize = 7;
    const MAX_RATIO: f64 = 0.5;
    let cfg = BreakageConfig::default();

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            let demo = Breakage::with_config(cfg).expect("single-build boot");
            std::hint::black_box(demo.state_hash());
        },
        || {
            let demo = legacy_full_rebuild_boot(cfg);
            std::hint::black_box(demo.state_hash());
        },
    );

    std::eprintln!(
        "breakage_boot_cost_ratio: median_ratio={:.4}x (budget <= {:.2}x) single={:.2}ms legacy={:.2}ms",
        measurement.median_ratio,
        MAX_RATIO,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );

    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "breakage_boot_cost_ratio",
    ) {
        panic!("{msg}");
    }
}

/// Diagnostic per-phase wall-time breakdown of a single Breakage boot:
/// `build_world`, kitchen placement, `Look::realistic`, 48-step fast-forward,
/// and first `encode(320, 200)`.
#[test]
#[ignore = "print_only"]
fn breakage_boot_phase_breakdown() {
    use std::time::Instant;

    let t0 = Instant::now();
    let (mut world, _camera) =
        build_world(BreakagePreset::GlassOnStone, FloorKind::Stone, 0.75, 42).expect("world");
    let build_world_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut scene = Scene::new();
    let t1 = Instant::now();
    let preset = kitchen_room_preset(FloorKind::Stone);
    let _placed = place_room_preset_tracked(&mut scene, &preset);
    let kitchen_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    Look::realistic().apply_to_scene(&mut scene);
    let look_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let dt = 1.0 / STEP_HZ;
    let steps = showcase_steps(BreakagePreset::GlassOnStone);
    let t3 = Instant::now();
    for _ in 0..steps {
        world.step(dt).expect("step");
    }
    let fast_forward_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let mut demo = Breakage::new().expect("demo");
    let t4 = Instant::now();
    let words = demo.encode(320, 200).len();
    let encode_ms = t4.elapsed().as_secs_f64() * 1000.0;

    std::eprintln!(
        "breakage_boot_phase_breakdown: build_world={build_world_ms:.2}ms kitchen={kitchen_ms:.2}ms look={look_ms:.2}ms steps({steps})={fast_forward_ms:.2}ms first_encode={encode_ms:.2}ms (words={words})"
    );
}
