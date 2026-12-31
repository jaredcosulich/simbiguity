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
//! # simbiguity-materials-wasm
//!
//! A hand-written browser bridge for [`simbiguity_materials`]: plain
//! `extern "C"` functions over numbers and a shared JSON text buffer, in the
//! same style as `simbiguity-colour-wasm`.
//!
//! **The contract.** Nothing is allocated across calls: each query export
//! (`materials_list`, `materials_entry`, `materials_friction`,
//! `materials_surface`) writes its JSON answer into one shared text buffer and
//! returns its byte length (read at `materials_text_ptr()`). A negative return
//! is an error code; the UTF-8 reason waits at
//! `materials_last_error_ptr()` / `materials_last_error_len()`.

mod determinism;
pub(crate) mod json;
pub(crate) mod sources_json;

use std::cell::RefCell;
use std::string::String;

use simbiguity_materials::{Material, MaterialError};

/// The version of this bridge's browser API. It goes up by one whenever an
/// export is renamed, removed, or changes meaning.
pub const ABI_VERSION: u32 = 1;

/// Material index was out of range for the catalog.
pub const ERR_INDEX: i32 = -2;

/// A finish code or wetness parameter was refused.
pub const ERR_PARAM: i32 = -3;

thread_local! {
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn set_error(code: i32, message: String) -> i32 {
    LAST_ERROR.with(|e| *e.borrow_mut() = message);
    code
}

fn write_text(text: String) -> i32 {
    let len = text.len() as i32;
    TEXT.with(|t| *t.borrow_mut() = text);
    len
}

fn catalog_entry(index: u32) -> Result<&'static Material, i32> {
    let all = simbiguity_materials::all();
    all.get(index as usize).ok_or_else(|| {
        let mut msg = String::from("material index out of range");
        if all.is_empty() {
            msg.push_str(" (catalog is empty)");
        }
        set_error(ERR_INDEX, msg)
    })
}

fn material_error_message(err: MaterialError) -> String {
    match err {
        MaterialError::UnknownMaterial => String::from("no material has that id"),
        MaterialError::NoData(what) => {
            let mut s = String::from("this material has no ");
            s.push_str(what);
            s.push_str(" data");
            s
        }
        MaterialError::InvalidParameter(what) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(what);
            s
        }
    }
}

/// Reports [`ABI_VERSION`].
#[no_mangle]
pub extern "C" fn materials_abi_version() -> u32 {
    ABI_VERSION
}

/// The text buffer's address in linear memory.
#[no_mangle]
pub extern "C" fn materials_text_ptr() -> *const u8 {
    TEXT.with(|t| t.borrow().as_ptr())
}

/// The last error message's address in linear memory.
#[no_mangle]
pub extern "C" fn materials_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// The last error message's length in bytes.
#[no_mangle]
pub extern "C" fn materials_last_error_len() -> u32 {
    LAST_ERROR.with(|e| e.borrow().len() as u32)
}

/// Number of entries in the material catalog.
#[no_mangle]
pub extern "C" fn materials_count() -> u32 {
    simbiguity_materials::all().len() as u32
}

/// Writes the catalog index (every entry's `index`, `id`, `name`, `phase`,
/// and `metal`) as JSON into the text buffer and returns its byte length.
#[no_mangle]
pub extern "C" fn materials_list() -> i32 {
    write_text(json::list_json(simbiguity_materials::all()))
}

/// Writes the catalog bibliography ([`simbiguity_materials::SOURCES`], each
/// with `key`, `title`, and `locator`) as JSON into the text buffer and
/// returns its byte length.
#[no_mangle]
pub extern "C" fn materials_sources() -> i32 {
    write_text(sources_json::sources_json(simbiguity_materials::SOURCES))
}

/// Writes material `index`'s look, mechanics, heat, and sound properties as
/// JSON into the text buffer and returns its byte length, or [`ERR_INDEX`].
#[no_mangle]
pub extern "C" fn materials_entry(index: u32) -> i32 {
    match catalog_entry(index) {
        Ok(m) => write_text(json::entry_json(m)),
        Err(code) => code,
    }
}

/// Writes material `index`'s per-property citation source keys as JSON into
/// the text buffer and returns its byte length, or [`ERR_INDEX`].
#[no_mangle]
pub extern "C" fn materials_entry_sources(index: u32) -> i32 {
    match catalog_entry(index) {
        Ok(m) => write_text(sources_json::entry_sources_json(m)),
        Err(code) => code,
    }
}

/// Writes the static and kinetic friction between catalog materials `a` and
/// `b` as JSON into the text buffer and returns its byte length, or
/// [`ERR_INDEX`].
#[no_mangle]
pub extern "C" fn materials_friction(a: u32, b: u32) -> i32 {
    let mat_a = match catalog_entry(a) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let mat_b = match catalog_entry(b) {
        Ok(m) => m,
        Err(code) => return code,
    };
    write_text(json::friction_json(mat_a, mat_b))
}

/// Evaluates material `index`'s surface under `finish` (`0` raw, `1` polished,
/// `2` worn, `3` varnished) and `wetness` (`0..=1`), writing the JSON answer
/// into the text buffer and returning its byte length, or [`ERR_INDEX`] /
/// [`ERR_PARAM`].
#[no_mangle]
pub extern "C" fn materials_surface(index: u32, finish: u32, wetness: f64) -> i32 {
    let mat = match catalog_entry(index) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let Some(fin) = json::decode_finish(finish) else {
        return set_error(
            ERR_PARAM,
            String::from("unknown finish code (expected 0 raw, 1 polished, 2 worn, 3 varnished)"),
        );
    };
    match json::surface_json(mat, fin, wetness) {
        Ok(text) => write_text(text),
        Err(err) => set_error(ERR_PARAM, material_error_message(err)),
    }
}

