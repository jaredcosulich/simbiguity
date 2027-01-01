//! Performance ratio regression guard and per-phase profiling breakdown for
//! `simbiguity-moisture-wasm`.

use std::time::Instant;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio, reference_work_loop};
use simbiguity_render::{Look, Mesh, Scene};

use crate::bake::rebake_panels;
use crate::presets::{build_preset, unit_top_quad};
use crate::{MoistureView, SceneKind};

/// Measures the interleaved same-run ratio of `MoistureView::advance(0.1)`
/// against `reference_work_loop` across all four scene kinds (Paper, Cloth,
/// Glass, Plaster) so regressions are caught machine-independently.
#[test]
#[ignore = "same_run_ratio"]
fn moisture_advance_cost() {
    const ADVANCES_PER_ROUND: usize = 20;
    const REF_ITERS: u32 = 1_500_000;
    const ROUNDS: usize = 7;

    let cases = [
        (SceneKind::Paper, "moisture_advance_cost_paper", 5.0),
        (SceneKind::Cloth, "moisture_advance_cost_cloth", 5.0),
        (SceneKind::Glass, "moisture_advance_cost_glass", 2.0),
        (SceneKind::Plaster, "moisture_advance_cost_plaster", 8.0),
    ];

    for (kind, label, max_ratio) in cases {
        let mut view = MoistureView::new(kind).expect("scene builds");
        for _ in 0..3 {
            view.advance(0.1).expect("warmup");
        }
        let measurement = measure_interleaved_ratio(
            ROUNDS,
            || {
                for _ in 0..ADVANCES_PER_ROUND {
                    view.advance(0.1).expect("advance");
                }
            },
            || {
                std::hint::black_box(reference_work_loop(REF_ITERS));
            },
        );
        let per_advance_ms = measurement.median_subject_ms / ADVANCES_PER_ROUND as f64;
        std::eprintln!(
            "MOISTURE_COST {label}: per_advance={per_advance_ms:.4}ms (batch={:.3}ms vs ref={:.3}ms, median_ratio={:.3}x, budget={max_ratio:.2}x)",
            measurement.median_subject_ms,
            measurement.median_reference_ms,
            measurement.median_ratio,
        );
        if let Err(msg) = check_ratio_budget(&measurement, max_ratio, true, label) {
            panic!("{msg}");
        }
    }
}

/// Prints a per-phase breakdown (sheet step vs texture rebake, plus Newton and
/// PCG iteration counts) for `MoistureView::advance(0.1)` across all four
/// scenes (Paper, Cloth, Glass, Plaster).
#[test]
#[ignore = "perf_breakdown"]
fn moisture_phase_breakdown() {
    const ITERS: usize = 100;
    for kind in [
        SceneKind::Paper,
        SceneKind::Cloth,
        SceneKind::Glass,
        SceneKind::Plaster,
    ] {
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        let _desk = scene.add_mesh(Mesh::cuboid(simbiguity_math::Vec3::new(1.0, 1.0, 1.0)));
        let sheet_mesh = scene.add_mesh(unit_top_quad());
        let (mut panels, _cam) = build_preset(kind, &mut scene, sheet_mesh).expect("preset");
        let is_glass = kind == SceneKind::Glass;
        for _ in 0..3 {
            for p in &mut panels {
                p.sheet.step_seconds(0.1);
            }
            rebake_panels(&mut scene, &panels, is_glass);
        }

        let mut step_ns = 0u128;
        let mut bake_ns = 0u128;
        let mut newton_sum = 0usize;
        let mut pcg_sum = 0usize;

        for _ in 0..ITERS {
            let t0 = Instant::now();
            for p in &mut panels {
                p.sheet.step_seconds(0.1);
                let stats = p.sheet.last_diffusion_stats();
                newton_sum += stats.newton_iters;
                pcg_sum += stats.pcg_iters;
            }
            step_ns += t0.elapsed().as_nanos();

            let t1 = Instant::now();
            rebake_panels(&mut scene, &panels, is_glass);
            bake_ns += t1.elapsed().as_nanos();
        }

        let scale = (ITERS as f64) * 1_000_000.0;
        let step_ms = step_ns as f64 / scale;
        let bake_ms = bake_ns as f64 / scale;
        let total_ms = step_ms + bake_ms;
        let panel_count = panels.len() as f64;
        std::eprintln!(
            "MOISTURE_BREAKDOWN {:7}: total={total_ms:.4}ms (step={step_ms:.4}ms, rebake={bake_ms:.4}ms) | per-panel avg newton={:.2}, pcg={:.2}",
            kind.slug(),
            newton_sum as f64 / (ITERS as f64 * panel_count),
            pcg_sum as f64 / (ITERS as f64 * panel_count),
        );
    }
}

/// Prints a per-phase native boot breakdown (`MoistureView::new` vs first
/// `MoistureView::encode(1440, 900)`) across all four moisture scenes so the
/// WASM CPU share of startup is measurable independently of GPU setup.
#[test]
#[ignore = "perf_breakdown"]
fn moisture_boot_phase_breakdown() {
    const ITERS: usize = 50;
    for kind in [
        SceneKind::Paper,
        SceneKind::Cloth,
        SceneKind::Glass,
        SceneKind::Plaster,
    ] {
        let mut new_ns = 0u128;
        let mut encode_ns = 0u128;
        let mut last_words = 0usize;
        let mut last_tex_bytes = 0usize;

        for _ in 0..ITERS {
            let t0 = Instant::now();
            let mut view = MoistureView::new(kind).expect("scene builds");
            new_ns += t0.elapsed().as_nanos();

            let t1 = Instant::now();
            let words = view.encode(1440, 900);
            encode_ns += t1.elapsed().as_nanos();

            last_words = words.len();
            last_tex_bytes = view.scene.textures.iter().map(|t| t.pixels.len()).sum();
        }

        let scale = (ITERS as f64) * 1_000_000.0;
        let new_ms = new_ns as f64 / scale;
        let encode_ms = encode_ns as f64 / scale;
        std::eprintln!(
            "MOISTURE_BOOT_BREAKDOWN {:7}: total={:.4}ms (new={new_ms:.4}ms, first_encode={encode_ms:.4}ms) | words={last_words}, tex_bytes={last_tex_bytes}",
            kind.slug(),
            new_ms + encode_ms,
        );
    }
}
