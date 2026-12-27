//! Release-time folding of per-feature WASM budget allowances
//! (`site/pkg-budget/allowances/<wasm>/<slug>.txt`) into per-bundle
//! `site/pkg-budget/<bundle>.txt` files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::wasm_budget::{has_excess_headroom, tightened_budget};
use crate::wasm_budget_allowances::{
    allowance_sum, format_allowance_paths, load_allowances, parse_budget_entry_line,
    validate_matched_allowances, BudgetAllowance,
};
use crate::wasm_budget_files::{default_budget_path, list_budget_files};

/// Summary of allowances folded into a single WASM artifact's base budget line
/// during `cargo xtask release`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldedAllowanceSummary {
    /// Target WASM artifact filename.
    pub artifact: String,
    /// Base budget recorded in `site/pkg-budget/<bundle>.txt` before folding.
    pub base_budget: u64,
    /// Effective budget (`base_budget + sum(allowances)`).
    pub effective_budget: u64,
    /// Final budget written back after applying the release ratchet once.
    pub final_budget: u64,
    /// Allowances folded and deleted for this artifact.
    pub allowances: Vec<BudgetAllowance>,
}

/// Folds all pending per-feature allowances under `site/pkg-budget/allowances/`
/// into their per-bundle `site/pkg-budget/<bundle>.txt` base lines, writes one
/// `# reason:` comment per folded allowance, applies the downward ratchet once
/// when the built artifact exists under `site/pkg/`, and deletes the folded
/// allowance files (plus now-empty allowance directories).
///
/// Validates every bundle and built artifact in memory before mutating disk so
/// a failure leaves both bundle files and allowance files untouched.
pub fn fold_allowances(root: &Path) -> Result<Vec<FoldedAllowanceSummary>, String> {
    let budget_dir = default_budget_path(root);
    if !budget_dir.is_dir() {
        return Ok(Vec::new());
    }

    let allowances = load_allowances(&budget_dir)?;
    if allowances.is_empty() {
        return Ok(Vec::new());
    }

    let bundle_files = list_budget_files(&budget_dir)?;
    let mut matched: BTreeSet<String> = BTreeSet::new();
    let mut updates: Vec<(PathBuf, String)> = Vec::new();
    let mut summaries: Vec<FoldedAllowanceSummary> = Vec::new();

    for bundle_file in &bundle_files {
        let content = fs::read_to_string(bundle_file)
            .map_err(|e| format!("reading {}: {e}", bundle_file.display()))?;
        let (updated, bundle_summaries) =
            fold_bundle_content(root, &content, &allowances, &mut matched)?;
        if let Some(new_content) = updated {
            updates.push((bundle_file.clone(), new_content));
            summaries.extend(bundle_summaries);
        }
    }

    validate_matched_allowances(&allowances, &matched)?;
    write_folded_bundles(&updates)?;
    remove_folded_allowance_files(&budget_dir, &allowances)?;

    Ok(summaries)
}

/// Rewrites one per-bundle budget file's contents in memory, folding any
/// matching allowances and applying the release ratchet when the built binary
/// exists under `root/site/pkg/`. Returns `(Some(new_content), summaries)` when
/// at least one entry changed, or `(None, Vec::new())` when untouched.
fn fold_bundle_content(
    root: &Path,
    content: &str,
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
    matched: &mut BTreeSet<String>,
) -> Result<(Option<String>, Vec<FoldedAllowanceSummary>), String> {
    let mut changed = false;
    let mut out = String::with_capacity(content.len() + 256);
    let mut summaries = Vec::new();

    for raw_line in content.lines() {
        if let Some((artifact, base)) = parse_budget_entry_line(raw_line) {
            if let Some(list) = allowances.get(artifact) {
                let effective = base.saturating_add(allowance_sum(list));
                let (final_budget, ratcheted_measured) =
                    apply_release_ratchet(root, artifact, effective, list)?;

                for item in list {
                    out.push_str(&format!(
                        "# reason: {} (+{} B, folded from allowance {})\n",
                        item.reason, item.bytes, item.slug
                    ));
                }
                if let Some(measured) = ratcheted_measured {
                    out.push_str(&format!(
                        "# reason: release ratchet tightened after folding allowances (measured {measured} bytes)\n"
                    ));
                }
                out.push_str(&format!("{artifact} {final_budget}\n"));
                matched.insert(artifact.to_string());
                summaries.push(FoldedAllowanceSummary {
                    artifact: artifact.to_string(),
                    base_budget: base,
                    effective_budget: effective,
                    final_budget,
                    allowances: list.clone(),
                });
                changed = true;
                continue;
            }
        }
        out.push_str(raw_line);
        out.push('\n');
    }

    if changed {
        Ok((Some(out), summaries))
    } else {
        Ok((None, Vec::new()))
    }
}

/// Checks a built artifact against `effective` during release folding and
/// tightens once when the built artifact has excess headroom.
fn apply_release_ratchet(
    root: &Path,
    artifact: &str,
    effective: u64,
    allowances: &[BudgetAllowance],
) -> Result<(u64, Option<u64>), String> {
    let wasm_path = root.join("site/pkg").join(artifact);
    if !wasm_path.is_file() {
        return Ok((effective, None));
    }
    let measured = fs::metadata(&wasm_path)
        .map_err(|e| format!("reading {}: {e}", wasm_path.display()))?
        .len();
    if measured > effective {
        return Err(format!(
            "{artifact} size ({measured}) exceeds budget ({effective}; counted allowances: {})",
            format_allowance_paths(allowances)
        ));
    }
    if has_excess_headroom(measured, effective) {
        return Ok((tightened_budget(measured), Some(measured)));
    }
    Ok((effective, None))
}

fn write_folded_bundles(updates: &[(PathBuf, String)]) -> Result<(), String> {
    for (bundle_file, updated) in updates {
        fs::write(bundle_file, updated)
            .map_err(|e| format!("writing {}: {e}", bundle_file.display()))?;
    }
    Ok(())
}

fn remove_folded_allowance_files(
    budget_dir: &Path,
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
) -> Result<(), String> {
    let allowances_dir = budget_dir.join("allowances");
    for list in allowances.values() {
        for item in list {
            fs::remove_file(&item.path)
                .map_err(|e| format!("removing {}: {e}", item.path.display()))?;
        }
        if let Some(parent) = list.first().and_then(|a| a.path.parent()) {
            remove_dir_if_empty(parent);
        }
    }
    remove_dir_if_empty(&allowances_dir);
    Ok(())
}

fn remove_dir_if_empty(dir: &Path) {
    if let Ok(mut iter) = fs::read_dir(dir) {
        if iter.next().is_none() {
            let _ = fs::remove_dir(dir);
        }
    }
}
