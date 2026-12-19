//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-house-wasm`.

use simbiguity_core::Fingerprint;

use crate::house::{HouseView, ViewMode};
use crate::status::OK;

/// Canonical 64-bit FNV-1a fingerprint of live house view handle `h`, or `0`
/// if `h` is not a live handle.
pub(crate) fn fingerprint_handle(h: u32) -> u64 {
    let mut out = 0u64;
    crate::house::with_dyn(h, &mut |v, _| {
        let mut fp = Fingerprint::new();
        let readouts = v.readouts();
        fp.f64(v.player.position.x)
            .f64(v.player.position.y)
            .f64(v.player.position.z)
            .f64(v.player.yaw)
            .f64(v.player.pitch)
            .u8(u8::from(v.mode == ViewMode::Map))
            .u8(u8::from(v.autofocus))
            .f64(v.focus_m())
            .f64s(&readouts)
            .usize(v.out.words().len());
        for &w in v.out.words() {
            fp.u32(w);
        }
        out = fp.finish();
        OK
    });
    out
}

/// Walks and turns the player inside the ten-room house for `steps` steps,
/// encodes a `64 × 64` portal-culled frame, and hashes the encoded words,
/// readouts, and player pose.
#[inline(never)]
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut view = HouseView::new();
    if scenario & 1 == 1 {
        view.mode = ViewMode::Map;
    }
    if seed & 1 == 0 {
        let door = (seed as usize / 2) % view.layout.doors.len().max(1);
        let _ = view.set_door(door, false);
    }
    let turn = (5.0 + f64::from(seed % 5) * 2.0).to_radians();
    for _ in 0..steps.min(64) {
        let _ = view.walk(0.15, 0.0);
        view.player.look(turn, 0.0);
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
    fp.f64(view.player.position.x)
        .f64(view.player.position.y)
        .f64(view.player.position.z)
        .f64(view.player.yaw)
        .f64(view.player.pitch);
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
