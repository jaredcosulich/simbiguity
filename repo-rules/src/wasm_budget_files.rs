//! Per-bundle WASM size budget file storage (`site/pkg-budget/*.txt` with
//! fallback to legacy `site/pkg-budget.txt`) and one-time migration splitting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::wasm_budget::parse_budget_entries;
use crate::wasm_budget_allowances::{
    apply_allowances_to_entries, apply_allowances_to_source, load_allowances,
};

/// Lists `*.txt` budget files directly under `dir`, sorted by filename,
/// failing if the directory has no budget files.
pub(crate) fn list_budget_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("txt"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("No budget files found in {}", dir.display()));
    }
    Ok(files)
}

/// Maps a scalar or SIMD WASM artifact name to its shared per-bundle filename
/// stem (`"simbiguity_audio_wasm.simd.wasm"` → `"simbiguity_audio_wasm"`).
fn bundle_stem_for_artifact(artifact: &str) -> &str {
    artifact
        .strip_suffix(".simd.wasm")
        .or_else(|| artifact.strip_suffix(".wasm"))
        .unwrap_or(artifact)
}

/// Resolves the live budget location under `root`, preferring the per-bundle
/// `site/pkg-budget/` directory and falling back to legacy `site/pkg-budget.txt`.
pub fn default_budget_path(root: &Path) -> PathBuf {
    let dir = root.join("site/pkg-budget");
    if dir.is_dir() {
        dir
    } else {
        root.join("site/pkg-budget.txt")
    }
}

/// Reads budget text from either a directory of per-bundle `*.txt` files
/// (sorted by filename, with any per-feature allowances under `allowances/`
/// added into each artifact's effective budget) or a single legacy budget file.
pub fn load_budget_source(path: &Path) -> Result<String, String> {
    if path.is_dir() {
        let mut combined = String::new();
        for file in list_budget_files(path)? {
            let text = fs::read_to_string(&file)
                .map_err(|e| format!("reading {}: {e}", file.display()))?;
            combined.push_str(&text);
            if !text.ends_with('\n') {
                combined.push('\n');
            }
        }
        let allowances = load_allowances(path)?;
        apply_allowances_to_source(&combined, &allowances)
    } else if path.is_file() {
        fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))
    } else {
        Err(format!("{} is missing", path.display()))
    }
}

/// Loads and parses `<artifact> <bytes>` entries from either a per-bundle
/// directory (`site/pkg-budget/`, applying any per-feature allowances under
/// `allowances/`) or a single budget file.
pub fn load_budget_entries(path: &Path) -> Result<Vec<(String, u64)>, String> {
    if path.is_dir() {
        let mut all = Vec::new();
        for file in list_budget_files(path)? {
            let text = fs::read_to_string(&file)
                .map_err(|e| format!("reading {}: {e}", file.display()))?;
            let entries =
                parse_budget_entries(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            all.extend(entries);
        }
        let allowances = load_allowances(path)?;
        apply_allowances_to_entries(all, &allowances)
    } else if path.is_file() {
        let text =
            fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        parse_budget_entries(&text)
    } else {
        Err(format!("{} is missing", path.display()))
    }
}

/// Splits a legacy monolithic `site/pkg-budget.txt` into `(bundle_stem, text)`
/// pairs (preserving each bundle's scalar and SIMD entries plus all preceding
/// comment/reason history lines).
pub fn split_budget_file(content: &str) -> Result<Vec<(String, String)>, String> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut pending_comments: Vec<String> = Vec::new();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            pending_comments.clear();
            continue;
        }
        if trimmed.starts_with('#') {
            pending_comments.push(raw_line.to_string());
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() != 2 {
            return Err(format!("Malformed budget line: {raw_line}"));
        }
        let artifact = parts[0];
        let _: u64 = parts[1]
            .parse()
            .map_err(|_| format!("Non-numeric budget '{}' for {artifact}", parts[1]))?;
        let bundle = bundle_stem_for_artifact(artifact).to_string();
        if !groups.contains_key(&bundle) {
            order.push(bundle.clone());
        }
        let bucket = groups.entry(bundle).or_default();
        bucket.append(&mut pending_comments);
        bucket.push(raw_line.to_string());
    }

    if order.is_empty() {
        return Err("No budget entries found".to_string());
    }
    let mut out = Vec::with_capacity(order.len());
    for bundle in order {
        let mut body = groups.remove(&bundle).unwrap_or_default().join("\n");
        body.push('\n');
        out.push((bundle, body));
    }
    Ok(out)
}

/// Migrates legacy `site/pkg-budget.txt` under `root` into
/// `site/pkg-budget/<bundle>.txt` files and removes the single file.
pub fn migrate_budget_file(root: &Path) -> Result<usize, String> {
    let legacy = root.join("site/pkg-budget.txt");
    if !legacy.is_file() {
        return Ok(0);
    }
    let content =
        fs::read_to_string(&legacy).map_err(|e| format!("reading {}: {e}", legacy.display()))?;
    let expected = parse_budget_entries(&content)?;
    let bundles = split_budget_file(&content)?;
    let out_dir = root.join("site/pkg-budget");
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    for (bundle, body) in &bundles {
        let dest = out_dir.join(format!("{bundle}.txt"));
        fs::write(&dest, body).map_err(|e| format!("writing {}: {e}", dest.display()))?;
    }
    let loaded = load_budget_entries(&out_dir)?;
    if loaded.len() != expected.len() {
        return Err(format!(
            "split budget entry count mismatch: expected {}, loaded {}",
            expected.len(),
            loaded.len()
        ));
    }
    fs::remove_file(&legacy).map_err(|e| format!("removing {}: {e}", legacy.display()))?;
    Ok(bundles.len())
}
