//! Last-error storage and ABI version for `simbiguity-wind-wasm`.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::string::String;

use simbiguity_wind::WindError;

/// Browser API version (`wind_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(crate) fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

pub(crate) fn set_error(msg: &str) {
    LAST_ERROR.with(|e| {
        let mut s = e.borrow_mut();
        s.clear();
        s.push_str(msg);
    });
}

/// Formats a [`WindError`] into the thread-local error buffer using fixed-width
/// float formatting so the WASM binary avoids linking a second shortest-float
/// formatter alongside `readouts::format_readouts`.
pub(crate) fn set_wind_error(err: &WindError) {
    LAST_ERROR.with(|slot| {
        let mut s = slot.borrow_mut();
        s.clear();
        match err {
            WindError::InvalidDimensions { reason } => {
                let _ = write!(s, "invalid wind grid dimensions: {reason}");
            }
            WindError::InvalidParameter {
                name,
                value,
                expected,
            } => {
                let _ = write!(
                    s,
                    "invalid wind parameter `{name}` = {value:.4} (expected {expected})"
                );
            }
            WindError::SolverFailed { residual } => {
                let _ = write!(
                    s,
                    "mass-consistent wind solver failed to converge (residual {residual:.3e} s^-1)"
                );
            }
        }
    });
}

pub(crate) fn last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

pub(crate) fn last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `set_wind_error` formats every `WindError` variant into the
    /// thread-local last-error buffer without panicking.
    #[test]
    fn set_wind_error_formats_all_variants() {
        set_wind_error(&WindError::InvalidDimensions { reason: "bad grid" });
        assert!(last_error_len() > 0);
        set_wind_error(&WindError::InvalidParameter {
            name: "z0_m",
            value: -1.0,
            expected: "> 0",
        });
        assert!(last_error_len() > 0);
        set_wind_error(&WindError::SolverFailed { residual: 1e-2 });
        assert!(last_error_len() > 0);
        clear_error();
        assert_eq!(last_error_len(), 0);
    }
}
