//! Status codes and last-error storage shared by the moisture WASM exports.

use std::cell::RefCell;
use std::string::String;

/// Call succeeded.
pub const OK: i32 = 0;
/// Unknown or already-freed scene handle.
pub const ERR_HANDLE: i32 = -1;
/// Out-of-range parameter or invalid scene/liquid code.
pub const ERR_PARAM: i32 = -2;
/// Out-of-range mesh or texture index.
pub const ERR_INDEX: i32 = -3;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|slot| *slot.borrow_mut() = message);
    code
}

/// Pointer to the UTF-8 bytes of the last error message.
pub fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

/// Byte length of the last error message.
pub fn last_error_len() -> u32 {
    LAST_ERROR.with(|slot| slot.borrow().len() as u32)
}
