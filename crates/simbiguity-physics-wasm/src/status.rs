use std::cell::RefCell;
use std::string::String;

/// Status code: the call succeeded.
pub const OK: i32 = 0;
/// Status code: the session handle was 0, already freed, or never existed.
pub const ERR_HANDLE: i32 = -1;
/// Status code: a particle, body or cloth index was out of range.
pub const ERR_INDEX: i32 = -5;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(crate) fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
    code
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn physics_abi_version() -> u32 {
    ABI_VERSION
}

/// Address of the last error message (UTF-8) in linear memory.
#[no_mangle]
pub extern "C" fn physics_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Length in bytes of the last error message.
#[no_mangle]
pub extern "C" fn physics_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fail` returns the status code it was given and stores the message
    /// where JavaScript can read it: the length export reports the 10 bytes
    /// of "test error" and the pointer export is non-null.
    #[test]
    fn test_status_fail() {
        let code = fail(ERR_HANDLE, String::from("test error"));
        assert_eq!(code, ERR_HANDLE);
        assert_eq!(physics_last_error_len(), 10);
        let ptr = physics_last_error_ptr();
        assert!(!ptr.is_null());
    }

    /// A web page asks the bridge which version of its API it speaks before
    /// calling anything else. This proves the export reports the same number
    /// as the `ABI_VERSION` constant, and that this first named version is 1;
    /// if an export is ever renamed, both must go up together.
    #[test]
    fn physics_bridge_reports_abi_version_1() {
        assert_eq!(physics_abi_version(), ABI_VERSION);
        assert_eq!(ABI_VERSION, 1);
    }
}
