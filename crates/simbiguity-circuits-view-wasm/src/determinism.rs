//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-circuits-view-wasm`.

use simbiguity_circuits_view::CircuitView;
use simbiguity_core::Fingerprint;

use crate::pack_readouts;

/// Builds a seeded 3D hello circuit, advances animation and camera orbit for
/// `steps` steps, encodes a `64 × 64` frame, and hashes the readouts and draw
/// commands.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let volts = 6.0 + f64::from(seed % 7) * 1.5;
    let closed = scenario & 1 == 0;
    let mut view = CircuitView::new(volts, closed);
    let yaw_step = (4.0 + f64::from(seed % 5)).to_radians();
    let pitch_step = (1.0 + f64::from(scenario % 3) * 0.5).to_radians();
    for _ in 0..steps.min(128) {
        view.advance(1.0 / 60.0);
        view.camera.orbit(yaw_step, pitch_step);
    }
    let readouts = pack_readouts(&view.readouts(), &view.camera, view.time());
    let words = view.encode(64, 64);
    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    fp.f64s(&readouts);
    fp.usize(words.len());
    for &w in words {
        fp.u32(w);
    }
    fp.finish()
}

/// Runs [`probe`] twice at `steps + k` and returns the fingerprint when both
/// runs agree bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    /// Native probe and replay outputs match the committed golden fingerprints
    /// in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
