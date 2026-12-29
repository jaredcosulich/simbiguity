//! Browser ABI export record (`api/browser-abi/<engine>.txt`) parser, renderer,
//! compatibility checker, and writer.
//!
//! Each bridge commits its current `abi_version` together with the sorted set
//! of `extern "C"` export signatures promised at that version. Adding new
//! exports at the same version is allowed; removing or changing any recorded
//! signature fails the build and is refused by `xtask exports` until
//! `ABI_VERSION` is raised.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bridge_abi_version::rust_abi_version;
use crate::bridge_exports::{discover_bridges, BridgeInfo};

/// A bridge's committed browser ABI record (`api/browser-abi/<engine>.txt`):
/// the version number and the sorted set of `extern "C"` export signatures
/// promised at that version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbiRecord {
    /// Browser ABI version (`abi_version = N`).
    pub abi_version: u32,
    /// Sorted `extern "C"` export signatures promised at `abi_version`.
    pub signatures: BTreeSet<String>,
}

/// Filters a [`crate::public_api::listing`] string to its normalized
/// `extern "C" fn` signatures, stripping leading file and module prefixes so
/// moving an export between source files does not look like an ABI change.
pub(crate) fn abi_signatures_from_listing(listing: &str) -> BTreeSet<String> {
    let mut sigs = BTreeSet::new();
    for line in listing.lines() {
        let Some((_, rest)) = line.split_once(": ") else {
            continue;
        };
        let Some(extern_idx) = rest.find("extern \"C\" fn ") else {
            continue;
        };
        let before_extern = &rest[..extern_idx];
        let sig = match before_extern.rfind(" :: ") {
            Some(sep) => rest[sep + 4..].trim(),
            None => rest.trim(),
        };
        if !sig.is_empty() {
            sigs.insert(sig.to_string());
        }
    }
    sigs
}

/// Extracts the sorted `extern "C"` export signatures of a bridge crate by
/// reusing [`crate::public_api::listing`].
pub fn rust_abi_signatures(crate_dir: &Path) -> Result<BTreeSet<String>, String> {
    let text = crate::public_api::listing(crate_dir)?;
    Ok(abi_signatures_from_listing(&text))
}

/// Renders an [`AbiRecord`] to the plain-text format stored in
/// `api/browser-abi/<engine>.txt`: `abi_version = N` followed by one sorted
/// `extern "C"` signature per line.
pub fn render_abi_record(record: &AbiRecord) -> String {
    let mut out = format!("abi_version = {}\n", record.abi_version);
    for sig in &record.signatures {
        out.push_str(sig);
        out.push('\n');
    }
    out
}

/// Parses an [`AbiRecord`] from the contents of `api/browser-abi/<engine>.txt`.
pub fn parse_abi_record(text: &str) -> Result<AbiRecord, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines
        .next()
        .ok_or_else(|| "empty ABI record (missing `abi_version = N`)".to_string())?;
    let ver_str = first
        .strip_prefix("abi_version = ")
        .ok_or_else(|| format!("expected `abi_version = N` on first line, got `{first}`"))?;
    let abi_version = ver_str
        .trim()
        .parse::<u32>()
        .map_err(|e| format!("invalid abi_version `{ver_str}`: {e}"))?;
    let mut signatures = BTreeSet::new();
    for line in lines {
        if !line.contains("extern \"C\" fn ") {
            return Err(format!(
                "unexpected non-extern line in ABI record: `{line}`"
            ));
        }
        signatures.insert(line.to_string());
    }
    Ok(AbiRecord {
        abi_version,
        signatures,
    })
}

