//! Status codes and last-error UTF-8 buffer for `simbiguity-plants-wasm`.

use std::cell::RefCell;
use std::string::String;

use simbiguity_plants::PlantError;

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
#[inline(never)]
pub fn fail(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = message;
    });
    code
}

/// Records a static error string as the last error and returns `code`.
#[inline(never)]
pub fn fail_static(code: i32, message: &'static str) -> i32 {
    LAST_ERROR.with(|slot| {
        let mut s = slot.borrow_mut();
        s.clear();
        s.push_str(message);
    });
    code
}

/// Formats a [`PlantError`] into the last-error buffer without pulling in `core::fmt`.
#[inline(never)]
pub fn fail_plant_error(err: PlantError) -> i32 {
    LAST_ERROR.with(|slot| {
        let mut s = slot.borrow_mut();
        s.clear();
        match err {
            PlantError::InvalidParameter(msg) => {
                s.push_str("invalid parameter: ");
                s.push_str(msg);
            }
            PlantError::InvalidLightDirection => {
                s.push_str("light direction must be finite and non-zero");
            }
            PlantError::InvalidDayOfYear => {
                s.push_str("day of year must be finite and in 1..=366");
            }
            PlantError::InvalidSpecies(msg) => {
                s.push_str("invalid species parameter: ");
                s.push_str(msg);
            }
        }
    });
    ERR_PARAM
}

/// Pointer to the UTF-8 bytes of the last error message.
pub fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

/// Byte length of the last error message.
pub fn last_error_len() -> u32 {
    LAST_ERROR.with(|slot| slot.borrow().len() as u32)
}
