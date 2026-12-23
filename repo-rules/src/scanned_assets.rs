//! Scanned CC0 material asset license manifest, SHA-256 checksum verification,
//! and per-demo download budget ratchet rules.
//!
//! Zero external dependencies: implements FIPS 180-4 SHA-256 directly and
//! parses `site/assets/materials/manifest.json` using [`crate::json`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
pub use crate::sha256::{is_valid_sha256_hex, sha256_bytes, sha256_hex};
use crate::wasm_budget::{check_ratchet, parse_budget_entries};

/// Relative path to the scanned CC0 material directory from the repository root.
pub const ASSETS_REL_DIR: &str = "site/assets/materials";

/// Relative path to the license & checksum manifest from the repository root.
pub const MANIFEST_REL_PATH: &str = "site/assets/materials/manifest.json";

/// Relative path to per-demo scanned-asset byte budgets from the repository root.
pub const ASSET_BUDGETS_REL_DIR: &str = "site/pkg-budget/assets";

/// One container file entry in `site/assets/materials/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    /// Filename relative to `site/assets/materials/` (e.g. `"plaster.bc.sbtex"`).
    pub path: String,
    /// GPU compression format tag (`"bc3"`, `"etc2"`, `"astc"`).
    pub format: String,
    /// Base texture width in texels.
    pub width: u32,
    /// Base texture height in texels.
    pub height: u32,
    /// Number of mip tiers stored coarse-to-fine in the container.
    pub mips: u32,
    /// Recorded byte length of the container file.
    pub bytes: u64,
    /// Lowercase hex SHA-256 checksum of the container file.
    pub sha256: String,
}

/// One scanned CC0 material record in `site/assets/materials/manifest.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestMaterial {
    /// Stable asset identifier (e.g. `"plaster"`, `"wood-floor"`).
    pub id: String,
    /// Upstream CC0 asset identifier (e.g. Poly Haven slug `"plastered_wall_02"`).
    pub source_id: String,
    /// Public upstream source URL (must start with `https://`).
    pub source_url: String,
    /// SPDX license identifier (must be `"CC0-1.0"`).
    pub license: String,
    /// Public license deed URL.
    pub license_url: String,
    /// Physical size of one tile repeat in metres.
    pub tile_metres: f64,
    /// Container files shipped for this material across GPU formats.
    pub files: Vec<ManifestFile>,
}

/// Parsed `site/assets/materials/manifest.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedAssetManifest {
    /// Manifest schema version (`1`).
    pub version: u32,
    /// Shipped scanned CC0 materials.
    pub materials: Vec<ManifestMaterial>,
}

/// Summary of manifest completeness and integrity checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestAudit {
    /// Number of `.sbtex` files on disk under `site/assets/materials/`.
    pub disk_files: usize,
    /// Number of file entries listed across all manifest materials.
    pub manifest_files: usize,
    /// Number of assets missing a valid license, source URL, or valid checksum.
    pub missing_metadata_or_checksum: usize,
    /// Detailed failure descriptions (empty means 100% clean).
    pub errors: Vec<String>,
}

fn req_str<'a>(obj: &'a Json, key: &str, ctx: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{ctx}: missing string field `{key}`"))
}

fn req_u64(obj: &Json, key: &str, ctx: &str) -> Result<u64, String> {
    let n = obj
        .get(key)
        .and_then(Json::as_f64)
        .ok_or_else(|| format!("{ctx}: missing numeric field `{key}`"))?;
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 {
        return Err(format!(
            "{ctx}: field `{key}` must be a non-negative integer"
        ));
    }
    Ok(n as u64)
}

