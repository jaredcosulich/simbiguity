//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-signals-wasm`.

use simbiguity_core::Fingerprint;

use crate::eval_epochs_sync::{eval_epochs, eval_sync};
use crate::eval_filter_alias::{eval_alias, eval_filter};

/// Runs a seeded signal-processing evaluation and hashes all resulting `f64`
/// samples with [`Fingerprint`].
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let result = match scenario % 4 {
        0 => {
            let tone = 60.0 + f64::from(seed % 9) * 10.0 + f64::from(steps.min(20)) * 2.5;
            eval_alias(tone, 200.0)
        }
        1 => {
            let hum = 1.0 + f64::from(seed % 5) * 0.25;
            let noise = 0.5 + f64::from(steps.min(10)) * 0.1;
            eval_filter(200.0, hum, noise, true, 30.0, true, 6.0, 18.0, true, false)
        }
        2 => {
            let trials = steps.saturating_mul(10).clamp(1, 200);
            eval_epochs(trials, 1.5, seed)
        }
        _ => {
            let detune = f64::from(steps.min(10)) * 0.1;
            let phase = f64::from(seed % 12) * 15.0;
            eval_sync(detune, phase, 0.1, 0.5)
        }
    };
    let Ok(out) = result else {
        return 0;
    };
    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    fp.usize(out.len());
    fp.f64s(&out);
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
