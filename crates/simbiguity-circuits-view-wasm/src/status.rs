//! Status codes and the readable message behind the last failure.
//!
//! Every export that can fail returns an `i32`: `>= 0` is a result, `< 0` is
//! one of the codes below. After a negative code,
//! `circuits_view_last_error_ptr()` and `circuits_view_last_error_len()`
//! locate a UTF-8 message in linear memory. [`circuits_view_abi_version`]
//! reports which version of this browser API the bridge speaks, so JavaScript
//! can check it before calling anything else.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The handle is unknown or was freed.
pub const ERR_HANDLE: i32 = -1;
/// The index is out of range (a mesh that does not exist).
pub const ERR_INDEX: i32 = -5;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub fn fail(code: i32, message: impl Into<String>) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message.into());
    code
}

/// The last error message, for native callers and tests.
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

/// Address of the last error message (UTF-8).
#[no_mangle]
pub extern "C" fn circuits_view_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Length in bytes of the last error message.
#[no_mangle]
pub extern "C" fn circuits_view_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn circuits_view_abi_version() -> u32 {
    ABI_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failing call leaves its message where JS looks for it: the code
    /// comes back unchanged and the pointer/length pair spells the text.
    #[test]
    fn fail_records_the_message_for_js() {
        let code = fail(ERR_HANDLE, "no 3D view with handle 9");
        assert_eq!(code, ERR_HANDLE);
        assert_eq!(circuits_view_last_error_len(), 24);
        assert_eq!(last_error(), "no 3D view with handle 9");
    }

    /// A program that talks to this bridge from outside (a web page, say)
    /// first asks which version of the API it speaks. This first published
    /// naming, where every export starts with `circuits_view_`, is version 1;
    /// the number only changes when an export is renamed, removed, or changes
    /// meaning, so a wrapper written for version 1 knows it can trust every
    /// name it calls.
    #[test]
    fn circuits_view_bridge_reports_abi_version_1() {
        assert_eq!(circuits_view_abi_version(), 1);
        assert_eq!(circuits_view_abi_version(), ABI_VERSION);
    }
}
