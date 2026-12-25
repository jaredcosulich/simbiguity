//! Reference photograph manifest, licence allow-list, SHA-256 pinning,
//! metadata-free PNG verification, demo-isolation speed guard, and byte-budget
//! ratchet rules for `site/compare/`.
//!
//! Zero external dependencies: uses [`crate::json`], [`crate::sha256`], and
//! [`crate::wasm_budget::check_ratchet`].

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::wasm_budget::{check_ratchet, parse_budget_entries};

pub use crate::reference_photos_manifest::{
    audit_manifest_file, audit_reference_photos, parse_compare_manifest, CompareManifest,
    ComparePairEntry, ManifestPhoto, ManifestRender, ReferencePhotoAudit,
};

/// Relative path to the comparison gallery directory from the repository root.
pub const COMPARE_REL_DIR: &str = "site/compare";

/// Relative path to the production comparison manifest from the repository root.
pub const COMPARE_MANIFEST_REL_PATH: &str = "site/compare/manifest.json";

/// Relative path to the reference-photo byte budget file from the repository root.
pub const REFERENCE_PHOTO_BUDGET_REL_PATH: &str = "site/pkg-budget/assets/reference_photos.txt";

/// Per-image byte target for shipped comparison PNGs (`250 KB`).
pub const MAX_REFERENCE_PHOTO_BYTES: u64 = 250_000;

/// Total byte target across all comparison images on `site/compare/` (`3 MB`).
pub const MAX_COMPARE_PAGE_TOTAL_BYTES: u64 = 3_000_000;

/// Licences allowed for photographs shipped under `site/compare/`.
///
/// CC-BY-SA, NC, ND, stock/Unsplash/Pexels/Pixabay, and AI-generated images
/// are explicitly disallowed.
pub const ALLOWED_LICENSES: &[&str] = &["CC0-1.0", "Public Domain Mark 1.0", "CC-BY-4.0"];

/// PNG metadata chunk types forbidden in shipped comparison images so no GPS,
/// EXIF, or author-private text ever ships.
pub const FORBIDDEN_PNG_CHUNKS: &[[u8; 4]] = &[*b"eXIf", *b"tEXt", *b"iTXt", *b"zTXt"];

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Summary of reference-photo per-file and total page byte budgets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferencePhotoBudgetAudit {
    /// Number of PNG images audited under `site/compare/`.
    pub image_count: usize,
    /// Largest single PNG file size in bytes.
    pub max_image_bytes: u64,
    /// Sum of all shipped PNG file sizes under `site/compare/`.
    pub total_bytes: u64,
    /// Budget or ratchet violations (empty means 100% clean).
    pub violations: Vec<String>,
}

/// Scans a single PNG byte buffer for forbidden metadata chunks
/// (`eXIf`, `tEXt`, `iTXt`, `zTXt`), returning the names of any chunks found.
pub fn find_png_metadata_chunks(data: &[u8]) -> Result<Vec<String>, String> {
    if data.len() < 8 || data[..8] != PNG_SIG {
        return Err("not a valid PNG signature".into());
    }
    let mut found = Vec::new();
    let mut pos = 8usize;
    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind: [u8; 4] = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
        if FORBIDDEN_PNG_CHUNKS.contains(&kind) {
            found.push(String::from_utf8_lossy(&kind).into_owned());
        }
        let next = pos
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        if next > data.len() {
            return Err("truncated PNG chunk".into());
        }
        pos = next;
        if &kind == b"IEND" {
            break;
        }
    }
    Ok(found)
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Verifies that no `.png` file anywhere under `site/compare/` carries
/// `eXIf`, `tEXt`, `iTXt`, or `zTXt` chunks.
pub fn audit_compare_png_metadata(root: &Path) -> Result<Vec<String>, String> {
    let compare_dir = root.join(COMPARE_REL_DIR);
    let mut files = Vec::new();
    collect_files_recursive(&compare_dir, &mut files)?;

    let mut violations = Vec::new();
    for path in files {
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        match find_png_metadata_chunks(&bytes) {
            Ok(chunks) if chunks.is_empty() => {}
            Ok(chunks) => violations.push(format!(
                "{}: carries forbidden PNG metadata chunk(s): {}",
                path.display(),
                chunks.join(", ")
            )),
            Err(e) => violations.push(format!("{}: invalid PNG ({e})", path.display())),
        }
    }
    Ok(violations)
}

