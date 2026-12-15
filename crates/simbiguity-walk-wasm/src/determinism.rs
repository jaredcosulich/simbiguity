//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-walk-wasm`.

use std::cell::RefCell;

use simbiguity_core::Fingerprint;

use crate::view::WalkView;

thread_local! {
    static BASE_VIEW: RefCell<Option<WalkView>> = const { RefCell::new(None) };
}

fn fresh_view() -> Option<WalkView> {
    BASE_VIEW.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = WalkView::new().ok();
        }
        slot.clone()
    })
}

/// Steps the walkable room and rigid-body props for `steps` fixed 60 Hz steps,
/// encodes a `64 × 64` frame, and hashes the encoded words, readouts, and body
/// positions.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut view) = fresh_view() else {
        return 0;
    };
    if scenario & 1 == 1 {
        let _ = view.set_ramp_wetness(0.75);
    }
    let forward = 0.5 + f64::from(seed % 5) * 0.1;
    let strafe = if seed & 1 == 0 { 0.2 } else { -0.2 };
    view.held = (forward.clamp(-1.0, 1.0), strafe);
    let yaw_step = (2.0 + f64::from(seed % 4)).to_radians();
    for _ in 0..steps.min(64) {
        view.look(yaw_step, 0.0);
        if view.step().is_err() {
            return 0;
        }
    }
    let words = view.encode(64, 64);
    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    fp.usize(words.len());
    for &w in words {
        fp.u32(w);
    }
    let readouts = view.readouts();
    fp.f64s(&readouts);
    for b in &view.world.bodies {
        fp.f64(b.position.x).f64(b.position.y).f64(b.position.z);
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