/// Bit-exact 64-bit FNV-1a fingerprint of the last encoded JSON output buffer,
/// or of the default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn materials_fingerprint() -> u64 {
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

/// Evaluates deterministic material catalog queries and returns their 64-bit
/// FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn materials_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the material catalog probe at
/// `steps + k` and returns its 64-bit FNV-1a fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn materials_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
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

    fn index_of(id: &str) -> u32 {
        simbiguity_materials::all()
            .iter()
            .position(|m| m.id == id)
            .expect("catalog material id") as u32
    }

    /// The bridge reports the browser API version its JavaScript module
    /// (`site/js/engines/materials.js`) expects: 1.
    #[test]
    fn reports_its_abi_version() {
        assert_eq!(materials_abi_version(), 1);
    }

    /// `materials_count` and `materials_list` reflect the shared catalog and
    /// write the JSON summary into the text buffer.
    #[test]
    fn count_and_list_reflect_the_catalog() {
        let count = materials_count();
        assert_eq!(count as usize, simbiguity_materials::all().len());
        assert!(count > 0);
        let len = materials_list();
        assert!(len > 0);
        assert_eq!(text().len(), len as usize);
        assert!(text().starts_with('['));
        assert!(!materials_text_ptr().is_null());
    }

    /// Query exports write valid JSON into the text buffer for catalog entries,
    /// pair friction, and modified surfaces.
    #[test]
    fn entry_friction_and_surface_write_json_to_text_buffer() {
        let oak = index_of("oak");
        let concrete = index_of("concrete");

        let entry_len = materials_entry(oak);
        assert!(entry_len > 0);
        assert_eq!(text().len(), entry_len as usize);
        assert!(text().contains("\"id\":\"oak\""));

        let fric_len = materials_friction(oak, concrete);
        assert!(fric_len > 0);
        assert!(text().contains("\"a\":\"oak\",\"b\":\"concrete\""));

        let surf_len = materials_surface(oak, 1, 0.5);
        assert!(surf_len > 0);
        assert!(text().contains("\"finish\":\"polished\""));
        assert!(text().contains("\"wetness\":0.500"));
    }

    /// `materials_sources` writes the bibliography array and
    /// `materials_entry_sources` writes per-property citation keys or returns
    /// `ERR_INDEX` for out-of-range indices.
    #[test]
    fn sources_and_entry_sources_write_citations_and_reject_oob() {
        let bib_len = materials_sources();
        assert!(bib_len > 0);
        assert_eq!(text().len(), bib_len as usize);
        assert!(text().starts_with('['));
        assert!(text().contains("\"key\":\"estimate\""));

        let oak = index_of("oak");
        let oak_len = materials_entry_sources(oak);
        assert!(oak_len > 0);
        assert_eq!(text().len(), oak_len as usize);
        assert!(text().contains("\"id\":\"oak\""));
        assert!(text().contains("\"density\":\""));

        let oob = materials_count();
        assert_eq!(materials_entry_sources(oob), ERR_INDEX);
        assert!(last_error().contains("out of range"), "{}", last_error());
    }

    /// Out-of-range catalog indices return `ERR_INDEX` and leave a UTF-8 error
    /// message readable through `materials_last_error_ptr`/`len`.
    #[test]
    fn out_of_range_index_sets_last_error_through_pointer() {
        let oob = materials_count();
        assert_eq!(materials_entry(oob), ERR_INDEX);
        assert_eq!(materials_friction(0, oob), ERR_INDEX);
        assert_eq!(materials_friction(oob, 0), ERR_INDEX);
        assert_eq!(materials_surface(oob, 0, 0.0), ERR_INDEX);

        let len = materials_last_error_len() as usize;
        assert!(len > 0);
        // SAFETY: `LAST_ERROR` lives in this thread and is not mutated while
        // reading its `len` UTF-8 bytes.
        let bytes = unsafe { core::slice::from_raw_parts(materials_last_error_ptr(), len) };
        let message = core::str::from_utf8(bytes).expect("utf-8 error message");
        assert_eq!(message, last_error());
        assert!(message.contains("out of range"), "{message}");
    }

    /// Invalid finish codes, out-of-range wetness, and lookless materials return
    /// `ERR_PARAM` with a human-readable error message.
    #[test]
    fn invalid_surface_parameters_return_err_param() {
        let oak = index_of("oak");
        assert_eq!(materials_surface(oak, 99, 0.0), ERR_PARAM);
        assert!(last_error().contains("finish"), "{}", last_error());

        assert_eq!(materials_surface(oak, 0, 1.5), ERR_PARAM);
        assert!(
            last_error().contains("invalid parameter"),
            "{}",
            last_error()
        );

        let air = index_of("air");
        assert_eq!(materials_surface(air, 0, 0.0), ERR_PARAM);
        assert!(last_error().contains("no look data"), "{}", last_error());
    }

    /// `materials_fingerprint` hashes the text buffer when populated and falls
    /// back to the default determinism probe when empty, and det exports match.
    #[test]
    fn fingerprint_and_det_exports_are_deterministic() {
        TEXT.with(|t| t.borrow_mut().clear());
        assert_eq!(materials_fingerprint(), materials_det_probe(0, 1, 1));

        let oak = index_of("oak");
        assert!(materials_entry(oak) > 0);
        let fp1 = materials_fingerprint();
        let fp2 = materials_fingerprint();
        assert_eq!(fp1, fp2);
        assert_ne!(fp1, 0);

        let probe = materials_det_probe(0, 1, 3);
        let replay = materials_det_replay(0, 1, 2, 1);
        assert_eq!(probe, replay);
        assert_ne!(probe, 0);
    }
}
