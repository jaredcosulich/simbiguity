//! Status codes and the readable message behind the last failure.
//!
//! Every export that can fail returns an `i32`: `>= 0` is a result, `< 0` is
//! one of the codes below. After a negative code, `circuits_last_error_ptr()`
//! and `circuits_last_error_len()` locate a UTF-8 message in linear memory.
//! [`circuits_abi_version`] reports which version of this browser API the
//! bridge speaks, so JavaScript can check it before calling anything else.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The circuit handle is unknown or was freed.
pub const ERR_HANDLE: i32 = -1;
/// The node id does not belong to this circuit.
pub const ERR_NODE: i32 = -2;
/// The component id does not belong to this circuit.
pub const ERR_COMPONENT: i32 = -3;
/// The component is the wrong kind for this call (toggling a bulb).
pub const ERR_KIND: i32 = -4;
/// The index is past the end of the list (an issue that does not exist).
pub const ERR_INDEX: i32 = -5;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
    static OUT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub(crate) fn fail(code: i32, message: impl Into<String>) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message.into());
    code
}

/// Puts `s` in the shared output string and returns its length in bytes.
pub(crate) fn output(s: String) -> i32 {
    let len = s.len() as i32;
    OUT.with(|o| *o.borrow_mut() = s);
    len
}

/// The last error message, for native callers and tests.
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

/// Address of the last error message (UTF-8).
#[no_mangle]
pub extern "C" fn circuits_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Length in bytes of the last error message.
#[no_mangle]
pub extern "C" fn circuits_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn circuits_abi_version() -> u32 {
    ABI_VERSION
}

/// Address of the string the last string-returning export produced.
#[no_mangle]
pub extern "C" fn circuits_out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

/// Length in bytes of that string.
#[no_mangle]
pub extern "C" fn circuits_out_len() -> u32 {
    OUT.with(|o| o.borrow().len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that status failure updates the last error and out returns output.
    #[test]
    fn test_status_fail_and_out() {
        let code = fail(ERR_HANDLE, "circuit error");
        assert_eq!(code, ERR_HANDLE);
        assert_eq!(circuits_last_error_len(), 13);
        assert_eq!(last_error(), "circuit error");

        let len = output(String::from("test out"));
        assert_eq!(len, 8);
        assert_eq!(circuits_out_len(), 8);
        assert!(!circuits_out_ptr().is_null());
    }

    /// A program that talks to this bridge from outside (a web page, say)
    /// first asks which version of the API it speaks. This first published
    /// naming, where every export starts with `circuits_`, is version 1; the
    /// number only changes when an export is renamed, removed, or changes
    /// meaning, so a wrapper written for version 1 knows it can trust every
    /// name it calls.
    #[test]
    fn circuits_bridge_reports_abi_version_1() {
        assert_eq!(circuits_abi_version(), 1);
        assert_eq!(circuits_abi_version(), ABI_VERSION);
    }
}
