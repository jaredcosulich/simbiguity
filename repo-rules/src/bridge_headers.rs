//! Generates and checks C99/C11 headers (`crates/simbiguity-<engine>-wasm/include/simbiguity_<engine>.h`)
//! from each `crates/simbiguity-<engine>-wasm` bridge crate's `#[no_mangle]`
//! `extern "C" fn` exports.
//!
//! ```text
//! cargo run -p xtask -- headers   # regenerate crates/simbiguity-*-wasm/include/*.h
//! ```
//!
//! Every bridge export must use only the closed set of C-mappable Rust types
//! accepted by [`c_type`]. Keeping one generated header per bridge crate lets
//! game engines (C/C++, Godot GDExtension, Unity P/Invoke, Unreal) include the
//! exact ABI without an external bindgen dependency, while `repo-rules` tests
//! fail loudly whenever a Rust bridge signature drifts from its checked-in
//! header.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bridge_exports::{discover_bridges, BridgeInfo};
pub use crate::bridge_headers_parse::{crate_exports, parse_exports, source_uses_static_mut};
pub use crate::bridge_headers_render::{
    format_header_diff, format_prototype, parse_header_prototype_names, render_header,
};

/// A C99/C11 ABI type permitted in a bridge `extern "C"` export signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CType {
    /// Rust `u8` → C `uint8_t`.
    U8,
    /// Rust `u16` → C `uint16_t`.
    U16,
    /// Rust `u32` → C `uint32_t`.
    U32,
    /// Rust `u64` → C `uint64_t`.
    U64,
    /// Rust `i32` → C `int32_t`.
    I32,
    /// Rust `usize` → C `uintptr_t` (opaque handles and `size_t`-sized lengths).
    Usize,
    /// Rust `f32` → C `float`.
    F32,
    /// Rust `f64` → C `double`.
    F64,
    /// Rust `*const core::ffi::c_char` → C `const char*`.
    ConstCCharPtr,
    /// Rust `*const T` (for scalar `T`) → C `const <T>*`.
    ConstPtr(Box<CType>),
    /// Rust `*mut T` (for scalar `T`) → C `<T>*`.
    MutPtr(Box<CType>),
    /// Rust unit `()` (omitted return type) → C `void`.
    Void,
}

impl CType {
    /// Renders this type in C syntax using `<stdint.h>` / `<stddef.h>` names.
    pub fn as_c(&self) -> String {
        match self {
            CType::U8 => "uint8_t".to_string(),
            CType::U16 => "uint16_t".to_string(),
            CType::U32 => "uint32_t".to_string(),
            CType::U64 => "uint64_t".to_string(),
            CType::I32 => "int32_t".to_string(),
            CType::Usize => "uintptr_t".to_string(),
            CType::F32 => "float".to_string(),
            CType::F64 => "double".to_string(),
            CType::ConstCCharPtr => "const char*".to_string(),
            CType::ConstPtr(inner) => format!("const {}*", inner.as_c()),
            CType::MutPtr(inner) => format!("{}*", inner.as_c()),
            CType::Void => "void".to_string(),
        }
    }
}

impl fmt::Display for CType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_c())
    }
}

/// One parsed `extern "C" fn` export signature and its doc comment lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportSig {
    /// Exported symbol name (`<engine>_<rest>`).
    pub name: String,
    /// Ordered `(parameter_name, CType)` list.
    pub params: Vec<(String, CType)>,
    /// Return type, or `None` for a `void` function.
    pub ret: Option<CType>,
    /// `///` doc comment lines immediately preceding the export (and its attributes).
    pub doc: Vec<String>,
}

