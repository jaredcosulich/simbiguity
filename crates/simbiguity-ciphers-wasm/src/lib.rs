//! WASM crate
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::manual_memcpy)]

extern crate alloc;
use core::slice;
use core::str;
use simbiguity_ciphers::{analysis, frequency, keyword, shift};

mod determinism;

/// Browser ABI version spoken by this bridge (`ciphers_abi_version`).
pub const ABI_VERSION: u32 = 1;

// C-compatible ABI version, verified by JS `loadBridge`
/// ABI version
#[no_mangle]
pub extern "C" fn ciphers_abi_version() -> u32 {
    ABI_VERSION
}

// Memory allocator for JS to pass strings
/// Alloc
#[no_mangle]
pub extern "C" fn ciphers_alloc(capacity: usize) -> *mut u8 {
    let mut buf = alloc::vec::Vec::with_capacity(capacity);
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

/// Free
#[no_mangle]
pub unsafe extern "C" fn ciphers_free(ptr: *mut u8, capacity: usize) {
    let _ = alloc::vec::Vec::from_raw_parts(ptr, 0, capacity);
}

// We write returned strings to a static buffer for simplicity in this demo.
// (In production, the engine would return length/ptr pairs that JS frees).
static mut OUT_BUF: alloc::vec::Vec<u8> = alloc::vec::Vec::new();

/// Out ptr
#[no_mangle]
pub unsafe extern "C" fn ciphers_out_ptr() -> *const u8 {
    OUT_BUF.as_ptr()
}

/// Out len
#[no_mangle]
pub unsafe extern "C" fn ciphers_out_len() -> usize {
    OUT_BUF.len()
}

/// Encipher shift
#[no_mangle]
pub unsafe extern "C" fn ciphers_encipher_shift(
    text_ptr: *const u8,
    text_len: usize,
    shift_amount: u8,
) {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    let out = shift::encipher(text, shift_amount);
    OUT_BUF = out.into_bytes();
}

/// Decipher shift
#[no_mangle]
pub unsafe extern "C" fn ciphers_decipher_shift(
    text_ptr: *const u8,
    text_len: usize,
    shift_amount: u8,
) {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    let out = shift::decipher(text, shift_amount);
    OUT_BUF = out.into_bytes();
}

// Returns 1 on success, 0 on error
/// Encipher keyword
#[no_mangle]
pub unsafe extern "C" fn ciphers_encipher_keyword(
    text_ptr: *const u8,
    text_len: usize,
    key_ptr: *const u8,
    key_len: usize,
) -> u32 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    let key = str::from_utf8_unchecked(slice::from_raw_parts(key_ptr, key_len));
    match keyword::encipher(text, key) {
        Ok(out) => {
            OUT_BUF = out.into_bytes();
            1
        }
        Err(_) => 0,
    }
}

// Returns 1 on success, 0 on error
/// Decipher keyword
#[no_mangle]
pub unsafe extern "C" fn ciphers_decipher_keyword(
    text_ptr: *const u8,
    text_len: usize,
    key_ptr: *const u8,
    key_len: usize,
) -> u32 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    let key = str::from_utf8_unchecked(slice::from_raw_parts(key_ptr, key_len));
    match keyword::decipher(text, key) {
        Ok(out) => {
            OUT_BUF = out.into_bytes();
            1
        }
        Err(_) => 0,
    }
}

/// English fit
#[no_mangle]
pub unsafe extern "C" fn ciphers_english_fit(text_ptr: *const u8, text_len: usize) -> f64 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    frequency::english_fit(text)
}

fn write_frequencies_to_out_buf(freqs: &[f64; 26]) {
    unsafe {
        OUT_BUF.clear();
        for &f in freqs {
            OUT_BUF.extend_from_slice(&f.to_le_bytes());
        }
    }
}

/// Writes the 26 ASCII letter frequencies (A–Z) of `text` as little-endian `f64`
/// values into the output buffer, or all zeros when `text` has no ASCII letters.
#[no_mangle]
pub unsafe extern "C" fn ciphers_letter_frequencies(text_ptr: *const u8, text_len: usize) {
    let text = if text_len == 0 {
        ""
    } else {
        str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len))
    };
    let counts = frequency::letter_counts(text);
    let total: usize = counts.iter().sum();
    let mut freqs = [0.0f64; 26];
    if total > 0 {
        let denom = total as f64;
        for i in 0..26 {
            freqs[i] = (counts[i] as f64) / denom;
        }
    }
    write_frequencies_to_out_buf(&freqs);
}

/// Writes the 26 reference English letter frequencies (A–Z) as little-endian
/// `f64` values into the output buffer.
#[no_mangle]
pub extern "C" fn ciphers_english_frequencies() {
    write_frequencies_to_out_buf(&frequency::ENGLISH_FREQUENCIES);
}

/// Index of coincidence
#[no_mangle]
pub unsafe extern "C" fn ciphers_index_of_coincidence(text_ptr: *const u8, text_len: usize) -> f64 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    analysis::index_of_coincidence(text)
}

/// Estimate key length
#[no_mangle]
pub unsafe extern "C" fn ciphers_estimate_key_length(text_ptr: *const u8, text_len: usize) -> u32 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    analysis::estimate_key_length(text) as u32
}

