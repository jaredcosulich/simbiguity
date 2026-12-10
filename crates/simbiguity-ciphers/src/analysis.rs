use crate::error::CipherError;
use crate::frequency::{chi_squared, letter_counts};
use crate::shift::encipher as shift_encipher;
use alloc::string::String;
use alloc::vec::Vec;

/// Index of coincidence
pub fn index_of_coincidence(text: &str) -> f64 {
    let counts = letter_counts(text);
    let n: usize = counts.iter().sum();
    if n <= 1 {
        return 0.0;
    }

    let mut sum = 0;
    for &c in &counts {
        sum += c * c.saturating_sub(1);
    }

    (sum as f64) / ((n * (n - 1)) as f64)
}

/// Estimate key length
pub fn estimate_key_length(text: &str) -> usize {
    let ioc = index_of_coincidence(text);
    let eng_ioc = 0.0655;
    let rand_ioc = 1.0 / 26.0;

    let letters: usize = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if letters <= 1 {
        return 1;
    }

    let num = eng_ioc - rand_ioc;
    let den = ioc - rand_ioc;

    if den <= 0.0 {
        return 20; // max bounded len
    }

    let kp = num / den;
    ((kp + 0.5) as usize).clamp(1, 20)
}

/// Column fit
pub fn column_fit(text: &str, key: &str) -> Result<Vec<f64>, CipherError> {
    if key.is_empty() {
        return Err(CipherError::EmptyKey);
    }

    let key_bytes: Vec<u8> = key
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase() as u8 - b'a')
        .collect();

    if key_bytes.is_empty() {
        return Err(CipherError::EmptyKey);
    }
    if key_bytes.len() > 20 {
        return Err(CipherError::KeyTooLong);
    }

    let key_len = key_bytes.len();
    let mut fits = Vec::with_capacity(key_len);

    let text_letters: String = text.chars().filter(|c| c.is_ascii_alphabetic()).collect();

    for (i, &shift) in key_bytes.iter().enumerate() {
        let mut col_text = String::new();
        for (j, c) in text_letters.chars().enumerate() {
            if j % key_len == i {
                col_text.push(c);
            }
        }

        let deciphered_col = shift_encipher(&col_text, 26 - shift);
        let counts = letter_counts(&deciphered_col);
        let total: usize = counts.iter().sum();
        let chi_sq = chi_squared(&counts, total);

        // Convert to 0-1 fit score.
        let max_expected_chi_sq = (total as f64) * 30.0;
        let fit = if chi_sq >= max_expected_chi_sq {
            0.0
        } else {
            1.0 - (chi_sq / max_expected_chi_sq)
        };
        fits.push(fit);
    }

    Ok(fits)
}

/// Recover key
pub fn recover_key(text: &str) -> Result<String, CipherError> {
    let key_len = estimate_key_length(text);
    if key_len == 0 || key_len > 20 {
        return Err(CipherError::KeyTooLong);
    }

    let text_letters: String = text.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    let mut key = String::with_capacity(key_len);

    for i in 0..key_len {
        let mut col_text = String::new();
        for (j, c) in text_letters.chars().enumerate() {
            if j % key_len == i {
                col_text.push(c);
            }
        }

        let mut best_shift = 0;
        let mut best_chi_sq = f64::MAX;

        for shift in 0..26 {
            let deciphered_col = shift_encipher(&col_text, 26 - shift);
            let counts = letter_counts(&deciphered_col);
            let chi_sq = chi_squared(&counts, counts.iter().sum());
            if chi_sq < best_chi_sq {
                best_chi_sq = chi_sq;
                best_shift = shift;
            }
        }

        key.push((b'A' + best_shift) as char);
    }

    Ok(key)
}