/// Parses `site/assets/materials/manifest.json` text into a [`ScannedAssetManifest`].
pub fn parse_manifest(text: &str) -> Result<ScannedAssetManifest, String> {
    let root = json::parse(text).map_err(|e| format!("manifest JSON parse error: {e:?}"))?;
    let version = req_u64(&root, "version", "manifest")? as u32;
    let mat_items = root
        .get("materials")
        .ok_or_else(|| "manifest: missing `materials` array".to_string())?
        .items();
    let mut materials = Vec::with_capacity(mat_items.len());
    for (idx, item) in mat_items.iter().enumerate() {
        let ctx = format!("materials[{idx}]");
        let id = req_str(item, "id", &ctx)?.to_string();
        let source_id = req_str(item, "sourceId", &ctx)?.to_string();
        let source_url = req_str(item, "sourceUrl", &ctx)?.to_string();
        let license = req_str(item, "license", &ctx)?.to_string();
        let license_url = req_str(item, "licenseUrl", &ctx)?.to_string();
        let tile_metres = item
            .get("tileMetres")
            .and_then(Json::as_f64)
            .ok_or_else(|| format!("{ctx}: missing numeric `tileMetres`"))?;
        let file_items = item
            .get("files")
            .ok_or_else(|| format!("{ctx}: missing `files` array"))?
            .items();
        let mut files = Vec::with_capacity(file_items.len());
        for (fidx, fobj) in file_items.iter().enumerate() {
            let fctx = format!("{ctx}.files[{fidx}]");
            files.push(ManifestFile {
                path: req_str(fobj, "path", &fctx)?.to_string(),
                format: req_str(fobj, "format", &fctx)?.to_string(),
                width: req_u64(fobj, "width", &fctx)? as u32,
                height: req_u64(fobj, "height", &fctx)? as u32,
                mips: req_u64(fobj, "mips", &fctx)? as u32,
                bytes: req_u64(fobj, "bytes", &fctx)?,
                sha256: req_str(fobj, "sha256", &fctx)?.to_string(),
            });
        }
        materials.push(ManifestMaterial {
            id,
            source_id,
            source_url,
            license,
            license_url,
            tile_metres,
            files,
        });
    }
    Ok(ScannedAssetManifest { version, materials })
}

/// Returns `true` for shipped scanned texture container filenames (`*.sbtex` and `*.hi.sbtex`).
pub fn is_scanned_container_name(name: &str) -> bool {
    name.ends_with(".hi.sbtex") || name.ends_with(".sbtex")
}

/// Audits `site/assets/materials/` and `site/assets/materials/manifest.json` under `root`.
///
/// Verifies that:
/// - every shipped `.sbtex` and `.hi.sbtex` asset under `site/assets/materials/` is declared in `manifest.json`;
/// - every material has a non-empty `https://` source URL and `CC0-1.0` license;
/// - every file entry has a valid SHA-256 checksum matching the file on disk and exact byte length.
pub fn audit_scanned_assets(root: &Path) -> Result<ManifestAudit, String> {
    let assets_dir = root.join(ASSETS_REL_DIR);
    let manifest_path = root.join(MANIFEST_REL_PATH);
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
    let manifest = parse_manifest(&text)?;

    let mut audit = ManifestAudit::default();
    if manifest.version != 1 {
        audit
            .errors
            .push(format!("unsupported manifest version {}", manifest.version));
    }
    if manifest.materials.is_empty() {
        audit
            .errors
            .push("manifest declares zero materials".to_string());
    }

    let mut disk_set: BTreeSet<String> = BTreeSet::new();
    for entry in
        fs::read_dir(&assets_dir).map_err(|e| format!("reading {}: {e}", assets_dir.display()))?
    {
        let entry = entry.map_err(|e| format!("dir entry in {}: {e}", assets_dir.display()))?;
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if is_scanned_container_name(name) {
                    disk_set.insert(name.to_string());
                }
            }
        }
    }
    audit.disk_files = disk_set.len();

    let mut listed: BTreeSet<String> = BTreeSet::new();
    for mat in &manifest.materials {
        let mut mat_missing = false;
        if mat.id.trim().is_empty() {
            audit.errors.push("material has empty id".to_string());
            mat_missing = true;
        }
        if !mat.source_url.starts_with("https://") {
            audit.errors.push(format!(
                "material `{}` has invalid sourceUrl `{}` (must start with https://)",
                mat.id, mat.source_url
            ));
            mat_missing = true;
        }
        if mat.license != "CC0-1.0" {
            audit.errors.push(format!(
                "material `{}` has non-CC0 license `{}` (expected CC0-1.0)",
                mat.id, mat.license
            ));
            mat_missing = true;
        }
        if !mat.license_url.starts_with("https://") {
            audit.errors.push(format!(
                "material `{}` has invalid licenseUrl `{}`",
                mat.id, mat.license_url
            ));
            mat_missing = true;
        }
        if !(mat.tile_metres.is_finite() && mat.tile_metres > 0.0) {
            audit.errors.push(format!(
                "material `{}` has non-positive tileMetres {}",
                mat.id, mat.tile_metres
            ));
        }
        if mat.files.is_empty() {
            audit.errors.push(format!(
                "material `{}` declares zero container files",
                mat.id
            ));
            mat_missing = true;
        }
        if mat_missing {
            audit.missing_metadata_or_checksum += 1;
        }

        for f in &mat.files {
            audit.manifest_files += 1;
            if !listed.insert(f.path.clone()) {
                audit
                    .errors
                    .push(format!("duplicate manifest file entry `{}`", f.path));
            }
            if !is_valid_sha256_hex(&f.sha256) {
                audit.missing_metadata_or_checksum += 1;
                audit.errors.push(format!(
                    "file `{}` has invalid SHA-256 `{}`",
                    f.path, f.sha256
                ));
                continue;
            }
            let full = assets_dir.join(&f.path);
            match fs::read(&full) {
                Ok(bytes) => {
                    if bytes.len() as u64 != f.bytes {
                        audit.errors.push(format!(
                            "file `{}` byte length mismatch: disk {} != manifest {}",
                            f.path,
                            bytes.len(),
                            f.bytes
                        ));
                    }
                    let actual = sha256_hex(&bytes);
                    if actual != f.sha256 {
                        audit.missing_metadata_or_checksum += 1;
                        audit.errors.push(format!(
                            "file `{}` SHA-256 mismatch: disk {actual} != manifest {}",
                            f.path, f.sha256
                        ));
                    }
                }
                Err(e) => {
                    audit.missing_metadata_or_checksum += 1;
                    audit
                        .errors
                        .push(format!("manifest file `{}` missing on disk: {e}", f.path));
                }
            }
        }
    }

    for disk_file in &disk_set {
        if !listed.contains(disk_file) {
            audit.missing_metadata_or_checksum += 1;
            audit.errors.push(format!(
                "unlisted scanned asset on disk without license/checksum in manifest: {disk_file}"
            ));
        }
    }

    Ok(audit)
}

