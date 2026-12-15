//! Game-scale real-time budget test for `simbiguity-wildfire`.
//!
//! Listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`) and
//! run serially via `cargo test -p simbiguity-wildfire --release -- --ignored --test-threads=1`.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_wildfire::{TerrainGrid, Wildfire};

/// Acceptance Value 7 (advisory real-time budget): 512 × 512 landscape single step <= 4 ms.
#[test]
#[ignore = "realtime_budget"]
fn wildfire_512x512_step() {
    let grid = TerrainGrid::flat(512, 512, 4.0).expect("512x512 grid");
    let mut fire = Wildfire::uniform(grid, 1, 0xB0D6_0512).expect("wildfire");
    fire.set_dead_moisture(0.06).expect("moisture");
    fire.set_wind(3.0, 0.5).expect("wind");
    fire.ignite_cell(128, 256).expect("ignite");

    // Warm up an established perimeter before timing interactive 1-second steps.
    for _ in 0..40 {
        fire.step(Seconds(1.0));
    }

    let mut samples_ms = Vec::with_capacity(64);
    for _ in 0..64 {
        let t0 = Instant::now();
        fire.step(Seconds(1.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    let p99_ms = samples_ms[(samples_ms.len() * 99) / 100];
    assert!(
        median_ms <= 4.0,
        "512x512 wildfire median step {median_ms:.3} ms (p99 {p99_ms:.3} ms) exceeded 4 ms budget"
    );
}
