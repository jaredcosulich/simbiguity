//! Per-feature WASM budget allowance files
//! (`site/pkg-budget/allowances/<wasm>/<slug>.txt`) parsing, loading, and
//! application onto base budgets.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// One per-feature byte allowance loaded from
/// `site/pkg-budget/allowances/<wasm_file>/<slug>.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetAllowance {
    /// Target WASM artifact filename (e.g. `"simbiguity_house_wasm.simd.wasm"`).
    pub artifact: String,
    /// Feature slug derived from the `<slug>.txt` filename stem.
    pub slug: String,
    /// Additional bytes granted on top of the base budget.
    pub bytes: u64,
    /// Human-readable reason explaining the growth.
    pub reason: String,
    /// Path to the allowance file on disk.
    pub path: PathBuf,
}

/// Parses a `+<bytes>` token from an allowance line, rejecting missing `+`
/// prefixes, non-numeric byte counts, or `u64` overflows while naming `path`.
fn parse_delta_bytes(delta_token: &str, path: &Path) -> Result<u64, String> {
    let Some(digits) = delta_token.strip_prefix('+') else {
        return Err(format!(
            "Malformed allowance file {}: allowance '{}' must start with '+<bytes>'",
            path.display(),
            delta_token
        ));
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "Malformed allowance file {}: non-numeric byte count '{}' (expected '+<bytes> <reason>')",
            path.display(),
            delta_token
        ));
    }
    digits.parse().map_err(|_| {
        format!(
            "Malformed allowance file {}: byte count '{}' overflows u64",
            path.display(),
            delta_token
        )
    })
}

/// Parses a single per-feature allowance file containing one `+<bytes> <reason>`
/// line (ignoring blank lines and `#` comments). Rejects empty files, multi-line
/// files, missing `+` prefixes, non-numeric byte counts, or missing reasons,
/// always naming `path` in the error message.
pub fn parse_allowance_line(content: &str, path: &Path) -> Result<(u64, String), String> {
    let mut active_lines = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));

    let Some(line) = active_lines.next() else {
        return Err(format!(
            "Malformed allowance file {}: expected one '+<bytes> <reason>' line, found none",
            path.display()
        ));
    };
    if active_lines.next().is_some() {
        return Err(format!(
            "Malformed allowance file {}: expected exactly one '+<bytes> <reason>' line",
            path.display()
        ));
    }

    let Some((delta_token, rest)) = line.split_once(char::is_whitespace) else {
        return Err(format!(
            "Malformed allowance file {}: missing reason in '{}' (expected '+<bytes> <reason>')",
            path.display(),
            line
        ));
    };
    let reason = rest.trim();
    if reason.is_empty() {
        return Err(format!(
            "Malformed allowance file {}: missing reason in '{}' (expected '+<bytes> <reason>')",
            path.display(),
            line
        ));
    }

    let bytes = parse_delta_bytes(delta_token, path)?;
    Ok((bytes, reason.to_string()))
}

/// Loads all `*.txt` allowance files for a single artifact directory, sorted
/// deterministically by filename.
fn load_artifact_allowances(
    artifact_dir: &Path,
    artifact: &str,
) -> Result<Vec<BudgetAllowance>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(artifact_dir)
        .map_err(|e| format!("reading {}: {e}", artifact_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("txt"))
        .collect();
    files.sort();

    let mut list = Vec::with_capacity(files.len());
    for file in files {
        let text =
            fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        let (bytes, reason) = parse_allowance_line(&text, &file)?;
        let slug = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        list.push(BudgetAllowance {
            artifact: artifact.to_string(),
            slug,
            bytes,
            reason,
            path: file,
        });
    }
    Ok(list)
}

