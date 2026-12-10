fn main() {
    let text = "THEQUICKBROWNFOXJUMPSOVERTHELAZYDOG";
    let mut key_idx = 0;
    let key_bytes = vec![11, 4, 12, 14, 13];
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            let base = b'A';
            let shift = key_bytes[key_idx % key_bytes.len()];
            let shifted = (c as u8 - base + shift) % 26 + base;
            out.push(shifted as char);
            key_idx += 1;
        }
    }
    println!("{}", out);
}
