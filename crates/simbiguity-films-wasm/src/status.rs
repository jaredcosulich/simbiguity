//! Shared ABI version and thread-local error buffer for `simbiguity-films-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Browser ABI version spoken by `films_*` exports.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Clears the last recorded error message.
pub fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

/// Records `msg` as the last UTF-8 error message.
pub fn set_error(msg: String) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        guard.push_str(&msg);
    });
}

/// Pointer to the last UTF-8 error message.
pub fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
pub fn last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}
