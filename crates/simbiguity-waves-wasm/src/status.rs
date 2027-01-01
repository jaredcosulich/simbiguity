//! Status codes, `WaveError` formatting, and the last error message shared by
//! every export.
//!
//! A call that can fail returns an `i32`: zero or more is success, a negative
//! number is one of the codes below. The human-readable reason (for a CFL
//! violation, the full explanation) waits at
//! `waves_last_error_ptr()/waves_last_error_len()` as UTF-8.

#[cfg(not(target_os = "wasi"))]
use std::cell::RefCell;
use std::string::String;
#[cfg(target_os = "wasi")]
use std::sync::Mutex;

use simbiguity_waves::WaveError;

/// Success.
pub const OK: i32 = 0;
/// The handle does not name a live session (or names the wrong kind).
pub const ERR_HANDLE: i32 = -1;
/// The engine refused a parameter; the message says which and why.
pub const ERR_PARAM: i32 = -2;

#[cfg(not(target_os = "wasi"))]
thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

#[cfg(target_os = "wasi")]
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn with_last_error<R>(f: impl FnOnce(&String) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        LAST_ERROR.with(|e| f(&e.borrow()))
    }
    #[cfg(target_os = "wasi")]
    {
        let guard = match LAST_ERROR.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&guard)
    }
}

fn with_last_error_mut<R>(f: impl FnOnce(&mut String) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        LAST_ERROR.with(|e| f(&mut e.borrow_mut()))
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match LAST_ERROR.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }
}

/// Records `message` as the last error and returns `code`.
#[inline(never)]
pub(crate) fn fail(code: i32, message: String) -> i32 {
    with_last_error_mut(|e| *e = message);
    code
}

pub(crate) fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

pub(crate) fn push_fixed3(out: &mut String, value: f64) {
    if !value.is_finite() {
        out.push_str("NaN");
        return;
    }
    let abs = simbiguity_math::float::abs(value);
    let scaled = simbiguity_math::float::round(abs * 1000.0) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / 1000);
    out.push('.');
    let frac = scaled % 1000;
    out.push((b'0' + (frac / 100) as u8) as char);
    out.push((b'0' + ((frac / 10) % 10) as u8) as char);
    out.push((b'0' + (frac % 10) as u8) as char);
}

#[cold]
#[inline(never)]
pub(crate) fn wave_error_message(e: WaveError) -> String {
    match e {
        WaveError::InvalidParameter(what) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(what);
            s
        }
        WaveError::CflViolated { courant, limit } => {
            let mut s = String::from("time step too large: the wave would cross ");
            push_fixed3(&mut s, courant);
            s.push_str(" grid cells per step, but this scheme is only stable up to ");
            push_fixed3(&mut s, limit);
            s.push_str(". Shrink the time step or use a coarser grid.");
            s
        }
        WaveError::StiffnessNeedsFixedEnds => {
            String::from("stiffness needs both ends of the line to be fixed")
        }
        WaveError::OutOfBounds => String::from("position is outside the medium"),
    }
}

#[cold]
#[inline(never)]
pub(crate) fn refuse(e: WaveError) -> u32 {
    fail(ERR_PARAM, wave_error_message(e));
    0
}

/// The version of this bridge's browser API. It goes up by one whenever an export is renamed, removed, or changes meaning, so a JavaScript wrapper can refuse to run against a bridge it does not understand.
pub const ABI_VERSION: u32 = 1;

/// Reports [`ABI_VERSION`] so JavaScript can check compatibility before calling anything else.
#[no_mangle]
pub extern "C" fn waves_abi_version() -> u32 {
    ABI_VERSION
}

/// The last error message's address in linear memory.
#[no_mangle]
pub extern "C" fn waves_last_error_ptr() -> *const u8 {
    with_last_error(|e| e.as_ptr())
}

/// The last error message's length in bytes.
#[no_mangle]
pub extern "C" fn waves_last_error_len() -> u32 {
    with_last_error(|e| e.len() as u32)
}

/// The last error message as a Rust string (for native tests).
pub fn last_error() -> String {
    with_last_error(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// `fail` hands back the code it was given and leaves the message where
    /// the page can read it: as UTF-8 bytes at `waves_last_error_ptr` with
    /// length `waves_last_error_len` ("π ≈ 3.14" is 11 bytes: π and ≈ take two
    /// and three each).
    #[test]
    fn fail_records_the_message_for_the_page() {
        assert_eq!(fail(ERR_PARAM, "π ≈ 3.14".to_string()), ERR_PARAM);
        assert_eq!(last_error(), "π ≈ 3.14");
        assert_eq!(waves_last_error_len(), 11);
        // SAFETY: the pointer and length describe the thread's message string,
        // which is not changed between these calls.
        let bytes = unsafe {
            std::slice::from_raw_parts(waves_last_error_ptr(), waves_last_error_len() as usize)
        };
        assert_eq!(bytes, "π ≈ 3.14".as_bytes());
    }

    /// A web page asks the bridge which version of its API it speaks before
    /// calling anything else. This proves the export reports the same number
    /// as the `ABI_VERSION` constant, and that this first named version is 1;
    /// if an export is ever renamed, both must go up together.
    #[test]
    fn waves_bridge_reports_abi_version_1() {
        assert_eq!(waves_abi_version(), ABI_VERSION);
        assert_eq!(ABI_VERSION, 1);
    }

    /// `wave_error_message` and `refuse` format all `WaveError` variants cleanly
    /// without relying on `core::fmt`, handling NaN, negatives, and zero.
    #[test]
    fn wave_error_message_formats_all_variants() {
        let mut buf = String::new();
        push_fixed3(&mut buf, f64::NAN);
        assert_eq!(buf, "NaN");
        buf.clear();
        push_fixed3(&mut buf, -0.125);
        assert_eq!(buf, "-0.125");
        buf.clear();
        push_fixed3(&mut buf, 0.0);
        assert_eq!(buf, "0.000");

        assert_eq!(
            wave_error_message(WaveError::InvalidParameter("depth")),
            "invalid parameter: depth"
        );
        assert!(wave_error_message(WaveError::CflViolated {
            courant: 1.0,
            limit: 0.866
        })
        .contains("0.866"));
        assert!(wave_error_message(WaveError::StiffnessNeedsFixedEnds).contains("fixed"));
        assert!(wave_error_message(WaveError::OutOfBounds).contains("outside"));
        assert_eq!(refuse(WaveError::OutOfBounds), 0);
        assert!(last_error().contains("outside"));
    }
}
