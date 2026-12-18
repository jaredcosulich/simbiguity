//! Real-time performance budget check for `simbiguity-texture` 512 × 512 wood baking.
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-texture` library
//! crate with `[profile.dev.package.simbiguity-texture] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

use std::time::Instant;

use simbiguity_texture::wood::{wood, Species};

/// Baking a `512 × 512` oak wood material tile must produce full-size RGBA8
/// maps and stay within the `<= 30 ms` real-time generation budget.
#[test]
#[ignore = "realtime_budget"]
fn wood_512_generation_time() {
    let warm = wood(&Species::OAK, 1, 512).unwrap_or_else(|e| panic!("bake failed: {e:?}"));
    for img in [&warm.albedo, &warm.metal_rough, &warm.normal] {
        assert_eq!(
            (img.width, img.height, img.pixels.len()),
            (512, 512, 512 * 512 * 4)
        );
    }

    let mut samples_ms = [0.0_f64; 7];
    for slot in &mut samples_ms {
        let start = Instant::now();
        let m = wood(&Species::OAK, 1, 512).unwrap_or_else(|e| panic!("bake failed: {e:?}"));
        *slot = start.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(m.albedo.pixels[0]);
    }
    samples_ms.sort_by(f64::total_cmp);
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 30.0,
        "wood_512_generation_time median {median_ms:.3} ms exceeded 30.0 ms budget (samples: {samples_ms:?})"
    );
}
