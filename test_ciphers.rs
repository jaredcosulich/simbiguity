fn main() {
    let key = "LEMON";
    let pt = "THEQUICKBROWNFOXJUMPSOVERTHELAZYDOG";
    let key_bytes: Vec<u8> = key.chars().map(|c| c as u8 - b'A').collect();
    println!("{:?}", key_bytes);
}