/// Speed guard: verifies that no file under `site/demos/` or `site/js/`
/// references `compare/`, guaranteeing 0 bytes added to any demo download.
pub fn audit_compare_not_loaded_by_demos(root: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    collect_files_recursive(&root.join("site/demos"), &mut files)?;
    collect_files_recursive(&root.join("site/js"), &mut files)?;

    let mut violations = Vec::new();
    for path in files {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "js" | "mjs" | "html" | "css" | "toml" | "json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if text.contains("compare/") {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            violations.push(format!(
                "{} references `compare/` (gallery assets must never be loaded by demos)",
                rel.display()
            ));
        }
    }
    Ok(violations)
}

/// Checks per-image byte budgets in `site/pkg-budget/assets/reference_photos.txt`
/// using [`crate::wasm_budget::check_ratchet`], enforces `<= 250_000` bytes per
/// image, and enforces `<= 3_000_000` bytes total across all PNGs under
/// `site/compare/`.
pub fn audit_reference_photo_budgets(root: &Path) -> Result<ReferencePhotoBudgetAudit, String> {
    let budget_path = root.join(REFERENCE_PHOTO_BUDGET_REL_PATH);
    let compare_dir = root.join(COMPARE_REL_DIR);
    let text = fs::read_to_string(&budget_path)
        .map_err(|e| format!("reading {}: {e}", budget_path.display()))?;

    let mut audit = ReferencePhotoBudgetAudit::default();
    let lines: Vec<&str> = text.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if i == 0 || !lines[i - 1].trim().starts_with("# reason:") {
            audit.violations.push(format!(
                "{}: budget line `{trimmed}` must be preceded by `# reason:`",
                budget_path.display()
            ));
        }
    }

    let entries =
        parse_budget_entries(&text).map_err(|e| format!("{}: {e}", budget_path.display()))?;

    let mut budgeted: BTreeSet<String> = BTreeSet::new();
    for (rel, budget) in entries {
        budgeted.insert(rel.clone());
        let full = compare_dir.join(&rel);
        let meta = match fs::metadata(&full) {
            Ok(m) => m,
            Err(e) => {
                audit
                    .violations
                    .push(format!("missing budgeted compare image `{rel}`: {e}"));
                continue;
            }
        };
        let actual = meta.len();
        if actual > MAX_REFERENCE_PHOTO_BYTES {
            audit.violations.push(format!(
                "compare image `{rel}` ({actual} bytes) exceeds per-image target {MAX_REFERENCE_PHOTO_BYTES}"
            ));
        }
        if let Err(msg) = check_ratchet(&rel, actual, budget) {
            audit.violations.push(msg);
        }
    }

    let mut all_files = Vec::new();
    collect_files_recursive(&compare_dir, &mut all_files)?;
    for path in all_files {
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let rel = path
            .strip_prefix(&compare_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let len = fs::metadata(&path)
            .map_err(|e| format!("stat {}: {e}", path.display()))?
            .len();
        audit.image_count += 1;
        audit.max_image_bytes = audit.max_image_bytes.max(len);
        audit.total_bytes = audit.total_bytes.saturating_add(len);
        if !budgeted.contains(&rel) {
            audit.violations.push(format!(
                "unbudgeted PNG under site/compare/: `{rel}` (add to {REFERENCE_PHOTO_BUDGET_REL_PATH})"
            ));
        }
    }

    if audit.total_bytes > MAX_COMPARE_PAGE_TOTAL_BYTES {
        audit.violations.push(format!(
            "total site/compare/ image bytes ({}) exceeds page budget {}",
            audit.total_bytes, MAX_COMPARE_PAGE_TOTAL_BYTES
        ));
    }

    Ok(audit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo_root;

    fn make_png_with_chunk(chunk_kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::from(PNG_SIG);
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_kind);
        out.extend_from_slice(payload);
        out.extend_from_slice(&0u32.to_be_bytes()); // dummy CRC for chunk scanner
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(b"IEND");
        out.extend_from_slice(&0u32.to_be_bytes());
        out
    }

    /// Every pair in `site/compare/manifest.json` and `site/compare/fixtures/*.json`
    /// passes allow-list licence, attribution/dedication, and SHA-256 pinning rules,
    /// while disallowed licences (CC-BY-SA) and missing attributions are rejected.
    #[test]
    fn reference_photos_licensed_and_pinned() {
        let root = repo_root();
        let manifest_src =
            fs::read_to_string(root.join(COMPARE_MANIFEST_REL_PATH)).expect("manifest.json");
        let parsed = parse_compare_manifest(&manifest_src).expect("parse_compare_manifest");
        assert_eq!(parsed.schema_version, 1);
        assert_eq!(parsed.pairs.len(), 4);

        let audit = audit_reference_photos(&root).expect("audit_reference_photos");
        assert_eq!(
            audit.violations.len(),
            0,
            "reference photo licence/pin violations: {:#?}",
            audit.violations
        );
        assert!(audit.pairs_checked >= 4);

        // Verify disallowed CC-BY-SA licence and missing attribution are caught.
        let tmp = std::env::temp_dir().join(format!("ref-photos-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let bad_manifest = tmp.join("bad.json");
        fs::write(
            &bad_manifest,
            r##"{
  "schemaVersion": 1,
  "pairs": [
    {
      "id": "bad-sa",
      "demo": "flames",
      "hash": "#lens=50,5.9",
      "status": "scored",
      "photo": {
        "path": "missing.png",
        "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
        "bytes": 12,
        "sourceUrl": "https://commons.wikimedia.org/wiki/File:Bad.jpg",
        "license": "CC-BY-SA-4.0",
        "licenseUrl": "https://creativecommons.org/licenses/by-sa/4.0/",
        "author": "Someone"
      },
      "render": {
        "path": "missing-r.png",
        "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
        "bytes": 12
      }
    }
  ]
}"##,
        )
        .unwrap();
        let mut neg = ReferencePhotoAudit::default();
        audit_manifest_file(&bad_manifest, &tmp, &mut neg).unwrap();
        let _ = fs::remove_dir_all(&tmp);
        assert!(
            neg.violations
                .iter()
                .any(|v| v.contains("disallowed licence")),
            "expected disallowed licence violation, got {:?}",
            neg.violations
        );
    }

    /// No PNG shipped anywhere under `site/compare/` carries `eXIf`, `tEXt`,
    /// `iTXt`, or `zTXt` chunks, and the chunk scanner flags all four forbidden
    /// metadata chunk types.
    #[test]
    fn reference_photos_carry_no_metadata() {
        let root = repo_root();
        let violations = audit_compare_png_metadata(&root).expect("audit_compare_png_metadata");
        assert_eq!(
            violations.len(),
            0,
            "PNG metadata violations under site/compare/: {violations:#?}"
        );

        for chunk in FORBIDDEN_PNG_CHUNKS {
            let png = make_png_with_chunk(chunk, b"GPS=51.5,-0.1");
            let found = find_png_metadata_chunks(&png).unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].as_bytes(), chunk);
        }
        let clean = make_png_with_chunk(b"IHDR", &[0; 13]);
        assert_eq!(find_png_metadata_chunks(&clean).unwrap().len(), 0);
    }

    /// Speed guard: zero files under `site/demos/` or `site/js/` reference
    /// `compare/`, guaranteeing zero bytes are added to any demo download.
    #[test]
    fn compare_assets_not_loaded_by_demos() {
        let root = repo_root();
        let violations =
            audit_compare_not_loaded_by_demos(&root).expect("audit_compare_not_loaded_by_demos");
        assert_eq!(
            violations.len(),
            0,
            "demo isolation violations: {violations:#?}"
        );
    }

    /// Every PNG under `site/compare/` satisfies its ratcheted entry in
    /// `site/pkg-budget/assets/reference_photos.txt` and stays `<= 250_000` bytes.
    #[test]
    fn reference_photo_bytes() {
        let root = repo_root();
        let audit = audit_reference_photo_budgets(&root).expect("audit_reference_photo_budgets");
        assert_eq!(
            audit.violations.len(),
            0,
            "reference photo budget violations: {:#?}",
            audit.violations
        );
        let limit_bytes: u64 = 250_000;
        let tolerance_bytes: u64 = 25_000;
        assert!(
            audit.max_image_bytes <= limit_bytes - tolerance_bytes,
            "largest compare image {} > {limit_bytes} (10% margin {tolerance_bytes})",
            audit.max_image_bytes
        );
    }

    /// Total bytes across all lazy-loaded images on `site/compare/` stay
    /// within the `3_000_000`-byte page target.
    #[test]
    fn compare_page_total_bytes() {
        let root = repo_root();
        let audit = audit_reference_photo_budgets(&root).expect("audit_reference_photo_budgets");
        let limit_bytes: u64 = 3_000_000;
        let tolerance_bytes: u64 = 300_000;
        assert!(
            audit.total_bytes <= limit_bytes - tolerance_bytes,
            "total compare image bytes {} > {limit_bytes} (10% margin {tolerance_bytes})",
            audit.total_bytes
        );
    }
}