// Returns 1 on success, 0 on error
/// Recover key
#[no_mangle]
pub unsafe extern "C" fn ciphers_recover_key(text_ptr: *const u8, text_len: usize) -> u32 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    match analysis::recover_key(text) {
        Ok(key) => {
            OUT_BUF = key.into_bytes();
            1
        }
        Err(_) => 0,
    }
}

static mut FITS_BUF: [f64; 20] = [0.0; 20];

/// Fits ptr
#[no_mangle]
pub unsafe extern "C" fn ciphers_fits_ptr() -> *const f64 {
    FITS_BUF.as_ptr()
}

// Returns length on success, 0 on error
/// Column fit
#[no_mangle]
pub unsafe extern "C" fn ciphers_column_fit(
    text_ptr: *const u8,
    text_len: usize,
    key_ptr: *const u8,
    key_len: usize,
) -> u32 {
    let text = str::from_utf8_unchecked(slice::from_raw_parts(text_ptr, text_len));
    let key = str::from_utf8_unchecked(slice::from_raw_parts(key_ptr, key_len));
    match analysis::column_fit(text, key) {
        Ok(fits) => {
            let len = fits.len().min(20);
            for i in 0..len {
                FITS_BUF[i] = fits[i];
            }
            len as u32
        }
        Err(_) => 0,
    }
}

/// Runs a deterministic cipher and cryptanalysis probe for `(scenario, seed,
/// steps)` and returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn ciphers_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Re-runs the deterministic cipher probe for `steps + k` steps twice and
/// returns the fingerprint when both runs match bit-for-bit, or `0` on
/// mismatch.
#[no_mangle]
pub extern "C" fn ciphers_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the current `OUT_BUF` bytes (and
/// non-zero `FITS_BUF` column scores), falling back to a default determinism
/// probe when no output has been produced yet.
#[no_mangle]
pub extern "C" fn ciphers_fingerprint() -> u64 {
    // SAFETY: WASM is single-threaded; reads the bridge output buffers only.
    let out: &[u8] = unsafe { OUT_BUF.as_slice() };
    let fits: &[f64; 20] = unsafe { &FITS_BUF };
    let has_fits = fits.iter().any(|&v| v != 0.0);
    if out.is_empty() && !has_fits {
        return determinism::probe(0, 1, 1);
    }
    let mut fp = simbiguity_core::Fingerprint::new();
    if !out.is_empty() {
        fp.usize(out.len());
        fp.bytes(out);
    }
    if has_fits {
        fp.f64s(fits);
    }
    fp.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static OUT_BUF_LOCK: Mutex<()> = Mutex::new(());

    fn read_out_f64s() -> alloc::vec::Vec<f64> {
        let (ptr, len) = unsafe { (ciphers_out_ptr(), ciphers_out_len()) };
        let bytes = unsafe { slice::from_raw_parts(ptr, len) };
        let (chunks, rem) = bytes.as_chunks::<8>();
        assert!(
            rem.is_empty(),
            "output buffer byte length must be a multiple of 8"
        );
        chunks.iter().map(|c| f64::from_le_bytes(*c)).collect()
    }

    /// Proves that `ciphers_english_frequencies` writes all 26 Lewand (2000)
    /// English letter frequencies into the bridge output buffer with zero
    /// absolute difference from `simbiguity_ciphers::frequency::ENGLISH_FREQUENCIES`.
    #[test]
    fn english_table_over_the_bridge() {
        let _guard = OUT_BUF_LOCK.lock().unwrap();
        ciphers_english_frequencies();
        let got = read_out_f64s();
        assert_eq!(got.len(), 26);
        let max_diff = got
            .iter()
            .zip(frequency::ENGLISH_FREQUENCIES.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f64, f64::max);
        assert_eq!(max_diff, 0.0);
    }

    /// Proves that `ciphers_letter_frequencies` computes exact normalized
    /// ASCII letter fractions for `"AAB"` (A = 2/3 ≈ 0.6667, B = 1/3, rest 0).
    #[test]
    fn letter_frequencies_of_aab() {
        let _guard = OUT_BUF_LOCK.lock().unwrap();
        let text = "AAB";
        unsafe { ciphers_letter_frequencies(text.as_ptr(), text.len()) };
        let got = read_out_f64s();
        assert_eq!(got.len(), 26);
        assert!(
            (got[0] - 0.6667).abs() < 1e-4,
            "expected A ≈ 0.6667, got {}",
            got[0]
        );
        assert!((got[0] - (2.0 / 3.0)).abs() < 1e-12);
        assert!((got[1] - (1.0 / 3.0)).abs() < 1e-12);
        for (i, &v) in got.iter().enumerate().skip(2) {
            assert_eq!(v, 0.0, "letter index {i} should be 0.0");
        }
    }

    /// Proves that `ciphers_letter_frequencies` writes 26 zeros without
    /// dividing by zero for empty strings and text with no ASCII letters.
    #[test]
    fn letter_frequencies_of_empty_and_non_alpha_text() {
        let _guard = OUT_BUF_LOCK.lock().unwrap();
        for sample in ["", "12345 !@#$%\n\t—"] {
            unsafe { ciphers_letter_frequencies(sample.as_ptr(), sample.len()) };
            let got = read_out_f64s();
            assert_eq!(got.len(), 26);
            assert!(
                got.iter().all(|&v| v == 0.0 && !v.is_nan()),
                "expected all zeros for {sample:?}, got {got:?}"
            );
        }
    }
}
