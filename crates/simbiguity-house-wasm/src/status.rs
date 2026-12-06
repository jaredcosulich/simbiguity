//! Status codes and the readable message behind the last failure.
//!
//! Every export that can fail returns an `i32`: `>= 0` is a result, `< 0` is
//! one of the codes below. After a negative code, `house_last_error_ptr()` and
//! `house_last_error_len()` locate a UTF-8 message in linear memory.

use std::cell::RefCell;
use std::string::String;

/// Success.
pub const OK: i32 = 0;
/// The handle is unknown or was freed.
pub const ERR_HANDLE: i32 = -1;
/// The index is out of range (a mesh or door that does not exist).
pub const ERR_INDEX: i32 = -5;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
    code
}

/// The last error message, for native callers and tests.
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn house_abi_version() -> u32 {
    ABI_VERSION
}

/// Address of the last error message (UTF-8).
#[no_mangle]
pub extern "C" fn house_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Length in bytes of the last error message.
#[no_mangle]
pub extern "C" fn house_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A web page asks the bridge which version of its API it speaks before
    /// calling anything else. This proves the export reports the same number
    /// as the `ABI_VERSION` constant, and that this first named version is 1;
    /// if an export is ever renamed, both must go up together.
    #[test]
    fn house_bridge_reports_abi_version_1() {
        assert_eq!(house_abi_version(), ABI_VERSION);
        assert_eq!(ABI_VERSION, 1);
    }
}
