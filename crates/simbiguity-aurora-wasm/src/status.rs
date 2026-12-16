//! Thread-local error status and ABI version for `simbiguity-aurora-wasm`.

use std::cell::RefCell;
use std::string::String;

/// Browser ABI version spoken by `aurora_abi_version`.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(crate) fn clear_error() {
    LAST_ERROR.with(|slot| slot.borrow_mut().clear());
}

pub(crate) fn set_error(msg: impl Into<String>) {
    let text = msg.into();
    LAST_ERROR.with(|slot| *slot.borrow_mut() = text);
}

pub(crate) fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

pub(crate) fn last_error_len() -> usize {
    LAST_ERROR.with(|slot| slot.borrow().len())
}
