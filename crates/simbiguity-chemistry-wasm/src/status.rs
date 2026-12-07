//! Status codes and the last error message, shared by every export.
//!
//! A call that can fail returns an `i32`: zero or more is success, a negative
//! number is one of the codes below. The human-readable reason waits at
//! `chemistry_last_error_ptr()/chemistry_last_error_len()` as UTF-8.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The handle does not name a live scene.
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

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn chemistry_abi_version() -> u32 {
    ABI_VERSION
}

/// The last error message's address in linear memory.
#[no_mangle]
pub extern "C" fn chemistry_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// The last error message's length in bytes.
#[no_mangle]
pub extern "C" fn chemistry_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The last error message as a Rust string (for native tests).
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Failing records the message and hands back the code, so an export
    /// can `return fail(code, why)` in one line; the pointer and length JS
    /// reads describe exactly that message.
    #[test]
    fn chemistry_fail_records_the_message_js_reads() {
        assert_eq!(fail(ERR_PARAM, String::from("bad lux")), ERR_PARAM);
        assert_eq!(last_error(), "bad lux");
        // SAFETY: ptr/len describe the current error string.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                chemistry_last_error_ptr(),
                chemistry_last_error_len() as usize,
            )
        };
        assert_eq!(bytes, b"bad lux");
    }

    /// A web page asks the bridge which version of its API it speaks before
    /// calling anything else. This proves the export reports the same number
    /// as the `ABI_VERSION` constant, and that this first named version is 1;
    /// if an export is ever renamed, both must go up together.
    #[test]
    fn chemistry_bridge_reports_abi_version_1() {
        assert_eq!(chemistry_abi_version(), ABI_VERSION);
        assert_eq!(ABI_VERSION, 1);
    }
}
