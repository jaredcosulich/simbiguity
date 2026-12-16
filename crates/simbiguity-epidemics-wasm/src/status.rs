//! Status codes and last-error buffer for `simbiguity-epidemics-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Call succeeded.
pub const OK: i32 = 0;
/// Unknown or freed handle.
pub const ERR_HANDLE: i32 = -1;
/// Invalid parameter or scene configuration.
pub const ERR_PARAM: i32 = -2;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` in the thread-local error buffer and returns `code`.
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = message;
    });
    code
}

/// Pointer to the UTF-8 bytes of the most recent error message.
pub fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

/// Byte length of the most recent error message.
pub fn last_error_len() -> u32 {
    LAST_ERROR.with(|slot| slot.borrow().len() as u32)
}
