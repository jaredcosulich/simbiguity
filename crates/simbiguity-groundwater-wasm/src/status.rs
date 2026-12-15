//! Shared ABI version and thread-local last-error buffer for `simbiguity-groundwater-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Browser ABI version spoken by `groundwater_*` exports.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(crate) fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

pub(crate) fn set_error(msg: impl Into<String>) {
    let s = msg.into();
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        guard.push_str(&s);
    });
}

pub(crate) fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

pub(crate) fn last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}
