//! Manifest parsing, allow-list licence validation, and SHA-256 pinning for
//! `site/compare/` reference photographs.

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::reference_photos::{ALLOWED_LICENSES, COMPARE_MANIFEST_REL_PATH, COMPARE_REL_DIR};
use crate::sha256::{is_valid_sha256_hex, sha256_hex};

/// Parsed photograph entry in a `site/compare/` manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestPhoto {
    /// Path relative to `site/compare/` (or the fixture directory).
    pub path: String,
    /// Lowercase hex SHA-256 of the shipped PNG.
    pub sha256: String,
    /// Exact byte size of the shipped PNG.
    pub bytes: u64,
    /// Upstream `https://` URL or `"self"` for project-taken photos.
    pub source_url: String,
    /// Lowercase hex SHA-256 of the uncropped original photo (when fetched).
    pub original_sha256: Option<String>,
    /// SPDX / standard licence string from [`ALLOWED_LICENSES`].
    pub license: String,
    /// Public licence deed URL (`https://...`).
    pub license_url: String,
    /// Photographer name or handle.
    pub author: String,
    /// Full attribution string (required for `CC-BY-4.0`).
    pub attribution: Option<String>,
    /// Explicit CC0 dedication statement (required when `source_url == "self"`).
    pub dedication: Option<String>,
    /// Description of crop/resize adaptations made to the original.
    pub changes: Option<String>,
}

/// Parsed render image entry in a `site/compare/` manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestRender {
    /// Path relative to `site/compare/`.
    pub path: String,
    /// Lowercase hex SHA-256 of the shipped PNG.
    pub sha256: String,
    /// Exact byte size of the shipped PNG.
    pub bytes: u64,
}

/// One photo-versus-render pair entry parsed from a compare manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparePairEntry {
    /// Stable pair slug (e.g. `"candle"`, `"water-glass"`).
    pub id: String,
    /// Target demo slug under `site/demos/<demo>/`.
    pub demo: String,
    /// Deep-link hash opening the demo at the matching lens/camera/time.
    pub hash: String,
    /// Pair status (`"scored"` or `"photo-wanted"`).
    pub status: String,
    /// Photograph metadata (optional when `status == "photo-wanted"`).
    pub photo: Option<ManifestPhoto>,
    /// Render image metadata (optional when `status == "photo-wanted"`).
    pub render: Option<ManifestRender>,
}

/// Parsed comparison gallery manifest (`site/compare/manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareManifest {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Pairs listed in the manifest.
    pub pairs: Vec<ComparePairEntry>,
}

/// Summary of licence and SHA-256 verification across compare manifests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferencePhotoAudit {
    /// Total pair entries inspected across manifests.
    pub pairs_checked: usize,
    /// Number of scored pairs with shipped photos verified.
    pub scored_pairs: usize,
    /// Number of pairs honestly marked `"photo-wanted"`.
    pub wanted_pairs: usize,
    /// Detailed rule violations (empty means 100% clean).
    pub violations: Vec<String>,
}

fn req_str<'a>(obj: &'a Json, key: &str, ctx: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{ctx}: missing string field `{key}`"))
}

fn opt_str(obj: &Json, key: &str) -> Option<String> {
    obj.get(key).and_then(Json::as_str).map(str::to_string)
}

fn req_u64(obj: &Json, key: &str, ctx: &str) -> Result<u64, String> {
    let n = obj
        .get(key)
        .and_then(Json::as_f64)
        .ok_or_else(|| format!("{ctx}: missing numeric field `{key}`"))?;
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 {
        return Err(format!("{ctx}: `{key}` must be a non-negative integer"));
    }
    Ok(n as u64)
}

