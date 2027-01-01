//! Dynamic Cargo package discovery and CLI output formatting for serial
//! `#[ignore = "realtime_budget"]` and `#[ignore = "same_run_ratio"]` timing
//! tests.

use std::fs;
use std::path::{Path, PathBuf};

use crate::timing_budget::{scan_workspace_timing_tests, ScannedTimingTest};

/// Binary name inside `repo-rules` that prints `-p <crate> ...` for every
/// workspace crate holding at least one `#[ignore = "realtime_budget"]` or
/// `#[ignore = "same_run_ratio"]` test.
pub const REALTIME_CRATES_BIN: &str = "realtime-budget-crates";

/// Extracts `name = "..."` from the `[package]` table of a `Cargo.toml` file.
pub fn package_name_from_manifest(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            if key.trim() == "name" {
                let val = val.trim();
                if let Some(unquoted) = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

/// Maps a repo-relative Rust source path (`crates/<dir>/...` or `xtask/...`)
/// to its package directory under `root` and its fallback directory name.
pub(crate) fn package_dir_for_source_path(
    root: &Path,
    rel_path: &str,
) -> Result<(PathBuf, String), String> {
    let normalized = rel_path.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("crates/") {
        let dir_name = rest
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("cannot derive crate directory from '{rel_path}'"))?;
        Ok((root.join("crates").join(dir_name), dir_name.to_string()))
    } else if normalized.starts_with("xtask/") {
        Ok((root.join("xtask"), "xtask".to_string()))
    } else {
        Err(format!(
            "timing test path '{rel_path}' is outside crates/ and xtask/"
        ))
    }
}

pub(crate) fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))
}

/// Resolves the Cargo package name that owns a repo-relative Rust source path
/// such as `crates/simbiguity-render/src/trace/tests.rs` or `xtask/src/walk_path.rs`.
pub fn crate_name_for_source_path(root: &Path, rel_path: &str) -> Result<String, String> {
    let (pkg_dir, fallback_name) = package_dir_for_source_path(root, rel_path)?;
    let manifest_path = pkg_dir.join("Cargo.toml");
    if manifest_path.is_file() {
        let text = read_text(&manifest_path)?;
        if let Some(name) = package_name_from_manifest(&text) {
            return Ok(name);
        }
    }
    Ok(fallback_name)
}

/// Returns the sorted, deduplicated Cargo package names that contain at least
/// one `#[ignore = "realtime_budget"]` or `#[ignore = "same_run_ratio"]` test
/// in `scanned`.
pub fn realtime_budget_crates_from_scanned(
    root: &Path,
    scanned: &[ScannedTimingTest],
) -> Result<Vec<String>, String> {
    let mut crates = Vec::new();
    for test in scanned.iter().filter(|t| t.runs_in_serial_budget_runner()) {
        let name = crate_name_for_source_path(root, &test.file)?;
        if !crates.contains(&name) {
            crates.push(name);
        }
    }
    crates.sort();
    Ok(crates)
}

/// Scans the workspace under `root` and returns the sorted, deduplicated Cargo
/// package names holding `#[ignore = "realtime_budget"]` or
/// `#[ignore = "same_run_ratio"]` tests.
pub fn realtime_budget_crates(root: &Path) -> Result<Vec<String>, String> {
    let scanned = scan_workspace_timing_tests(root)?;
    realtime_budget_crates_from_scanned(root, &scanned)
}

/// Formats package names as Cargo `-p <crate>` CLI flags.
pub fn format_cargo_package_flags(crates: &[String]) -> String {
    crates
        .iter()
        .map(|name| format!("-p {name}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Formats discovered real-time budget crates for CLI stdout: one package name
/// per line when `names_only` is true, or space-separated `-p <crate>` flags.
pub fn format_crate_output(crates: &[String], names_only: bool) -> String {
    if names_only {
        crates.join("\n")
    } else {
        format_cargo_package_flags(crates)
    }
}

#[cfg(test)]
#[path = "realtime_budget_crates_tests.rs"]
mod tests;
