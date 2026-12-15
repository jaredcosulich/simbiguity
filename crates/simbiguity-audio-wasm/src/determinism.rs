//! Determinism probes and golden-fingerprint tests for `simbiguity-audio-wasm`.

use simbiguity_core::Fingerprint;

use crate::state::State;

/// Runs a small, self-contained acoustic walk through the two-room scene and
/// hashes the resulting heard metrics and Sabine/Eyring RT60 bands.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut state = State::default();
    let frac = f64::from(seed % 100) / 100.0;
    state.source_power = 55.0 + 10.0 * frac;
    if scenario % 2 == 1 {
        state.door_open = 1.0;
        state.listener = [13.0, 3.0 + frac];
    } else {
        state.door_open = 0.25 * frac;
        state.listener = [4.0 + frac, 4.0];
    }

    let mut fp = Fingerprint::new();
    if state.hear().is_ok() {
        fp.f64s(&state.heard);
    }

    let count = steps.min(64);
    for step in 0..count {
        let t = f64::from(step + 1) / f64::from(count.max(1));
        state.door_open = (0.1 + 0.85 * t).clamp(0.0, 1.0);
        state.listener = [2.0 + 14.0 * t, 2.5 + 3.0 * frac];
        state.facing = 0.25 * f64::from(step);
        if state.hear().is_ok() {
            fp.f64s(&state.heard);
        }
    }

    for room in 0..2 {
        for band in 0..6 {
            if let Ok(t_sab) = state.rt60(room, band, false) {
                fp.f64(t_sab);
            }
            if let Ok(t_eyr) = state.rt60(room, band, true) {
                fp.f64(t_eyr);
            }
        }
    }

    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs `probe` twice at `steps + k` and returns the digest when both runs
/// match bit-for-bit, or `0` on mismatch.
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
    /// Verifies that the audio bridge's probe and replay exports match every
    /// golden case recorded in `determinism.toml`.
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
