//! Shared terrain fixtures for `simbiguity-avalanche` integration tests.

use simbiguity_avalanche::DEG_TO_RAD;

/// Builds a uniform linear planar chute sloping downward along `+x` at
/// `slope_deg` degrees from an upstream crest near 1000 m.
pub fn uniform_chute_bed(width: usize, height: usize, dx: f64, slope_deg: f64) -> Vec<f64> {
    let slope_tan = (slope_deg * DEG_TO_RAD).tan();
    let mut bed = Vec::with_capacity(width * height);
    for _iz in 0..height {
        for ix in 0..width {
            let x = (ix as f64 + 0.5) * dx;
            bed.push(1000.0 - slope_tan * x);
        }
    }
    bed
}