/// Parses a `site/compare/` manifest JSON string into a [`CompareManifest`].
pub fn parse_compare_manifest(text: &str) -> Result<CompareManifest, String> {
    let root = json::parse(text).map_err(|e| format!("compare manifest JSON error: {e:?}"))?;
    let schema_version = req_u64(&root, "schemaVersion", "manifest")? as u32;
    let items = root
        .get("pairs")
        .ok_or_else(|| "manifest: missing `pairs` array".to_string())?
        .items();

    let mut pairs = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ctx = format!("pairs[{idx}]");
        let id = req_str(item, "id", &ctx)?.to_string();
        let demo = req_str(item, "demo", &ctx)?.to_string();
        let hash = req_str(item, "hash", &ctx)?.to_string();
        let status = opt_str(item, "status").unwrap_or_else(|| "scored".to_string());

        let photo = match item.get("photo") {
            Some(p) if !matches!(p, Json::Null) => {
                let pctx = format!("{ctx}.photo");
                Some(ManifestPhoto {
                    path: req_str(p, "path", &pctx)?.to_string(),
                    sha256: req_str(p, "sha256", &pctx)?.to_string(),
                    bytes: req_u64(p, "bytes", &pctx)?,
                    source_url: req_str(p, "sourceUrl", &pctx)?.to_string(),
                    original_sha256: opt_str(p, "originalSha256"),
                    license: req_str(p, "license", &pctx)?.to_string(),
                    license_url: req_str(p, "licenseUrl", &pctx)?.to_string(),
                    author: req_str(p, "author", &pctx)?.to_string(),
                    attribution: opt_str(p, "attribution"),
                    dedication: opt_str(p, "dedication"),
                    changes: opt_str(p, "changes"),
                })
            }
            _ => None,
        };

        let render = match item.get("render") {
            Some(r) if !matches!(r, Json::Null) => {
                let rctx = format!("{ctx}.render");
                Some(ManifestRender {
                    path: req_str(r, "path", &rctx)?.to_string(),
                    sha256: req_str(r, "sha256", &rctx)?.to_string(),
                    bytes: req_u64(r, "bytes", &rctx)?,
                })
            }
            _ => None,
        };

        pairs.push(ComparePairEntry {
            id,
            demo,
            hash,
            status,
            photo,
            render,
        });
    }

    Ok(CompareManifest {
        schema_version,
        pairs,
    })
}

