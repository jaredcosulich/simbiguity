//! Game-scale real-time performance budget test for `simbiguity-plants::roots`.
//!
//! Lives as an integration test so Cargo compiles `simbiguity-plants` with
//! `[profile.dev.package.simbiguity-plants] opt-level = 3`, matching release speed.

use std::time::Instant;

use simbiguity_math::Vec3;
use simbiguity_plants::{RootSystem, SoilGrid, Species};

/// Stepping 16 established root systems (growth + zero-allocation uptake +
/// point queries) on a 32x20x1 soil profile must stay within a 4.0 ms
/// per-frame real-time budget.
#[test]
#[ignore = "realtime_budget"]
fn roots_game_scale_step() {
    let mut soil = SoilGrid::uniform_wet(Vec3::new(-1.2, -1.5, -0.0375), 0.075, 32, 20, 1, 0.34)
        .expect("soil grid");
    let mut plants: Vec<RootSystem> = (0..16)
        .map(|i| {
            let x = -0.9 + (i as f64) * 0.12;
            let mut r = RootSystem::new_at(Species::oak(), Vec3::new(x, 0.0, 0.0), 100 + i as u64)
                .expect("root system");
            r.grow(35.0, &soil).expect("warmup grow");
            r
        })
        .collect();
    let mut sink = vec![0.0; soil.len()];

    // Warmup iteration
    for p in &mut plants {
        p.grow(0.5, &soil).expect("warmup step");
        let _ = p.uptake_into(&soil, 0.0002, &mut sink);
    }

    let mut samples_ms = [0.0_f64; 7];
    for slot in &mut samples_ms {
        let start = Instant::now();
        let mut acc = 0.0;
        for (idx, p) in plants.iter_mut().enumerate() {
            p.grow(0.25, &soil).expect("step grow");
            acc += p.uptake_into(&soil, 0.0002, &mut sink);
            let probe = Vec3::new(-0.8 + (idx as f64) * 0.1, -0.35, 0.0);
            acc += p.root_length_density_at(probe, 0.25);
            acc += soil.water_content_at(probe);
        }
        let _ = soil.apply_uptake(&sink);
        *slot = start.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(acc);
    }
    samples_ms.sort_by(f64::total_cmp);
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 4.0,
        "roots_game_scale_step median {median_ms:.3} ms exceeded 4.0 ms budget (samples: {samples_ms:?})"
    );
}
