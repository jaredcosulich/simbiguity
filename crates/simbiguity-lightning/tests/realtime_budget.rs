//! Real-time 128x256 full-bolt growth budget test for `simbiguity-lightning`.

use simbiguity_lightning::{Discharge, GridConfig};

/// Real-time budget: growing one complete cloud-to-ground lightning bolt on a
/// 128x256 grid (lightning leader exponent eta = 3.0) completes within 16 ms.
#[test]
#[ignore = "realtime_budget"]
fn bolt_128x256_grow() {
    let cfg = GridConfig::cloud_to_ground_2d(128, 256, 1.0);
    // Warm up caches.
    let mut warm = Discharge::new(cfg.clone(), 3.0, 1).expect("valid 128x256 discharge");
    assert!(warm.grow_until_contact().is_some());

    let iterations = 5;
    let mut samples_ms = Vec::with_capacity(iterations);
    let mut steps = Vec::with_capacity(iterations);
    for seed in 10..(10 + iterations as u64) {
        let mut d = Discharge::new(cfg.clone(), 3.0, seed).expect("valid 128x256 discharge");
        let start = std::time::Instant::now();
        let strike = d.grow_until_contact();
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert!(strike.is_some(), "seed {seed} failed to reach ground");
        samples_ms.push(elapsed_ms);
        steps.push(d.segments().len());
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 16.0,
        "128x256 bolt grow median took {median_ms:.3} ms (budget <= 16.0 ms; samples={samples_ms:?}; segs={steps:?})"
    );
}
