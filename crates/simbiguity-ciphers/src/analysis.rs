use crate::error::CipherError;
use crate::frequency::{chi_squared, english_fit_from_counts, letter_counts};
use crate::keyword::parse_key;
use alloc::string::String;
use alloc::vec::Vec;

#[inline(never)]
pub(crate) fn extract_letters(text: &str) -> Vec<u8> {
    text.bytes()
        .filter(|b| b.is_ascii_alphabetic())
        .map(|b| b.to_ascii_lowercase() - b'a')
        .collect()
}

#[inline(never)]
fn column_counts(letters: &[u8], key_len: usize, col: usize) -> ([usize; 26], usize) {
    let mut counts = [0usize; 26];
    let mut total = 0usize;
    let mut idx = col;
    while idx < letters.len() {
        if let Some(&b) = letters.get(idx) {
            if let Some(slot) = counts.get_mut(b as usize) {
                *slot += 1;
            }
            total += 1;
        }
        idx += key_len;
    }
    (counts, total)
}

#[inline(never)]
fn shift_counts(raw: &[usize; 26], shift: usize) -> [usize; 26] {
    let mut shifted = [0usize; 26];
    for (i, slot) in shifted.iter_mut().enumerate() {
        let mut idx = i + shift;
        if idx >= 26 {
            idx -= 26;
        }
        *slot = raw.get(idx).copied().unwrap_or(0);
    }
    shifted
}

#[inline(never)]
fn ioc_from_counts(counts: &[usize; 26], n: usize) -> f64 {
    if n <= 1 {
        return 0.0;
    }
    let mut sum = 0usize;
    for &c in counts {
        sum += c * c.saturating_sub(1);
    }
    (sum as f64) / ((n * (n - 1)) as f64)
}

/// Index of coincidence
pub fn index_of_coincidence(text: &str) -> f64 {
    let counts = letter_counts(text);
    let n: usize = counts.iter().sum();
    ioc_from_counts(&counts, n)
}

fn mean_column_ics(letters: &[u8], max_k: usize) -> ([f64; 21], f64) {
    let mut ics = [0.0_f64; 21];
    let mut best_ic = 0.0_f64;

    let mut k = 1usize;
    while k <= max_k {
        let mut col_sum = 0.0_f64;
        let mut col_count = 0usize;
        let mut offset = 0usize;
        while offset < k {
            let (counts, m) = column_counts(letters, k, offset);
            if m > 1 {
                col_sum += ioc_from_counts(&counts, m);
                col_count += 1;
            }
            offset += 1;
        }
        if col_count > 0 {
            let mean = col_sum / (col_count as f64);
            ics[k] = mean;
            if mean > best_ic {
                best_ic = mean;
            }
        }
        k += 1;
    }

    (ics, best_ic)
}

fn kasiski_trigram_votes(letters: &[u8], max_k: usize) -> ([usize; 21], usize) {
    let mut votes = [0usize; 21];
    let mut max_votes = 0usize;
    let limit = letters.len().min(1000);
    if limit >= 6 {
        let mut i = 0usize;
        while i + 2 < limit {
            let a0 = letters[i];
            let a1 = letters[i + 1];
            let a2 = letters[i + 2];
            let mut j = i + 1;
            while j + 2 < limit {
                if letters[j] == a0 && letters[j + 1] == a1 && letters[j + 2] == a2 {
                    let dist = j - i;
                    let mut d = 2usize;
                    while d <= max_k {
                        #[allow(clippy::manual_is_multiple_of)]
                        if dist % d == 0 {
                            votes[d] += 1;
                            if votes[d] > max_votes {
                                max_votes = votes[d];
                            }
                        }
                        d += 1;
                    }
                }
                j += 1;
            }
            i += 1;
        }
    }
    (votes, max_votes)
}

fn select_key_length(
    ics: &[f64; 21],
    best_ic: f64,
    votes: &[usize; 21],
    max_votes: usize,
    max_k: usize,
) -> usize {
    let rand_ioc = 1.0 / 26.0;
    let threshold = rand_ioc + 0.85 * (best_ic - rand_ioc).max(0.0);
    let mut best_k = 1usize;
    let mut best_score = f64::NEG_INFINITY;
    let mut c = 1usize;
    while c <= max_k {
        if ics[c] >= threshold {
            let bonus = if c >= 2 && max_votes > 0 {
                0.003 * (votes[c] as f64) / (max_votes as f64)
            } else {
                0.0
            };
            let score = ics[c] + bonus;
            if score > best_score {
                best_score = score;
                best_k = c;
            }
        }
        c += 1;
    }

    let mut d = 1usize;
    while d < best_k {
        #[allow(clippy::manual_is_multiple_of)]
        if best_k % d == 0 && ics[d] >= threshold {
            return d;
        }
        d += 1;
    }
    best_k
}

fn best_column_shift(raw: &[usize; 26], total: usize) -> u8 {
    let mut best_shift = 0u8;
    let mut best_chi_sq = f64::MAX;

    for shift in 0..26u8 {
        let shifted = shift_counts(raw, shift as usize);
        let chi_sq = chi_squared(&shifted, total);
        if chi_sq < best_chi_sq {
            best_chi_sq = chi_sq;
            best_shift = shift;
        }
    }

    best_shift
}

