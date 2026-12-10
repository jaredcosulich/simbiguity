use crate::error::CipherError;
use alloc::string::String;
use alloc::vec::Vec;

/// Encipher
pub fn encipher(text: &str, key: &str) -> Result<String, CipherError> {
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

    let mut out = String::with_capacity(text.len());
    let mut key_idx = 0;

    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
            let shift = key_bytes[key_idx % key_bytes.len()];
            let shifted = (c as u8 - base + shift) % 26 + base;
            out.push(shifted as char);
            key_idx += 1;
        } else {
            out.push(c);
        }
    }

    Ok(out)
}

/// Decipher
pub fn decipher(text: &str, key: &str) -> Result<String, CipherError> {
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

    let mut out = String::with_capacity(text.len());
    let mut key_idx = 0;

    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
            let shift = key_bytes[key_idx % key_bytes.len()];
            let shifted = (c as u8 - base + 26 - shift) % 26 + base;
            out.push(shifted as char);
            key_idx += 1;
        } else {
            out.push(c);
        }
    }

    Ok(out)
}
