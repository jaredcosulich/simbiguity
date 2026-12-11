use alloc::string::String;
/// Encipher
pub fn encipher(text: &str, shift: u8) -> String {
    let mut out = String::with_capacity(text.len());
    let shift = shift % 26;
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
            let shifted = (c as u8 - base + shift) % 26 + base;
            out.push(shifted as char);
        } else {
            out.push(c);
        }
    }
    out
}

/// Decipher
pub fn decipher(text: &str, shift: u8) -> String {
    encipher(text, 26 - (shift % 26))
}
