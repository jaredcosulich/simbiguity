//! Performance regression guard for `simbiguity-texture` 512 × 512 wood baking.
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-texture` library
//! crate with `[profile.dev.package.simbiguity-texture] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

use simbiguity_texture::wood::{wood, Species};

/// Baking a `512 × 512` oak wood material tile must produce full-size RGBA8
/// maps and stay within a machine-independent same-run ratio against
/// `throughput_reference_work_loop` across interleaved rounds.
///
/// Reference iterations (`2_500_000`) are sized to ~73% of the 512×512 bake
/// (~29.6 ms vs ~40.2 ms on 2.20 GHz Broadwell x86_64) across 5 interleaved
/// rounds so parallel test contention lands evenly on both sides.
/// Measured x86_64 baseline: ~1.36× (`MAX_RATIO = 3.0`, ~2.2× headroom).
#[test]
#[ignore = "same_run_ratio"]
fn wood_512_generation_time() {
    let warm = wood(&Species::OAK, 1, 512).unwrap_or_else(|e| panic!("bake failed: {e:?}"));
    for img in [&warm.albedo, &warm.metal_rough, &warm.normal] {
        assert_eq!(
            (img.width, img.height, img.pixels.len()),
            (512, 512, 512 * 512 * 4)
        );
    }

    const ROUNDS: usize = 5;
    const REF_ITERS: u32 = 2_500_000;
    // Measured on Broadwell x86_64 (~1.36× median; ~40.2 ms bake vs ~29.6 ms ref);
    // 3.0× gives ~2.2× headroom across x86_64/ARM and parallel CI load.
    const MAX_RATIO: f64 = 3.0;

    let mut last = None;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            let m = wood(&Species::OAK, 1, 512).unwrap_or_else(|e| panic!("bake failed: {e:?}"));
            std::hint::black_box(m.albedo.pixels[0]);
            last = Some(m);
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    let m = last.expect("wood tile generated");
    for img in [&m.albedo, &m.metal_rough, &m.normal] {
        assert_eq!(
            (img.width, img.height, img.pixels.len()),
            (512, 512, 512 * 512 * 4)
        );
    }
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "wood_512_generation_time",
    ) {
        panic!("{msg}");
    }
}
