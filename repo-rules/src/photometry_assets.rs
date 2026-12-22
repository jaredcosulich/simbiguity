//! Photometric `.ies` asset license manifest and SHA-256 checksum audit rules.
//!
//! Walks the entire repository tree for `*.ies` files and verifies that every
//! photometric file is declared in `crates/simbiguity-render/photometry/manifest.json`
//! with a valid SPDX licence identifier, origin metadata, and matching FIPS 180-4
//! SHA-256 digest. Zero external dependencies: reuses [`crate::json`] and
//! [`crate::sha256`].

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::sha256::{is_valid_sha256_hex, sha256_hex};

/// Relative directory holding the checked-in CC0 derived IES files.
pub const PHOTOMETRY_REL_DIR: &str = "crates/simbiguity-render/photometry";

/// Relative path to the photometry licence & checksum manifest.
pub const PHOTOMETRY_MANIFEST_REL_PATH: &str = "crates/simbiguity-render/photometry/manifest.json";

/// One photometric `.ies` record in `crates/simbiguity-render/photometry/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotometryEntry {
    /// Path relative to `crates/simbiguity-render/photometry/` or repo root.
    pub path: String,
    /// SPDX licence identifier (e.g. `"CC0-1.0"`).
    pub license: String,
    /// Origin tag (`"derived"` or third-party source identifier).
    pub origin: String,
    /// Generator source path (for derived profiles).
    pub generator: String,
    /// Lowercase 64-char hex SHA-256 checksum of the file bytes.
    pub sha256: String,
}

/// Parsed `crates/simbiguity-render/photometry/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotometryManifest {
    /// Manifest schema version (`1`).
    pub version: u32,
    /// Registered `.ies` photometric files.
    pub files: Vec<PhotometryEntry>,
}

/// Summary returned by [`audit_photometry_assets`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhotometryAudit {
    /// Total `*.ies` files found anywhere in the repository tree.
    pub disk_files: usize,
    /// Total entries listed in `manifest.json`.
    pub manifest_files: usize,
    /// Count of `.ies` files that are unlisted, unlicensed, or fail SHA-256 verification.
    pub unlisted_or_unlicensed: usize,
    /// Detailed failure descriptions (empty means 100% clean).
    pub errors: Vec<String>,
}

fn req_str<'a>(obj: &'a Json, key: &str, ctx: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{ctx}: missing string field `{key}`"))
}

/// Validates an SPDX-like licence identifier (non-empty ASCII alphanumerics,
/// `-`, `.`, `+`, spaces for `AND`/`OR`, and not a placeholder like `UNKNOWN`).
pub fn is_valid_spdx_license(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    let upper = t.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "UNKNOWN" | "NONE" | "UNLICENSED" | "TBD" | "TODO" | "PROPRIETARY"
    ) {
        return false;
    }
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+' | b' '))
}

/// Parses `crates/simbiguity-render/photometry/manifest.json`.
pub fn parse_photometry_manifest(text: &str) -> Result<PhotometryManifest, String> {
    let root = json::parse(text).map_err(|e| format!("photometry manifest JSON error: {e:?}"))?;
    let version = root
        .get("version")
        .and_then(Json::as_f64)
        .ok_or_else(|| "photometry manifest: missing numeric `version`".to_string())?;
    if !version.is_finite() || version < 1.0 || version.fract() != 0.0 {
        return Err("photometry manifest: `version` must be a positive integer".to_string());
    }
    let items = root
        .get("files")
        .ok_or_else(|| "photometry manifest: missing `files` array".to_string())?
        .items();
    let mut files = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ctx = format!("files[{idx}]");
        files.push(PhotometryEntry {
            path: req_str(item, "path", &ctx)?.to_string(),
            license: req_str(item, "license", &ctx)?.to_string(),
            origin: req_str(item, "origin", &ctx)?.to_string(),
            generator: item
                .get("generator")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            sha256: req_str(item, "sha256", &ctx)?.to_string(),
        });
    }
    Ok(PhotometryManifest {
        version: version as u32,
        files,
    })
}

fn walk_ies_files(root: &Path, dir: &Path, out: &mut BTreeSet<String>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry in {}: {e}", dir.display()))?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if matches!(
                name_str.as_ref(),
                ".git" | "target" | "node_modules" | ".codeyam"
            ) {
                continue;
            }
            walk_ies_files(root, &path, out)?;
        } else if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ies"))
                .unwrap_or(false)
        {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip prefix {}: {e}", path.display()))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            out.insert(rel_str);
        }
    }
    Ok(())
}

fn resolve_manifest_entry_rel(entry_path: &str) -> String {
    let norm = entry_path.replace('\\', "/");
    if norm.contains('/') {
        norm
    } else {
        format!("{PHOTOMETRY_REL_DIR}/{norm}")
    }
}

/// Walks `root` for every `*.ies` file and checks it against
/// `crates/simbiguity-render/photometry/manifest.json`.
pub fn audit_photometry_assets(root: &Path) -> Result<PhotometryAudit, String> {
    let mut disk_set = BTreeSet::new();
    walk_ies_files(root, root, &mut disk_set)?;

    let manifest_path: PathBuf = root.join(PHOTOMETRY_MANIFEST_REL_PATH);
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
    let manifest = parse_photometry_manifest(&text)?;

    let mut audit = PhotometryAudit {
        disk_files: disk_set.len(),
        manifest_files: manifest.files.len(),
        unlisted_or_unlicensed: 0,
        errors: Vec::new(),
    };

    if manifest.version != 1 {
        audit.errors.push(format!(
            "unsupported photometry manifest version {}",
            manifest.version
        ));
    }

    let mut listed = BTreeSet::new();
    for entry in &manifest.files {
        let rel = resolve_manifest_entry_rel(&entry.path);
        if !listed.insert(rel.clone()) {
            audit
                .errors
                .push(format!("duplicate photometry manifest entry `{rel}`"));
        }
        let mut bad = false;
        if !is_valid_spdx_license(&entry.license) {
            bad = true;
            audit.errors.push(format!(
                "photometry entry `{rel}` has invalid SPDX license `{}`",
                entry.license
            ));
        }
        if entry.origin.trim().is_empty() {
            bad = true;
            audit
                .errors
                .push(format!("photometry entry `{rel}` has empty origin"));
        }
        if entry.origin == "derived" && entry.generator.trim().is_empty() {
            bad = true;
            audit.errors.push(format!(
                "derived photometry entry `{rel}` must declare a `generator` path"
            ));
        }
        if !is_valid_sha256_hex(&entry.sha256) {
            bad = true;
            audit.errors.push(format!(
                "photometry entry `{rel}` has invalid SHA-256 `{}`",
                entry.sha256
            ));
        } else {
            let full = root.join(&rel);
            match fs::read(&full) {
                Ok(bytes) => {
                    let actual = sha256_hex(&bytes);
                    if actual != entry.sha256 {
                        bad = true;
                        audit.errors.push(format!(
                            "photometry file `{rel}` SHA-256 mismatch: disk {actual} != manifest {}",
                            entry.sha256
                        ));
                    }
                }
                Err(e) => {
                    bad = true;
                    audit.errors.push(format!(
                        "photometry manifest entry `{rel}` missing on disk: {e}"
                    ));
                }
            }
        }
        if bad {
            audit.unlisted_or_unlicensed += 1;
        }
    }

    for disk_file in &disk_set {
        if !listed.contains(disk_file) {
            audit.unlisted_or_unlicensed += 1;
            audit.errors.push(format!(
                "unlisted `.ies` file without manifest licence/SHA-256 entry: {disk_file}"
            ));
        }
    }

    Ok(audit)
}
