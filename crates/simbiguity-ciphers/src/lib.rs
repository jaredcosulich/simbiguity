#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! Ciphers crate
//!
//! # Quickstart
//!
//! See `examples/ciphers_quickstart.rs` for the full Caesar shift example
//! (`cargo run -p simbiguity-ciphers --example ciphers_quickstart`).
//!
//! ```
//! use simbiguity_ciphers::shift::{decipher, encipher};
//!
//! let cipher = encipher("HELLO", 3);
//! assert_eq!(cipher, "KHOOR");
//! assert_eq!(decipher(&cipher, 3), "HELLO");
//! ```
#![deny(missing_docs)]
#![no_std]
extern crate alloc;

/// Analysis module
pub mod analysis;
/// Error module
pub mod error;
/// Frequency module
pub mod frequency;
/// Keyword module
pub mod keyword;
/// Shift module
pub mod shift;

pub use error::CipherError;
#[cfg(test)]
mod test_mod;
