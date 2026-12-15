#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![deny(missing_docs)]
//! # simbiguity-colour-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_colour`]: plain
//! `extern "C"` functions over numbers, in the same style as the other
//! bridges.
//!
//! **The contract.** Nothing is kept between calls: each scene export
//! (`colour_metamerism`, `colour_mixing`, `colour_blackbody`,
//! `colour_fading`, `colour_palette`) works out its answer, writes it as
//! JSON into one shared text buffer and returns its length in bytes (read
//! it at `colour_text_ptr()`). A negative return is a status code; the
//! reason waits at `colour_last_error_ptr()/colour_last_error_len()`.
//!
//! A light is passed as a temperature in kelvin for a black body, or `0`
//! for CIE daylight D65.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

mod determinism;
pub mod json;
pub mod scenes;

use std::cell::RefCell;
use std::string::String;

use simbiguity_colour::ColourError;

/// The version of this bridge's browser API. It goes up by one whenever
/// an export is renamed, removed, or changes meaning.
pub const ABI_VERSION: u32 = 1;

/// The colour library refused a parameter; the message says which and why.
pub const ERR_PARAM: i32 = -2;

thread_local! {
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn colour_error_message(err: ColourError) -> String {
    match err {
        ColourError::InvalidParameter(what) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(what);
            s
        }
        ColourError::UnknownPigment => String::from("no pigment has that id"),
        ColourError::UnknownMetal => String::from("no metal has that id"),
        ColourError::NoLight => String::from("the light gives off no visible light"),
        ColourError::NoMatch(de) => {
            let mut s = String::from("no mix of those pigments gets closer than ΔE00 ");
            json::push_fixed(&mut s, de, 2);
            s
        }
    }
}

/// Stores a scene's answer in the text buffer and returns its length, or
/// records the error and returns [`ERR_PARAM`].
fn reply(answer: Result<String, ColourError>) -> i32 {
    match answer {
        Ok(text) => {
            let len = text.len() as i32;
            TEXT.with(|t| *t.borrow_mut() = text);
            len
        }
        Err(e) => {
            LAST_ERROR.with(|m| *m.borrow_mut() = colour_error_message(e));
            ERR_PARAM
        }
    }
}

/// Reports [`ABI_VERSION`].
#[no_mangle]
pub extern "C" fn colour_abi_version() -> u32 {
    ABI_VERSION
}

/// The text buffer's address in linear memory.
#[no_mangle]
pub extern "C" fn colour_text_ptr() -> *const u8 {
    TEXT.with(|t| t.borrow().as_ptr())
}

/// The last error message's address in linear memory.
#[no_mangle]
pub extern "C" fn colour_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// The last error message's length in bytes.
#[no_mangle]
pub extern "C" fn colour_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// The two greens under light `kelvin` ([`scenes::metamerism`]).
#[no_mangle]
pub extern "C" fn colour_metamerism(kelvin: f64) -> i32 {
    reply(scenes::metamerism(kelvin))
}

/// Ultramarine and lead-tin yellow mixed in `steps` steps under light
/// `kelvin` ([`scenes::mixing`]).
#[no_mangle]
pub extern "C" fn colour_mixing(kelvin: f64, steps: u32) -> i32 {
    reply(scenes::mixing(kelvin, steps))
}

/// Black-body colours from `from` to `to` kelvin in `n` steps
/// ([`scenes::blackbody`]).
#[no_mangle]
pub extern "C" fn colour_blackbody(from: f64, to: f64, n: u32) -> i32 {
    reply(scenes::blackbody(from, to, n))
}

/// Vermilion and carmine lake aged by `amount` under light `kelvin`
/// ([`scenes::fading`]).
#[no_mangle]
pub extern "C" fn colour_fading(amount: f64, kelvin: f64) -> i32 {
    reply(scenes::fading(amount, kelvin))
}

/// Every pigment under light `kelvin` ([`scenes::palette`]).
#[no_mangle]
pub extern "C" fn colour_palette(kelvin: f64) -> i32 {
    reply(scenes::palette(kelvin))
}

/// Bit-exact 64-bit FNV-1a fingerprint of the last encoded JSON output buffer,
/// or of the default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn colour_fingerprint() -> u64 {
    TEXT.with(|t| {
        let text = t.borrow();
        if text.is_empty() {
            determinism::probe(0, 1, 1)
        } else {
            let mut fp = simbiguity_core::Fingerprint::new();
            fp.usize(text.len());
            fp.bytes(text.as_bytes());
            fp.finish()
        }
    })
}

/// Evaluates a fixed seeded colour science scene and returns the canonical
/// 64-bit FNV-1a fingerprint of its JSON output.
#[no_mangle]
pub extern "C" fn colour_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the colour probe at `steps + k` and
/// returns its canonical 64-bit FNV-1a fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn colour_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// The text buffer as a Rust string (for native tests).
pub fn text() -> String {
    TEXT.with(|t| t.borrow().clone())
}

/// The last error message as a Rust string (for native tests).
pub fn last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bridge reports the browser API version its JavaScript module
    /// (`site/js/engines/colour.js`) expects: 1.
    #[test]
    fn reports_its_abi_version() {
        assert_eq!(colour_abi_version(), 1);
    }

    /// A scene call returns the length of the JSON it wrote, and that JSON
    /// is waiting in the text buffer for the page to read.
    #[test]
    fn a_scene_reply_lands_in_the_text_buffer() {
        let len = colour_palette(0.0);
        assert!(len > 0);
        assert_eq!(text().len(), len as usize);
        assert!(text().starts_with("{\"light\":"));
        assert!(!colour_text_ptr().is_null());
    }

    /// A refused parameter returns ERR_PARAM and leaves a message saying
    /// why, so the page can show something better than a blank stage.
    #[test]
    fn a_refusal_leaves_a_reason() {
        assert_eq!(colour_mixing(0.0, 0), ERR_PARAM);
        assert!(last_error().contains("steps"), "{}", last_error());
        assert_eq!(colour_last_error_len() as usize, last_error().len());
        assert_eq!(colour_blackbody(5.0, 1.0, 10), ERR_PARAM);
        assert!(colour_metamerism(2200.0) > 0);
        assert!(colour_fading(0.5, 2200.0) > 0);
    }

    /// The page cannot call `last_error()`; it reads the reason straight
    /// out of WASM memory: `colour_last_error_len()` bytes starting at
    /// `colour_last_error_ptr()`, decoded as UTF-8. Asking for a mix in
    /// zero steps is refused, and the bytes read that way spell exactly
    /// the message the bridge recorded, which names the bad `steps`.
    #[test]
    fn the_last_error_reads_back_as_utf8_through_its_pointer() {
        assert_eq!(colour_mixing(0.0, 0), ERR_PARAM);
        let len = colour_last_error_len() as usize;
        assert!(len > 0);
        // SAFETY: the message lives in this thread's LAST_ERROR and no
        // other call replaces it while we read its `len` bytes.
        let bytes = unsafe { core::slice::from_raw_parts(colour_last_error_ptr(), len) };
        let message = core::str::from_utf8(bytes).unwrap();
        assert_eq!(message, last_error());
        assert!(message.contains("steps"), "{message}");
    }
}
