//! Generates and checks `site/js/engines/<engine>.exports.js` from each
//! `crates/simbiguity-<engine>-wasm` bridge crate's `#[no_mangle]`
//! `extern "C" fn` exports, and re-exports the browser ABI record and version
//! checkers (`bridge_abi` and `bridge_abi_version`).
//!
//! ```text
//! cargo run -p xtask -- exports   # regenerate api/browser-abi/*.txt and site/js/engines/*.exports.js
//! ```
//!
//! Keeping each engine's `EXPORTS` array in its own generated file means
//! parallel plans no longer conflict on hand-sorted export lists inside
//! `site/js/engines/<engine>.js`, and staleness tests fail loudly whenever a
//! Rust bridge export changes without regenerating.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::bridge_abi::{
    check_abi_compatibility, merge_abi_record, parse_abi_record, render_abi_record,
    rust_abi_signatures, write_abi_records, AbiRecord,
};
pub use crate::bridge_abi_version::{
    parse_js_abi_version, parse_rust_abi_version_const, rust_abi_version,
    rust_abi_version_fn_returns_const, RustAbiVersion,
};

/// One `crates/simbiguity-<stem>-wasm` bridge crate and its engine names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeInfo {
    /// Directory `crates/simbiguity-<stem>-wasm`.
    pub crate_dir: PathBuf,
    /// Cargo package / directory name (`simbiguity-circuits-view-wasm`).
    pub crate_name: String,
    /// Export prefix (`circuits_view` for `simbiguity-circuits-view-wasm`).
    pub engine: String,
    /// JS module file stem (`circuits-view` for `simbiguity-circuits-view-wasm`).
    pub module_stem: String,
}

impl BridgeInfo {
    /// Path to the generated `site/js/engines/<module_stem>.exports.js`.
    pub fn exports_js_path(&self, root: &Path) -> PathBuf {
        root.join("site/js/engines")
            .join(format!("{}.exports.js", self.module_stem))
    }

    /// Path to the hand-written `site/js/engines/<module_stem>.js`.
    pub fn module_js_path(&self, root: &Path) -> PathBuf {
        root.join("site/js/engines")
            .join(format!("{}.js", self.module_stem))
    }

    /// Compiled WASM artifact filename (`simbiguity_<engine>_wasm.wasm`).
    pub fn wasm_file_name(&self) -> String {
        format!("simbiguity_{}_wasm.wasm", self.engine)
    }

    /// Path to the committed browser ABI export record `api/browser-abi/<engine>.txt`.
    pub fn abi_record_path(&self, root: &Path) -> PathBuf {
        root.join("api/browser-abi")
            .join(format!("{}.txt", self.engine))
    }
}

/// Parses a `crates/simbiguity-<stem>-wasm` directory path into a [`BridgeInfo`],
/// returning `None` for non-bridge directories.
pub fn bridge_info_from_dir(path: PathBuf) -> Option<BridgeInfo> {
    if !path.is_dir() {
        return None;
    }
    let name = path.file_name().and_then(|n| n.to_str())?;
    let middle = name
        .strip_prefix("simbiguity-")
        .and_then(|n| n.strip_suffix("-wasm"))?;
    Some(BridgeInfo {
        crate_dir: path.clone(),
        crate_name: name.to_string(),
        engine: middle.replace('-', "_"),
        module_stem: middle.to_string(),
    })
}

/// Discovers every `crates/simbiguity-*-wasm` directory under `root`, sorted
/// by `engine`.
pub fn discover_bridges(root: &Path) -> Result<Vec<BridgeInfo>, String> {
    let crates_dir = root.join("crates");
    let entries =
        fs::read_dir(&crates_dir).map_err(|e| format!("reading {}: {e}", crates_dir.display()))?;
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Some(info) = bridge_info_from_dir(path) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.engine.cmp(&b.engine));
    if out.is_empty() {
        return Err(format!(
            "no bridge crates found under {}",
            crates_dir.display()
        ));
    }
    Ok(out)
}

/// Lists sorted top-level `src/*.rs` production source files of a bridge crate,
/// skipping `tests.rs` and `*_tests.rs`.
pub(crate) fn bridge_src_rs_files(crate_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let src = crate_dir.join("src");
    let mut files: Vec<PathBuf> = fs::read_dir(&src)
        .map_err(|e| format!("reading {}: {e}", src.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            if !p.is_file() || p.extension().and_then(|e| e.to_str()) != Some("rs") {
                return false;
            }
            let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            file_name != "tests.rs" && !file_name.ends_with("_tests.rs")
        })
        .collect();
    files.sort();
    Ok(files)
}

/// Extracts every non-comment `extern "C" fn <name>` from Rust source text.
pub fn rust_exports_in_source(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if let Some(rest) = trimmed.split("extern \"C\" fn ").nth(1) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                names.insert(name);
            }
        }
    }
    names
}