/// Checks per-demo scanned-asset byte budgets under `site/pkg-budget/assets/*.txt`
/// using the exact downward ratchet from [`crate::wasm_budget::check_ratchet`].
///
/// Each `.txt` file under `site/pkg-budget/assets/` lists `<asset-file> <max-bytes>`
/// lines preceded by `# reason: ...` comments, capping the download footprint of
/// the scanned `.sbtex` files loaded by each demo.
pub fn audit_asset_budgets(root: &Path) -> Result<Vec<String>, String> {
    let budget_dir = root.join(ASSET_BUDGETS_REL_DIR);
    let assets_dir = root.join(ASSETS_REL_DIR);
    let mut files: Vec<PathBuf> = fs::read_dir(&budget_dir)
        .map_err(|e| format!("reading {}: {e}", budget_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|x| x.to_str()) == Some("txt")
                && p.file_name().and_then(|x| x.to_str()) != Some("reference_photos.txt")
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!(
            "no asset budget files found in {}",
            budget_dir.display()
        ));
    }

    let mut failures = Vec::new();
    let mut checked: BTreeMap<String, u64> = BTreeMap::new();
    for file in files {
        let text =
            fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        let lines: Vec<&str> = text.lines().collect();
        for (i, raw) in lines.iter().enumerate() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if i == 0 || !lines[i - 1].trim().starts_with("# reason:") {
                failures.push(format!(
                    "{}: budget line `{trimmed}` must be preceded by `# reason:`",
                    file.display()
                ));
            }
        }
        let entries =
            parse_budget_entries(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        for (artifact, budget) in entries {
            let disk = assets_dir.join(&artifact);
            let meta = match fs::metadata(&disk) {
                Ok(m) => m,
                Err(e) => {
                    failures.push(format!("missing budgeted asset `{artifact}`: {e}"));
                    continue;
                }
            };
            let actual = meta.len();
            if let Err(msg) = check_ratchet(&artifact, actual, budget) {
                failures.push(msg);
            }
            checked.insert(artifact, actual);
        }
    }
    if checked.is_empty() {
        failures.push("no scanned asset entries verified against budgets".to_string());
    }
    Ok(failures)
}
