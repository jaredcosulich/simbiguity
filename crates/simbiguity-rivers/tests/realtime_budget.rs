//! Real-time 256x256 shallow-water step budget test for `simbiguity-rivers`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rivers::RiverField;

/// Real-time budget: one 60 Hz step on a 256x256 shallow-water river grid
/// completes within 4 ms at p99.
#[test]
#[ignore = "realtime_budget"]
fn river_256x256_step() {
    let w = 256;
    let h = 256;
    let mut bed = vec![0.0; w * h];
    for z in 0..h {
        for x in 0..w {
            bed[z * w + x] = 0.01 * (w - x) as f64 + 0.002 * ((z as f64 - 128.0).abs());
        }
    }
    let mut field = RiverField::new(w, h, &bed, 1.0, 0.03).expect("valid 256x256 field");
    for z in 0..h {
        for x in 0..w {
            field.set_depth(x, z, 0.4).expect("set depth");
        }
    }
    // Warm up caches.
    field.step(Seconds::from_hz(60.0));

    let iterations = 25;
    let mut samples_ms = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = std::time::Instant::now();
        field.step(Seconds::from_hz(60.0));
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 4.0,
        "256x256 step p99 took {p99_ms:.3} ms (budget <= 4.0 ms)"
    );
}
