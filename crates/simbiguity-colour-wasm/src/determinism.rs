//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-colour-wasm`.

use simbiguity_core::Fingerprint;

use crate::scenes;

/// Evaluates a seeded spectral colour scene and hashes its JSON output with
/// [`Fingerprint`].
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let kelvin = if seed & 3 == 0 {
        0.0
    } else {
        2200.0 + f64::from(seed % 8) * 500.0
    };
    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    match scenario % 4 {
        0 => {
            let Ok(meta) = scenes::metamerism(kelvin) else {
                return 0;
            };
            let Ok(mix) = scenes::mixing(kelvin, steps.clamp(1, 20)) else {
                return 0;
            };
            fp.usize(meta.len()).bytes(meta.as_bytes());
            fp.usize(mix.len()).bytes(mix.as_bytes());
        }
        1 => {
            let from = 1800.0 + f64::from(seed % 5) * 100.0;
            let count = steps.saturating_add(2).clamp(2, 64);
            let Ok(strip) = scenes::blackbody(from, 9000.0, count) else {
                return 0;
            };
            fp.usize(strip.len()).bytes(strip.as_bytes());
        }
        2 => {
            let amount = f64::from(steps.min(10)) * 0.1;
            let Ok(aged) = scenes::fading(amount, kelvin) else {
                return 0;
            };
            fp.usize(aged.len()).bytes(aged.as_bytes());
        }
        _ => {
            let Ok(pal) = scenes::palette(kelvin) else {
                return 0;
            };
            fp.usize(pal.len()).bytes(pal.as_bytes());
        }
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
