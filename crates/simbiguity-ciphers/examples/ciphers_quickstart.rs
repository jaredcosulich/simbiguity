//! # Ciphers quickstart: classical Caesar shift of 3
//!
//! Enciphers `"HELLO"` with the classical Caesar shift of `3` to obtain
//! `"KHOOR"`, then deciphers it back to `"HELLO"` to verify the round-trip.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-ciphers --example ciphers_quickstart
//! ```

use simbiguity_ciphers::shift::{decipher, encipher};

struct Quickstart {
    ciphertext: String,
    recovered: String,
}

fn run() -> Quickstart {
    let ciphertext = encipher("HELLO", 3);
    let recovered = decipher(&ciphertext, 3);
    Quickstart {
        ciphertext,
        recovered,
    }
}

fn main() {
    let q = run();
    println!("Caesar cipher: shift = 3, plaintext = \"HELLO\"");
    println!("  enciphered: \"{}\" (textbook \"KHOOR\")", q.ciphertext);
    println!(
        "  deciphered: \"{}\" (round-trips to \"HELLO\")",
        q.recovered
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shifting `"HELLO"` forward by 3 letters produces the classical Caesar
    /// ciphertext `"KHOOR"`, and `decipher` with shift 3 recovers `"HELLO"`.
    #[test]
    fn caesar_shift_three_enciphers_hello() {
        let q = run();
        assert_eq!(q.ciphertext.len(), 5);
        assert_eq!(q.ciphertext, "KHOOR");
        assert_eq!(q.recovered, "HELLO");
    }
}
