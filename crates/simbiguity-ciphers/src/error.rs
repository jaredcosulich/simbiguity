#[derive(Debug, PartialEq, Eq)]
/// Cipher error
pub enum CipherError {
    /// Empty key
    EmptyKey,
    /// Key too long
    KeyTooLong,
}