/// Loads all per-feature allowance files under `<budget_dir>/allowances/<wasm_file>/*.txt`,
/// grouped by `<wasm_file>` and sorted deterministically by slug/path.
///
/// Returns an empty map when `<budget_dir>/allowances` does not exist.
pub fn load_allowances(
    budget_dir: &Path,
) -> Result<BTreeMap<String, Vec<BudgetAllowance>>, String> {
    let allowances_dir = budget_dir.join("allowances");
    if !allowances_dir.exists() {
        return Ok(BTreeMap::new());
    }
    if !allowances_dir.is_dir() {
        return Err(format!(
            "Allowance store {} is not a directory",
            allowances_dir.display()
        ));
    }

    let mut artifact_dirs: Vec<PathBuf> = fs::read_dir(&allowances_dir)
        .map_err(|e| format!("reading {}: {e}", allowances_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    artifact_dirs.sort();

    let mut by_artifact: BTreeMap<String, Vec<BudgetAllowance>> = BTreeMap::new();
    for artifact_dir in artifact_dirs {
        let Some(artifact) = artifact_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let list = load_artifact_allowances(&artifact_dir, artifact)?;
        if !list.is_empty() {
            by_artifact.insert(artifact.to_string(), list);
        }
    }

    Ok(by_artifact)
}

/// Sums the byte allowances in `allowances` using saturating arithmetic.
pub fn allowance_sum(allowances: &[BudgetAllowance]) -> u64 {
    allowances
        .iter()
        .fold(0u64, |acc, item| acc.saturating_add(item.bytes))
}

/// Formats a comma-separated list of allowance file paths for diagnostic output.
pub(crate) fn format_allowance_paths(allowances: &[BudgetAllowance]) -> String {
    allowances
        .iter()
        .map(|a| a.path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rejects any allowance targeting an artifact absent from `matched`.
pub(crate) fn validate_matched_allowances(
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
    matched: &BTreeSet<String>,
) -> Result<(), String> {
    for (artifact, list) in allowances {
        if !matched.contains(artifact) {
            return Err(format!(
                "Allowance for unknown budget artifact {artifact} ({})",
                format_allowance_paths(list)
            ));
        }
    }
    Ok(())
}

/// Recognizes a `<artifact> <bytes>` budget line, returning `None` for blank
/// lines, `#` comments, or non-matching lines.
pub(crate) fn parse_budget_entry_line(raw_line: &str) -> Option<(&str, u64)> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let mut parts = trimmed.split_whitespace();
    let artifact = parts.next()?;
    let budget = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((artifact, budget))
}

/// Adds loaded per-feature allowances onto base `(artifact, bytes)` budget
/// entries, rejecting any allowance whose target artifact has no base entry.
pub fn apply_allowances_to_entries(
    mut entries: Vec<(String, u64)>,
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
) -> Result<Vec<(String, u64)>, String> {
    if allowances.is_empty() {
        return Ok(entries);
    }

    let mut matched: BTreeSet<String> = BTreeSet::new();
    for (artifact, budget) in &mut entries {
        if let Some(list) = allowances.get(artifact.as_str()) {
            *budget = budget.saturating_add(allowance_sum(list));
            matched.insert(artifact.clone());
        }
    }

    validate_matched_allowances(allowances, &matched)?;
    Ok(entries)
}

/// Rewrites `<artifact> <base>` lines in combined budget text to their
/// effective budgets (`base + sum(allowances)`), inserting `# reason:` lines
/// for each counted allowance directly above the entry so `# reason:` validators
/// continue to pass.
pub fn apply_allowances_to_source(
    source: &str,
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
) -> Result<String, String> {
    if allowances.is_empty() {
        return Ok(source.to_string());
    }

    let mut out = String::with_capacity(source.len() + 256);
    let mut matched: BTreeSet<String> = BTreeSet::new();

    for raw_line in source.lines() {
        if let Some((artifact, base)) = parse_budget_entry_line(raw_line) {
            if let Some(list) = allowances.get(artifact) {
                let effective = base.saturating_add(allowance_sum(list));
                for item in list {
                    out.push_str(&format!(
                        "# reason: allowance ({}): +{} B {}\n",
                        item.slug, item.bytes, item.reason
                    ));
                }
                out.push_str(&format!("{artifact} {effective}\n"));
                matched.insert(artifact.to_string());
                continue;
            }
        }
        out.push_str(raw_line);
        out.push('\n');
    }

    validate_matched_allowances(allowances, &matched)?;
    Ok(out)
}

/// Formats the dry-run summary listing every pending allowance that
/// `cargo xtask release` would fold into `site/pkg-budget/`.
pub fn format_dry_run_allowances(
    allowances: &BTreeMap<String, Vec<BudgetAllowance>>,
) -> Option<String> {
    let total: usize = allowances.values().map(Vec::len).sum();
    if total == 0 {
        return None;
    }

    let mut lines = vec![format!(
        "release: would fold {total} WASM budget allowance(s) into site/pkg-budget/ and remove them:"
    )];
    for (artifact, list) in allowances {
        for item in list {
            lines.push(format!(
                "  - {artifact}: +{} B ({}: {})",
                item.bytes, item.slug, item.reason
            ));
        }
    }
    Some(lines.join("\n"))
}