/// Pure merge step for `api/browser-abi/<engine>.txt`.
///
/// - When no record exists yet, creates one at `source_version` with `source_sigs`.
/// - When `source_version == existing.abi_version`, allows adding new exports
///   freely, but refuses to drop or change any recorded signature with a clear
///   message naming the bridge, the missing/changed signatures, and the fix.
/// - When `source_version > existing.abi_version`, rewrites the record at the
///   new version with `source_sigs`.
/// - When `source_version < existing.abi_version`, refuses (version regression).
pub fn merge_abi_record(
    existing: Option<&AbiRecord>,
    source_version: u32,
    source_sigs: &BTreeSet<String>,
    bridge: &BridgeInfo,
    const_rel_path: &str,
) -> Result<AbiRecord, String> {
    if let Some(rec) = existing {
        if source_version < rec.abi_version {
            return Err(format!(
                "{}: source ABI_VERSION ({}) is lower than recorded abi_version ({}) in api/browser-abi/{}.txt",
                bridge.engine, source_version, rec.abi_version, bridge.engine
            ));
        }
        if source_version == rec.abi_version {
            let dropped: Vec<&str> = rec
                .signatures
                .difference(source_sigs)
                .map(String::as_str)
                .collect();
            if !dropped.is_empty() {
                return Err(format!(
                    "{}: removed or changed export signature(s) at unchanged abi_version = {}:\n  - {}\nFix: raise ABI_VERSION in {} and in site/js/engines/{}.js, then run `cargo run -p xtask -- exports`",
                    bridge.engine,
                    rec.abi_version,
                    dropped.join("\n  - "),
                    const_rel_path,
                    bridge.module_stem,
                ));
            }
        }
    }
    Ok(AbiRecord {
        abi_version: source_version,
        signatures: source_sigs.clone(),
    })
}

/// Checks that no signature in `recorded` was removed or changed in `source_sigs`
/// unless `source_version > recorded.abi_version`.
pub fn check_abi_compatibility(
    recorded: &AbiRecord,
    source_version: u32,
    source_sigs: &BTreeSet<String>,
    bridge: &BridgeInfo,
    const_rel_path: &str,
) -> Result<(), String> {
    merge_abi_record(
        Some(recorded),
        source_version,
        source_sigs,
        bridge,
        const_rel_path,
    )
    .map(|_| ())
}

/// Computes the target path and rendered ABI record for one bridge without
/// modifying disk, returning an error if the bridge breaks its recorded ABI.
fn plan_bridge_abi_record(root: &Path, bridge: &BridgeInfo) -> Result<(PathBuf, String), String> {
    let rust_ver = rust_abi_version(bridge)?;
    let source_sigs = rust_abi_signatures(&bridge.crate_dir)?;
    let dest = bridge.abi_record_path(root);
    let existing = if dest.exists() {
        let text =
            fs::read_to_string(&dest).map_err(|e| format!("reading {}: {e}", dest.display()))?;
        Some(
            parse_abi_record(&text)
                .map_err(|e| format!("api/browser-abi/{}.txt: {e}", bridge.engine))?,
        )
    } else {
        None
    };
    let merged = merge_abi_record(
        existing.as_ref(),
        rust_ver.version,
        &source_sigs,
        bridge,
        &rust_ver.const_rel_path,
    )?;
    Ok((dest, render_abi_record(&merged)))
}

/// Writes or updates `api/browser-abi/<engine>.txt` for every bridge crate
/// under `root`. Refuses to drop or change any recorded signature while a
/// bridge's source `ABI_VERSION` equals its recorded version, leaving disk
/// untouched if any bridge fails validation.
pub fn write_abi_records(root: &Path) -> Result<(), String> {
    let bridges = discover_bridges(root)?;
    let mut planned: Vec<(PathBuf, String)> = Vec::with_capacity(bridges.len());
    let mut errors = Vec::new();

    for bridge in &bridges {
        match plan_bridge_abi_record(root, bridge) {
            Ok(entry) => planned.push(entry),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    let out_dir = root.join("api/browser-abi");
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    let mut written = 0usize;
    for (dest, rendered) in planned {
        let unchanged = fs::read_to_string(&dest).ok().as_deref() == Some(rendered.as_str());
        if !unchanged {
            fs::write(&dest, rendered).map_err(|e| format!("writing {}: {e}", dest.display()))?;
            written += 1;
        }
    }
    eprintln!(
        "browser-abi: checked {} bridge(s), wrote {} record(s)",
        bridges.len(),
        written
    );
    Ok(())
}

#[cfg(test)]
#[path = "bridge_abi_tests.rs"]
mod tests;
