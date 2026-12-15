//! Determinism probes and golden-fingerprint tests for
//! `simbiguity-ciphers-wasm`.

use alloc::string::String;

use simbiguity_ciphers::{analysis, frequency, keyword, shift};
use simbiguity_core::Fingerprint;

const SAMPLE_TEXT: &str =
    "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG WHILE THE WIND BLOWS ACROSS THE QUIET VALLEY";

/// Enciphers and analyses a fixed English sample with shift and Vigenere
/// keyword ciphers over `steps` rounds and hashes all ciphertext bytes and
/// frequency/IC metrics.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let key = match scenario % 3 {
        0 => "LEMON",
        1 => "CIPHER",
        _ => "VALLEY",
    };

    let mut fp = Fingerprint::new();
    let mut text = String::from(SAMPLE_TEXT);
    let count = steps.min(32);

    for step in 0..=count {
        let shift_amt = ((seed.wrapping_add(step) % 25) + 1) as u8;
        let shifted = shift::encipher(&text, shift_amt);
        fp.bytes(shifted.as_bytes());
        fp.f64(frequency::english_fit(&shifted));
        fp.f64(analysis::index_of_coincidence(&shifted));

        let round_trip = shift::decipher(&shifted, shift_amt);
        fp.bytes(round_trip.as_bytes());

        if let Ok(vigenere) = keyword::encipher(&text, key) {
            fp.bytes(vigenere.as_bytes());
            fp.usize(analysis::estimate_key_length(&vigenere));
            if let Ok(cols) = analysis::column_fit(&vigenere, key) {
                fp.f64s(&cols);
            }
            if let Ok(plain) = keyword::decipher(&vigenere, key) {
                fp.bytes(plain.as_bytes());
            }
            text = vigenere;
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
    /// Verifies that the ciphers bridge's probe and replay exports match every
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