fn check_photo_license_and_provenance(
    manifest_path: &Path,
    pair_id: &str,
    photo: &ManifestPhoto,
    violations: &mut Vec<String>,
) {
    if !ALLOWED_LICENSES.contains(&photo.license.as_str()) {
        violations.push(format!(
            "{}: pair `{pair_id}` has disallowed licence `{}` (allowed: {})",
            manifest_path.display(),
            photo.license,
            ALLOWED_LICENSES.join(", ")
        ));
    }
    if !photo.license_url.starts_with("https://") {
        violations.push(format!(
            "{}: pair `{pair_id}` has invalid licenseUrl `{}`",
            manifest_path.display(),
            photo.license_url
        ));
    }
    if photo.author.trim().is_empty() {
        violations.push(format!(
            "{}: pair `{pair_id}` has empty photo author",
            manifest_path.display()
        ));
    }
    if photo.license == "CC-BY-4.0" {
        let has_attr = photo
            .attribution
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        if !has_attr {
            violations.push(format!(
                "{}: pair `{pair_id}` (CC-BY-4.0) requires a non-empty `attribution` string",
                manifest_path.display()
            ));
        }
    }
    if photo.source_url == "self" {
        let has_ded = photo
            .dedication
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        if !has_ded {
            violations.push(format!(
                "{}: self-taken pair `{pair_id}` requires a written CC0 `dedication` field",
                manifest_path.display()
            ));
        }
    } else {
        if !photo.source_url.starts_with("https://") {
            violations.push(format!(
                "{}: pair `{pair_id}` has invalid sourceUrl `{}` (expected `https://...` or `self`)",
                manifest_path.display(),
                photo.source_url
            ));
        }
        match &photo.original_sha256 {
            Some(orig) if is_valid_sha256_hex(orig) => {}
            _ => violations.push(format!(
                "{}: external pair `{pair_id}` must pin a valid `originalSha256`",
                manifest_path.display()
            )),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_pinned_image(
    base_dir: &Path,
    manifest_path: &Path,
    pair_id: &str,
    role: &str,
    rel_path: &str,
    expected_bytes: u64,
    expected_sha: &str,
    violations: &mut Vec<String>,
) {
    if !is_valid_sha256_hex(expected_sha) {
        violations.push(format!(
            "{}: pair `{pair_id}` {role} has invalid sha256 `{expected_sha}`",
            manifest_path.display()
        ));
        return;
    }
    let full = base_dir.join(rel_path);
    match fs::read(&full) {
        Ok(bytes) => {
            if bytes.len() as u64 != expected_bytes {
                violations.push(format!(
                    "{}: pair `{pair_id}` {role} `{rel_path}` byte mismatch: disk {} != manifest {expected_bytes}",
                    manifest_path.display(),
                    bytes.len()
                ));
            }
            let actual = sha256_hex(&bytes);
            if actual != expected_sha {
                violations.push(format!(
                    "{}: pair `{pair_id}` {role} `{rel_path}` SHA-256 mismatch: disk {actual} != manifest {expected_sha}",
                    manifest_path.display()
                ));
            }
        }
        Err(e) => violations.push(format!(
            "{}: pair `{pair_id}` {role} `{rel_path}` missing on disk: {e}",
            manifest_path.display()
        )),
    }
}

/// Validates a single manifest file at `manifest_path` with image paths resolved
/// relative to `base_dir`, appending any violations to `audit`.
pub fn audit_manifest_file(
    manifest_path: &Path,
    base_dir: &Path,
    audit: &mut ReferencePhotoAudit,
) -> Result<(), String> {
    let text = fs::read_to_string(manifest_path)
        .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
    let manifest = parse_compare_manifest(&text)?;
    if manifest.schema_version != 1 {
        audit.violations.push(format!(
            "{}: unsupported schemaVersion {}",
            manifest_path.display(),
            manifest.schema_version
        ));
    }

    for pair in &manifest.pairs {
        audit.pairs_checked += 1;
        if pair.status == "photo-wanted" {
            audit.wanted_pairs += 1;
            continue;
        }
        audit.scored_pairs += 1;

        let Some(photo) = &pair.photo else {
            audit.violations.push(format!(
                "{}: scored pair `{}` missing `photo` metadata",
                manifest_path.display(),
                pair.id
            ));
            continue;
        };

        check_photo_license_and_provenance(manifest_path, &pair.id, photo, &mut audit.violations);
        verify_pinned_image(
            base_dir,
            manifest_path,
            &pair.id,
            "photo",
            &photo.path,
            photo.bytes,
            &photo.sha256,
            &mut audit.violations,
        );

        match &pair.render {
            Some(render) => verify_pinned_image(
                base_dir,
                manifest_path,
                &pair.id,
                "render",
                &render.path,
                render.bytes,
                &render.sha256,
                &mut audit.violations,
            ),
            None => audit.violations.push(format!(
                "{}: scored pair `{}` missing `render` metadata",
                manifest_path.display(),
                pair.id
            )),
        }
    }

    Ok(())
}

/// Audits `site/compare/manifest.json` and any fixture manifests under
/// `site/compare/fixtures/*.json` for licence allow-list compliance,
/// attribution/dedication fields, and SHA-256 pinning.
pub fn audit_reference_photos(root: &Path) -> Result<ReferencePhotoAudit, String> {
    let compare_dir = root.join(COMPARE_REL_DIR);
    let manifest_path = root.join(COMPARE_MANIFEST_REL_PATH);
    let mut audit = ReferencePhotoAudit::default();
    audit_manifest_file(&manifest_path, &compare_dir, &mut audit)?;

    let fixtures_dir = compare_dir.join("fixtures");
    if fixtures_dir.is_dir() {
        let mut fixture_files: Vec<PathBuf> = fs::read_dir(&fixtures_dir)
            .map_err(|e| format!("reading {}: {e}", fixtures_dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("json"))
            .collect();
        fixture_files.sort();
        for f in fixture_files {
            audit_manifest_file(&f, &compare_dir, &mut audit)?;
        }
    }

    Ok(audit)
}
