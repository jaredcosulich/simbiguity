//! Status codes and last-error UTF-8 buffer for `simbiguity-plants-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Operation succeeded.
pub const OK: i32 = 0;
/// Unknown, zero, or freed handle.
pub const ERR_HANDLE: i32 = -1;
/// Invalid numeric argument, species, or scene code.
pub const ERR_PARAM: i32 = -2;
/// Out-of-range mesh index.
pub const ERR_INDEX: i32 = -3;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Records `message` as the last error and returns `code`.
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = message;
    });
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