/// Maps a closed set of Rust FFI scalar/pointer types to [`CType`].
///
/// Supported types:
/// - `u8`, `u16`, `u32`, `u64`, `i32`, `usize`, `f32`, `f64`
/// - `*const T` and `*mut T` where `T` is one of the scalar types above
/// - `*const core::ffi::c_char` (or `*const c_char`)
/// - `()` (unit / `void`)
///
/// Any other type returns an `Err` naming the unmappable Rust type.
pub fn c_type(rust: &str) -> Result<CType, String> {
    let ty = rust.trim();
    if ty == "()" {
        return Ok(CType::Void);
    }
    if let Some(rest) = ty.strip_prefix("*const") {
        let inner = rest.trim();
        if matches!(inner, "core::ffi::c_char" | "std::ffi::c_char" | "c_char") {
            return Ok(CType::ConstCCharPtr);
        }
        let scalar = scalar_c_type(inner).ok_or_else(|| format!("unmappable type `{ty}`"))?;
        return Ok(CType::ConstPtr(Box::new(scalar)));
    }
    if let Some(rest) = ty.strip_prefix("*mut") {
        let inner = rest.trim();
        let scalar = scalar_c_type(inner).ok_or_else(|| format!("unmappable type `{ty}`"))?;
        return Ok(CType::MutPtr(Box::new(scalar)));
    }
    scalar_c_type(ty).ok_or_else(|| format!("unmappable type `{ty}`"))
}

fn scalar_c_type(ty: &str) -> Option<CType> {
    match ty {
        "u8" => Some(CType::U8),
        "u16" => Some(CType::U16),
        "u32" => Some(CType::U32),
        "u64" => Some(CType::U64),
        "i32" => Some(CType::I32),
        "usize" => Some(CType::Usize),
        "f32" => Some(CType::F32),
        "f64" => Some(CType::F64),
        _ => None,
    }
}

/// Path to the checked-in C header `crates/simbiguity-<stem>-wasm/include/simbiguity_<engine>.h`.
pub fn header_path(bridge: &BridgeInfo) -> PathBuf {
    bridge
        .crate_dir
        .join("include")
        .join(format!("simbiguity_{}.h", bridge.engine))
}

/// Regenerates `crates/simbiguity-<engine>-wasm/include/simbiguity_<engine>.h`
/// for every bridge crate under `root`.
pub fn write_all(root: &Path) -> Result<(), String> {
    let bridges = discover_bridges(root)?;
    let mut written = 0usize;
    for bridge in &bridges {
        let (sigs, singleton) = crate_exports(&bridge.crate_dir)?;
        let rendered = render_header(bridge, &sigs, singleton);
        let dest = header_path(bridge);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        let unchanged = fs::read_to_string(&dest).ok().as_deref() == Some(rendered.as_str());
        if !unchanged {
            fs::write(&dest, rendered).map_err(|e| format!("writing {}: {e}", dest.display()))?;
            written += 1;
        }
    }
    eprintln!(
        "headers: checked {} bridge(s), wrote {} file(s)",
        bridges.len(),
        written
    );
    Ok(())
}

/// Checks one bridge's checked-in C header against its Rust sources, returning
/// `Ok(None)` when up to date or `Ok(Some(msg))` with a regeneration hint on
/// drift.
pub fn check_bridge(bridge: &BridgeInfo) -> Result<Option<String>, String> {
    let (sigs, singleton) = crate_exports(&bridge.crate_dir)?;
    let expected = render_header(bridge, &sigs, singleton);
    let dest = header_path(bridge);
    let rel = format!(
        "crates/{}/include/simbiguity_{}.h",
        bridge.crate_name, bridge.engine
    );
    let Ok(actual) = fs::read_to_string(&dest) else {
        return Ok(Some(format!(
            "{rel} is missing — run `cargo run -p xtask -- headers`"
        )));
    };
    if actual != expected {
        let expected_names: BTreeSet<String> = sigs.iter().map(|s| s.name.clone()).collect();
        let summary = format_header_diff(&expected_names, &actual);
        return Ok(Some(format!(
            "{rel} is out of date ({summary}) — run `cargo run -p xtask -- headers`"
        )));
    }
    Ok(None)
}

/// Verifies every checked-in C header matches its Rust bridge crate sources.
/// Returns a descriptive error naming `cargo run -p xtask -- headers` on any
/// missing or stale header.
pub fn check_all(root: &Path) -> Result<(), String> {
    let bridges = discover_bridges(root)?;
    let mut issues = Vec::new();
    for bridge in &bridges {
        if let Some(issue) = check_bridge(bridge)? {
            issues.push(issue);
        }
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues.join("\n"))
    }
}

#[cfg(test)]
#[path = "bridge_headers_tests.rs"]
mod tests;