/// Collects every `extern "C" fn` exported by a bridge crate's top-level
/// `src/*.rs` files (skipping `*_tests.rs` and `tests.rs`), matching the
/// documented browser ABI surface.
pub fn rust_exports(crate_dir: &Path) -> Result<BTreeSet<String>, String> {
    let mut names = BTreeSet::new();
    for path in bridge_src_rs_files(crate_dir)? {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        names.extend(rust_exports_in_source(&text));
    }
    Ok(names)
}

/// Renders the contents of `site/js/engines/<module_stem>.exports.js` for
/// `bridge` and its sorted `exports`.
pub fn render_exports_js(bridge: &BridgeInfo, exports: &BTreeSet<String>) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "// Generated by `cargo run -p xtask -- exports` from crates/{}/src/.\n",
        bridge.crate_name
    ));
    out.push_str("// Do not edit by hand.\n\n");
    out.push_str(&format!(
        "/** Every export of {}; checked when it loads. */\n",
        bridge.wasm_file_name()
    ));
    out.push_str("export const EXPORTS = Object.freeze([\n");
    for name in exports {
        out.push_str(&format!("  \"{name}\",\n"));
    }
    out.push_str("]);\n");
    out
}

/// Parses the quoted names inside `export const EXPORTS = Object.freeze([ ... ]);`.
pub fn parse_exports_js(text: &str) -> Result<BTreeSet<String>, String> {
    let start = text
        .find("export const EXPORTS = Object.freeze([")
        .ok_or_else(|| "missing `export const EXPORTS = Object.freeze([`".to_string())?;
    let body = &text[start..];
    let end = body
        .find("]);")
        .ok_or_else(|| "unterminated `EXPORTS` array".to_string())?;
    Ok(body[..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect())
}

/// Regenerates `site/js/engines/<engine>.exports.js` for every bridge crate
/// under `root`.
pub fn write_all(root: &Path) -> Result<(), String> {
    let bridges = discover_bridges(root)?;
    let out_dir = root.join("site/js/engines");
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;

    let mut written = 0usize;
    for bridge in &bridges {
        let exports = rust_exports(&bridge.crate_dir)?;
        let rendered = render_exports_js(bridge, &exports);
        let dest = bridge.exports_js_path(root);
        let unchanged = fs::read_to_string(&dest).ok().as_deref() == Some(rendered.as_str());
        if !unchanged {
            fs::write(&dest, rendered).map_err(|e| format!("writing {}: {e}", dest.display()))?;
            written += 1;
        }
    }
    eprintln!(
        "exports: checked {} bridge(s), wrote {} file(s)",
        bridges.len(),
        written
    );
    Ok(())
}

/// Summarizes missing and stale export names between expected Rust exports and
/// an existing `<engine>.exports.js` file body.
pub fn format_export_diff(expected: &BTreeSet<String>, actual: &str) -> String {
    let mut detail = Vec::new();
    if let Ok(found) = parse_exports_js(actual) {
        for name in expected.difference(&found) {
            detail.push(format!("missing `{name}`"));
        }
        for name in found.difference(expected) {
            detail.push(format!("stale `{name}`"));
        }
    }
    if detail.is_empty() {
        "formatting/header differs".to_string()
    } else {
        detail.join(", ")
    }
}

/// Checks one bridge's generated `site/js/engines/<engine>.exports.js` against
/// its Rust sources, returning `Ok(None)` when up to date or `Ok(Some(msg))`
/// with a regeneration hint on drift.
pub fn check_bridge(root: &Path, bridge: &BridgeInfo) -> Result<Option<String>, String> {
    let exports = rust_exports(&bridge.crate_dir)?;
    let expected = render_exports_js(bridge, &exports);
    let dest = bridge.exports_js_path(root);
    let rel = format!("site/js/engines/{}.exports.js", bridge.module_stem);
    let Ok(actual) = fs::read_to_string(&dest) else {
        return Ok(Some(format!(
            "{rel} is missing — run `cargo run -p xtask -- exports`"
        )));
    };
    if actual != expected {
        let summary = format_export_diff(&exports, &actual);
        return Ok(Some(format!(
            "{rel} is out of date ({summary}) — run `cargo run -p xtask -- exports`"
        )));
    }
    Ok(None)
}

/// Verifies every `site/js/engines/<engine>.exports.js` matches the Rust
/// exports in `crates/simbiguity-<engine>-wasm/src/`. Returns a descriptive
/// error naming `cargo run -p xtask -- exports` on any mismatch.
pub fn check_all(root: &Path) -> Result<(), String> {
    let bridges = discover_bridges(root)?;
    let mut issues = Vec::new();
    for bridge in &bridges {
        if let Some(issue) = check_bridge(root, bridge)? {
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
#[path = "bridge_exports_tests.rs"]
mod tests;
