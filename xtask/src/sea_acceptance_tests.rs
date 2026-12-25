//! Acceptance tests pinning the target and advisory thresholds from the
//! flight-simulator sea plan:
//! - `ocean_horizon_temporal_stability` (<= 0.02 near horizon, still camera)
//! - `sea_flip_vs_reference` (<= 0.15 FLIP on the realism board)
//! - `sea_frame_p99` (<= 16.7 ms advisory reference-machine pacing)

use std::fs;

use simbiguity_reference::RgbImage;
use simbiguity_waves_wasm::ocean_scene::OceanWorld;

use crate::realism::{DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
use crate::realism_builders::{build_demo, DemoCaptureSpec};
use crate::realism_demos::{parse_floors, score_scene};
use crate::realism_gpu::{capture_demo_gpu, GpuCaptureOptions};

/// Mean per-channel frame-to-frame absolute difference restricted to the
/// vertical horizon band (`y` in `[y_start..y_end)`).
fn band_temporal_stability(frames: &[RgbImage], y_start_frac: f64, y_end_frac: f64) -> f64 {
    if frames.len() < 2 {
        return 0.0;
    }
    let w = frames[0].width as usize;
    let h = frames[0].height as usize;
    if w == 0 || h == 0 {
        return 0.0;
    }
    let y0 = ((h as f64) * y_start_frac).floor().clamp(0.0, h as f64) as usize;
    let y1 = ((h as f64) * y_end_frac)
        .ceil()
        .clamp((y0 + 1).min(h) as f64, h as f64) as usize;
    let mut sum = 0.0;
    let mut count = 0usize;
    for pair in frames.windows(2) {
        for y in y0..y1 {
            let row = y * w;
            for x in 0..w {
                let a = pair[0].pixels[row + x];
                let b = pair[1].pixels[row + x];
                sum += (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
                count += 3;
            }
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / (count as f64)
    }
}

/// Target acceptance test (`ocean_horizon_temporal_stability <= 0.02`):
/// captures live headless-Chromium GPU frames of the calm sunset sea
/// (`/demos/sea/#preset=sunset-calm&t=4.5`) with a still camera and verifies
/// that both whole-frame and horizon-band (`35%..65%` height) mean
/// frame-to-frame change stay at or below `0.02`.
#[test]
#[ignore = "xtask_browser"]
fn ocean_horizon_temporal_stability() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let root = crate::paths::repo_root();
    let spec = DemoCaptureSpec {
        slug: "sea".into(),
        title: "Open Sea and Lakes".into(),
        route: "demos/sea/".into(),
        pose: "sunset-calm".into(),
        hash: "#preset=sunset-calm&t=4.5".into(),
        seed: 42,
        time: 4.5,
        settle_frames: 12,
        stability_frames: 4,
    };
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-sea-horizon-stability-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let opts = GpuCaptureOptions {
        width: 160,
        height: 100,
        samples: 2,
        seed: 0,
        settle_frames: 12,
        stability_frames: 4,
        demo: Some("sea".into()),
        out_dir: Some(dir.clone()),
        ..GpuCaptureOptions::default()
    };
    let gpu = capture_demo_gpu(&root, &spec, &opts)
        .expect("headless-Chromium GPU capture must succeed for sea");
    let _ = fs::remove_dir_all(&dir);

    assert!(gpu.still_frames.len() >= 4);
    let horizon_change = band_temporal_stability(&gpu.still_frames, 0.35, 0.65);
    assert!(
        horizon_change <= 0.02,
        "ocean_horizon_temporal_stability horizon band {horizon_change:.5} exceeded 0.02"
    );
    assert!(
        gpu.temporal_stability <= 0.02,
        "ocean_horizon_temporal_stability whole frame {:.5} exceeded 0.02",
        gpu.temporal_stability
    );
}

/// Target acceptance test (`sea_flip_vs_reference <= 0.15`):
/// scores the canonical 4-cascade half-float `sea` demo against its native
/// path-traced reference and confirms perceptual FLIP stays <= 0.15 and that
/// `site/realism-floor.txt` enforces a floor at or below `0.15`.
#[test]
#[ignore = "xtask_perf"]
fn sea_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("sea").expect("sea canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "sea_flip_vs_reference {:.4} exceeded 0.15 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = crate::paths::repo_root();
    let floor_text = fs::read_to_string(root.join("site/realism-floor.txt"))
        .expect("site/realism-floor.txt must exist");
    let floors = parse_floors(&floor_text).expect("realism-floor.txt must parse");
    let sea_floor = floors
        .get("sea")
        .and_then(|f| f.max_flip)
        .expect("sea must have a flip floor");
    assert!(
        sea_floor <= 0.15,
        "site/realism-floor.txt sea flip floor {sea_floor:.4} exceeds 0.15"
    );
}

/// Advisory acceptance test (`sea_frame_p99 <= 16.7 ms` on reference machine):
/// records per-frame CPU stepping of the 4x128² half-float `OceanWorld` plus
/// `1280 × 800` draw-command encoding, reports p99/median/max diagnostics, and
/// verifies `site/bench-budget.txt` guards both `sea` and `sea_simd` ratio
/// budgets.
#[test]
fn sea_frame_p99() {
    const ADVISORY_TARGET_MS: f64 = 16.7;
    const FRAMES: usize = 12;
    let mut world = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).expect("valid ocean");
    world.step(1.0 / 60.0);
    let _ = world.encode(1280, 800);

    let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
        world.step(1.0 / 60.0);
        let _ = world.encode(1280, 800);
    });
    assert!(stats.p99_ms.is_finite() && stats.p99_ms > 0.0);
    std::println!(
        "{} (advisory target <= {ADVISORY_TARGET_MS} ms)",
        stats.summary("sea_frame_p99")
    );

    let root = crate::paths::repo_root();
    let bench = fs::read_to_string(root.join("site/bench-budget.txt"))
        .expect("site/bench-budget.txt must exist");
    assert!(
        bench.lines().any(|l| l.starts_with("max_ratio sea ")),
        "site/bench-budget.txt must budget scalar sea"
    );
    assert!(
        bench.lines().any(|l| l.starts_with("max_ratio sea_simd ")),
        "site/bench-budget.txt must budget SIMD sea"
    );
}
