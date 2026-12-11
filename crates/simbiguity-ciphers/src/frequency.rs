/// Modern English letter frequencies from Lewand (2000), via Wikipedia.
pub const ENGLISH_FREQUENCIES: [f64; 26] = [
    0.08167, // A
    0.01492, // B
    0.02782, // C
    0.04253, // D
    0.12702, // E
    0.02228, // F
    0.02015, // G
    0.06094, // H
    0.06966, // I
    0.00153, // J
    0.00772, // K
    0.04025, // L
    0.02406, // M
    0.06749, // N
    0.07507, // O
    0.01929, // P
    0.00095, // Q
    0.05987, // R
    0.06327, // S
    0.09056, // T
    0.02758, // U
    0.00978, // V
    0.02360, // W
    0.00150, // X
    0.01974, // Y
    0.00074, // Z
];

/// Letter counts
pub fn letter_counts(text: &str) -> [usize; 26] {
    let mut counts = [0; 26];
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let idx = (c.to_ascii_lowercase() as u8 - b'a') as usize;
            counts[idx] += 1;
        }
    }
    counts
}

/// Chi squared
pub fn chi_squared(counts: &[usize; 26], total_letters: usize) -> f64 {
    if total_letters == 0 {
        return 0.0;
    }
    let mut chi_sq = 0.0;
    for i in 0..26 {
        let expected = ENGLISH_FREQUENCIES[i] * (total_letters as f64);
        if expected > 0.0 {
            let diff = (counts[i] as f64) - expected;
            chi_sq += (diff * diff) / expected;
        }
    }
    chi_sq
}

/// Computes a 0..=1 English fit score from precomputed letter counts.
pub(crate) fn english_fit_from_counts(counts: &[usize; 26], total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }

    let chi_sq = chi_squared(counts, total);
    // Rough normalization: 0 chi_sq is 1.0 fit, higher chi_sq is lower fit
    let max_expected_chi_sq = (total as f64) * 3.0; // arbitrary scale for 0-1 range
    if chi_sq >= max_expected_chi_sq {
        0.0
    } else {
        1.0 - (chi_sq / max_expected_chi_sq)
    }
}

/// English fit
pub fn english_fit(text: &str) -> f64 {
    let counts = letter_counts(text);
    let total: usize = counts.iter().sum();
    english_fit_from_counts(&counts, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that `english_fit_from_counts` returns 0.0 on empty counts, scores English-like counts high, and clamps extreme mismatch to 0.0.
    #[test]
    fn english_fit_from_counts_handles_empty_english_and_skewed_counts() {
        assert_eq!(english_fit_from_counts(&[0; 26], 0), 0.0);

        let mut english_like = [0usize; 26];
        for (i, &freq) in ENGLISH_FREQUENCIES.iter().enumerate() {
            english_like[i] = (freq * 1000.0) as usize;
        }
        let total: usize = english_like.iter().sum();
        assert!(english_fit_from_counts(&english_like, total) > 0.95);

        let mut all_z = [0usize; 26];
        all_z[25] = 100;
        assert_eq!(english_fit_from_counts(&all_z, 100), 0.0);
    }
}
