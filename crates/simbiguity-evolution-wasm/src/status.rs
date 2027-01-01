//! Error-string scratch buffer and ABI version for `simbiguity-evolution-wasm`.

use std::cell::RefCell;
use std::fmt::Write;
use std::string::String;

/// Browser API version spoken by `evolution_*` exports.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Clears the last-error message.
pub(crate) fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

/// Stores a new UTF-8 error message readable through `evolution_last_error_*`.
pub(crate) fn set_error(msg: &str) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        guard.push_str(msg);
    });
}

/// Formats `err` directly into the last-error buffer without an extra `String`.
#[inline(never)]
pub(crate) fn set_display_error(err: &dyn core::fmt::Display) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        let _ = write!(guard, "{err}");
    });
}

/// Maps a handle-guarded setter result onto the C-ABI `0 / -1` convention.
#[inline(never)]
pub(crate) fn map_unit_result(
    res: Option<Result<(), simbiguity_evolution::EvolutionError>>,
) -> i32 {
    match res {
        Some(Ok(())) => 0,
        Some(Err(e)) => {
            set_display_error(&e);
            -1
        }
        None => -1,
    }
}

/// Pointer to the last UTF-8 error message.
pub(crate) fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
pub(crate) fn last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}
