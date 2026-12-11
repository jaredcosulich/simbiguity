use crate::analysis::extract_letters;
use crate::error::CipherError;
use alloc::string::String;
use alloc::vec::Vec;

#[inline(never)]
pub(crate) fn parse_key(key: &str) -> Result<Vec<u8>, CipherError> {
    if key.is_empty() {
        return Err(CipherError::EmptyKey);
    }

    let key_bytes = extract_letters(key);
    if key_bytes.is_empty() {
        return Err(CipherError::EmptyKey);
    }
    if key_bytes.len() > 20 {
        return Err(CipherError::KeyTooLong);
    }

    Ok(key_bytes)
}

#[inline(never)]
fn transform(text: &str, key: &str, decipher: bool) -> Result<String, CipherError> {
    let key_bytes = parse_key(key)?;
    let mut out = String::with_capacity(text.len());
    let mut key_idx = 0usize;

    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
            let shift = key_bytes[key_idx % key_bytes.len()];
            let delta = if decipher { 26 - shift } else { shift };
            let shifted = (c as u8 - base + delta) % 26 + base;
            out.push(shifted as char);
            key_idx += 1;
        } else {
            out.push(c);
        }
    }

    Ok(out)
}

/// Encipher
pub fn encipher(text: &str, key: &str) -> Result<String, CipherError> {
    transform(text, key, false)
}

/// Decipher
pub fn decipher(text: &str, key: &str) -> Result<String, CipherError> {
    transform(text, key, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that `parse_key` extracts 0..26 shifts, ignores non-letter characters, and accepts keys up to 20 letters long.
    #[test]
    fn parse_key_accepts_valid_keys_up_to_twenty_letters() {
        assert_eq!(parse_key("La-Mp!").unwrap(), alloc::vec![11, 0, 12, 15]);
        assert_eq!(parse_key("ABCDEFGHIJKLMNOPQRST").unwrap().len(), 20);
    }

    /// Proves that `parse_key` returns `EmptyKey` on blank or punctuation-only strings and `KeyTooLong` past 20 letters.
    #[test]
    fn parse_key_rejects_empty_non_letter_and_overlong_keys() {
        assert_eq!(parse_key(""), Err(CipherError::EmptyKey));
        assert_eq!(parse_key("123-!@#"), Err(CipherError::EmptyKey));
        assert_eq!(
            parse_key("ABCDEFGHIJKLMNOPQRSTU"),
            Err(CipherError::KeyTooLong)
        );
    }
}
