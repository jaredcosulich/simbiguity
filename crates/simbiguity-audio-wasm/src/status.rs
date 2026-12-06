//! Status codes and the last error message, shared by every export.
//!
//! A call that can fail returns an `i32`: zero or more is success, a negative
//! number is one of the codes below. The human-readable reason (for a CFL
//! violation, the full explanation) waits at
//! `sb_last_error_ptr()/sb_last_error_len()` as UTF-8.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The handle does not name a live session (or names the wrong kind).
pub const ERR_HANDLE: i32 = -1;
/// The engine refused a parameter; the message says which and why.
pub const ERR_PARAM: i32 = -2;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub(crate) fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
    code
}

/// The last error message's address in linear memory.
#[no_mangle]
pub extern "C" fn sb_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// The last error message's length in bytes.
#[no_mangle]
pub extern "C" fn sb_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The last error message as a Rust string (for native tests).
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// `fail` hands back the code it was given and leaves the message where
    /// the page can read it: as UTF-8 bytes at `sb_last_error_ptr` with
    /// length `sb_last_error_len` ("π ≈ 3.14" is 11 bytes: π and ≈ take two
    /// and three each).
    #[test]
    fn fail_records_the_message_for_the_page() {
        assert_eq!(fail(ERR_PARAM, "π ≈ 3.14".to_string()), ERR_PARAM);
        assert_eq!(last_error(), "π ≈ 3.14");
        assert_eq!(sb_last_error_len(), 11);
        // SAFETY: the pointer and length describe the thread's message string,
        // which is not changed between these calls.
        let bytes = unsafe {
            std::slice::from_raw_parts(sb_last_error_ptr(), sb_last_error_len() as usize)
        };
        assert_eq!(bytes, "π ≈ 3.14".as_bytes());
    }
}
