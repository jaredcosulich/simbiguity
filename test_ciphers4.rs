fn main() {
    let key = "LEMON";
    let pt = "THEQUICKBROWNFOXJUMPSOVERTHELAZYDOG";
    let key_bytes: Vec<u8> = key.chars().map(|c| c as u8 - b'A').collect();
    
    let mut out = String::new();
    let mut key_idx = 0;
    for c in pt.chars() {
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
