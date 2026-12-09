//! Status codes and last-error buffer for `simbiguity-terrain-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Call succeeded.
pub const OK: i32 = 0;
/// Unknown or already-freed handle.
pub const ERR_HANDLE: i32 = -1;
/// Numeric parameter out of range or non-finite.
pub const ERR_PARAM: i32 = -2;
/// Mesh or buffer index out of range.
pub const ERR_INDEX: i32 = -3;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` in the thread-local error buffer and returns `code`.
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| {
        *e.borrow_mut() = message;
    });
    code
}

/// Pointer to the last UTF-8 error message.
pub fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
pub fn last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}