/// Estimate key length (1..=20) using Friedman per-column index of coincidence
/// cross-checked with Kasiski trigram repeat distances.
pub fn estimate_key_length(text: &str) -> usize {
    let letters = extract_letters(text);
    let n = letters.len();
    if n <= 1 {
        return 1;
    }

    let max_k = (n / 2).clamp(1, 20);
    let (ics, best_ic) = mean_column_ics(&letters, max_k);
    let (votes, max_votes) = kasiski_trigram_votes(&letters, max_k);
    select_key_length(&ics, best_ic, &votes, max_votes, max_k)
}

/// Column fit: returns a 0..=1 English fit score for each letter of `key`.
pub fn column_fit(text: &str, key: &str) -> Result<Vec<f64>, CipherError> {
    let key_bytes = parse_key(key)?;
    let key_len = key_bytes.len();
    let letters = extract_letters(text);
    let mut fits = Vec::with_capacity(key_len);

    for (i, &shift) in key_bytes.iter().enumerate() {
        let (raw, total) = column_counts(&letters, key_len, i);
        let shifted = shift_counts(&raw, shift as usize);
        fits.push(english_fit_from_counts(&shifted, total));
    }

    Ok(fits)
}

/// Recover key
pub fn recover_key(text: &str) -> Result<String, CipherError> {
    let key_len = estimate_key_length(text);
    if key_len == 0 || key_len > 20 {
        return Err(CipherError::KeyTooLong);
    }

    let letters = extract_letters(text);
    let mut key = String::with_capacity(key_len);

    for i in 0..key_len {
        let (raw, total) = column_counts(&letters, key_len, i);
        let best_shift = best_column_shift(&raw, total);
        key.push((b'A' + best_shift) as char);
    }

    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that `extract_letters` folds ASCII case and strips punctuation so cryptanalysis operates solely on 0..26 letter indices.
    #[test]
    fn extract_letters_folds_case_and_strips_non_letters() {
        assert_eq!(extract_letters("Ab-Z! 123"), alloc::vec![0, 1, 25]);
        assert!(extract_letters("123 !@#").is_empty());
        assert!(extract_letters("").is_empty());
    }

    /// Proves that `mean_column_ics` peaks at the true period of a repeated monoalphabetic pattern and tracks `best_ic`.
    #[test]
    fn mean_column_ics_peaks_at_true_period() {
        let letters = extract_letters("ABABABABABABABAB");
        let (ics, best_ic) = mean_column_ics(&letters, 8);
        assert!((ics[2] - 1.0).abs() < 1e-9);
        assert!((best_ic - 1.0).abs() < 1e-9);
        assert!(ics[1] < ics[2]);
    }

    /// Proves that `kasiski_trigram_votes` detects repeated trigrams spaced by multiples of the key length and ignores too-short inputs.
    #[test]
    fn kasiski_trigram_votes_tallies_repeat_divisors() {
        let short = extract_letters("ABCAB");
        let (short_votes, short_max) = kasiski_trigram_votes(&short, 5);
        assert_eq!(short_max, 0);
        assert_eq!(short_votes[2], 0);

        // "ABC" starts at index 0 and repeats at index 6 (distance 6 -> divisors 2, 3, 6).
        let repeated = extract_letters("ABCXYZABC");
        let (votes, max_votes) = kasiski_trigram_votes(&repeated, 6);
        assert!(max_votes >= 1);
        assert!(votes[2] >= 1);
        assert!(votes[3] >= 1);
        assert!(votes[6] >= 1);
        assert_eq!(votes[4], 0);
    }

    /// Proves that `select_key_length` folds a harmonic multiple (like 8) down to its fundamental divisor (4) when the divisor clears the IC threshold.
    #[test]
    fn select_key_length_folds_harmonic_to_smallest_divisor() {
        let mut ics = [0.039; 21];
        ics[4] = 0.066;
        ics[8] = 0.067;
        let votes = [0usize; 21];
        assert_eq!(select_key_length(&ics, 0.067, &votes, 0, 12), 4);
    }

    /// Proves that `select_key_length` uses Kasiski votes to break near-equal IC ties between candidate key lengths.
    #[test]
    fn select_key_length_uses_kasiski_tiebreaker() {
        let mut ics = [0.039; 21];
        ics[5] = 0.066;
        ics[7] = 0.065;
        let mut votes = [0usize; 21];
        votes[7] = 10;
        votes[5] = 1;
        assert_eq!(select_key_length(&ics, 0.066, &votes, 10, 12), 7);
    }

    /// Proves that `best_column_shift` recovers a known Caesar shift on English prose and breaks zero-letter ties in alphabet order (`0` = `'A'`).
    #[test]
    fn best_column_shift_recovers_shift_and_handles_empty_column() {
        let empty = [0usize; 26];
        assert_eq!(best_column_shift(&empty, 0), 0);

        let sample =
            "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG AND THE NIGHT IS FULL OF STARS AND LIGHT";
        let shifted = crate::shift::encipher(sample, 11); // 'L' = 11
        let letters = extract_letters(&shifted);
        let (raw, total) = column_counts(&letters, 1, 0);
        assert_eq!(best_column_shift(&raw, total), 11);
    }

    /// Proves that `column_fit` rejects empty, non-letter, and overlong (>20 letter) keys with the appropriate `CipherError`.
    #[test]
    fn column_fit_validates_key_errors() {
        assert_eq!(column_fit("HELLO", ""), Err(CipherError::EmptyKey));
        assert_eq!(column_fit("HELLO", "123!"), Err(CipherError::EmptyKey));
        assert_eq!(
            column_fit("HELLO", "ABCDEFGHIJKLMNOPQRSTU"),
            Err(CipherError::KeyTooLong)
        );
    }
}
