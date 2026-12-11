//! Ciphers crate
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
