//! Package `include` whitelist matching, directory scanning, and uncompressed
//! tarball size / forbidden-file checks.

use std::fs;
use std::path::{Path, PathBuf};

use crate::publish::PublishError;

/// Uncompressed size ceiling (4 MiB) checked statically against each crate's
/// `include` whitelist. crates.io caps compressed uploads at 10 MB.
pub const MAX_PACKAGE_BYTES: u64 = 4 * 1024 * 1024;

/// Directories and files that must never be shipped inside a published crate.
const FORBIDDEN_PACKAGE_PREFIXES: &[&str] = &[
    "tests/",
    "site/",
    "capabilities/",
    "benches/",
    "capabilities.toml",
    "calibration.toml",
    "timing-inventory.toml",
];

/// Walks `dir` and returns every file matching `include` with its byte size,
/// sorted by relative path.
pub fn package_files(dir: &Path, include: &[String]) -> Result<Vec<(PathBuf, u64)>, PublishError> {
    let mut out = Vec::new();
    collect_matching(dir, dir, include, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn collect_matching(
    root: &Path,
    dir: &Path,
    include: &[String],
    out: &mut Vec<(PathBuf, u64)>,
) -> Result<(), PublishError> {
    let entries = fs::read_dir(dir)
        .map_err(|e| PublishError::Io(format!("reading {}: {e}", dir.display())))?;
    for entry in entries {
        let path = entry.map_err(|e| PublishError::Io(e.to_string()))?.path();
        let meta = fs::metadata(&path)
            .map_err(|e| PublishError::Io(format!("stat {}: {e}", path.display())))?;
        if meta.is_dir() {
            collect_matching(root, &path, include, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| PublishError::Io(e.to_string()))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if matches_include(&rel_str, include) {
                out.push((rel.to_path_buf(), meta.len()));
            }
        }
    }
    Ok(())
}

/// Minimal glob matcher supporting literal relative paths (`Cargo.toml`,
/// `build.rs`, `README.md`), recursive subtree patterns (`src/**`, `data/**`),
/// and single-directory wildcards (`*.rs`).
pub fn matches_include(rel_path: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pat| glob_match(pat, rel_path))
}

fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_start_matches("./").trim_start_matches('/');
    if let Some(prefix) = pattern.strip_suffix("/**") {
        path == prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    } else if let Some((head, tail)) = pattern.split_once('*') {
        path.starts_with(head)
            && path.ends_with(tail)
            && path.len() >= head.len() + tail.len()
            && !path[head.len()..path.len() - tail.len()].contains('/')
    } else {
        path == pattern
    }
}

/// Total uncompressed size in bytes of `files`.
pub fn package_size_bytes(files: &[(PathBuf, u64)]) -> u64 {
    files.iter().map(|(_, size)| *size).sum()
}

/// Returns any files in `files` that belong to forbidden non-library paths
/// (`tests/`, `site/`, `capabilities/`, fixtures).
pub fn forbidden_packaged_files(files: &[(PathBuf, u64)]) -> Vec<PathBuf> {
    files
        .iter()
        .filter_map(|(path, _)| {
            let s = path.to_string_lossy().replace('\\', "/");
            is_forbidden_path(&s).then(|| path.clone())
        })
        .collect()
}

pub(crate) fn is_forbidden_path(rel: &str) -> bool {
    let rel = rel.trim_start_matches("./").trim_start_matches('/');
    FORBIDDEN_PACKAGE_PREFIXES
        .iter()
        .any(|prefix| rel == prefix.trim_end_matches('/') || rel.starts_with(prefix))
}
