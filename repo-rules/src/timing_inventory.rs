//! Per-crate timing-test inventory schema, TOML parser, and workspace loader.
//!
//! Each crate with timing tests declares them in `crates/<crate>/timing-inventory.toml`
//! (or `xtask/timing-inventory.toml`), avoiding merge conflicts across parallel plans.

use std::fs;
use std::path::{Path, PathBuf};

use crate::capabilities::{string as parse_toml_string, strip_comment as strip_toml_comment};

/// How a timing test keeps itself machine-independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingKind {
    /// Absolute wall-clock real-time target isolated behind `#[ignore = "realtime_budget"]`.
    RealtimeBudget,
    /// Regression guard comparing against a same-run reference loop (or p99/median ratio).
    SameRunRatio,
    /// Diagnostic timing print with no timing assertion.
    PrintOnly,
    /// Unit test for a clock or ratio-measurement helper itself.
    ClockUnitTest,
}

impl TimingKind {
    /// Parses a `kind = "..."` value from a crate's `timing-inventory.toml`.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim() {
            "RealtimeBudget" | "realtime_budget" => Ok(Self::RealtimeBudget),
            "SameRunRatio" | "same_run_ratio" => Ok(Self::SameRunRatio),
            "PrintOnly" | "print_only" => Ok(Self::PrintOnly),
            "ClockUnitTest" | "clock_unit_test" => Ok(Self::ClockUnitTest),
            other => Err(format!(
                "unknown timing kind `{other}` (expected RealtimeBudget, SameRunRatio, PrintOnly, or ClockUnitTest)"
            )),
        }
    }

    /// Canonical string representation written into `timing-inventory.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RealtimeBudget => "RealtimeBudget",
            Self::SameRunRatio => "SameRunRatio",
            Self::PrintOnly => "PrintOnly",
            Self::ClockUnitTest => "ClockUnitTest",
        }
    }
}

/// One classified timing test in the workspace inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryEntry {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// Machine-independence category.
    pub kind: TimingKind,
    /// Short summary of what this test guards.
    pub guards: String,
}

#[derive(Default)]
struct RawEntry {
    file: Option<String>,
    test: Option<String>,
    kind: Option<TimingKind>,
    guards: Option<String>,
    line: usize,
}

/// Returns the repo-relative `timing-inventory.toml` path that owns
/// `source_rel` (for example `crates/simbiguity-wind/timing-inventory.toml` or
/// `xtask/timing-inventory.toml`).
pub fn inventory_path_for_source(source_rel: &str) -> String {
    let normalized = source_rel.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("crates/") {
        if let Some((krate, _)) = rest.split_once('/') {
            return format!("crates/{krate}/timing-inventory.toml");
        }
    }
    if normalized.starts_with("xtask/") {
        return "xtask/timing-inventory.toml".to_string();
    }
    "timing-inventory.toml".to_string()
}

/// Validates that a raw `[[entry]]` block defines every required field and
/// resolves its crate-relative `file` path against `prefix_slash`.
fn finalize_raw_entry(
    prefix_slash: &str,
    idx: usize,
    entry: RawEntry,
) -> Result<InventoryEntry, String> {
    let label = format!("entry #{} (line {})", idx + 1, entry.line);
    let raw_file = entry
        .file
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{label}: missing `file`"))?;
    let file = if prefix_slash.is_empty() || raw_file.starts_with(prefix_slash) {
        raw_file
    } else {
        format!("{prefix_slash}{raw_file}")
    };
    let test = entry
        .test
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{label}: missing `test`"))?;
    let kind = entry
        .kind
        .ok_or_else(|| format!("{label}: missing `kind`"))?;
    let guards = entry
        .guards
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{label}: missing `guards`"))?;
    Ok(InventoryEntry {
        file,
        test,
        kind,
        guards,
    })
}

/// Parses one crate's `timing-inventory.toml` text into [`InventoryEntry`]
/// items. Each `[[entry]]` declares `file`, `test`, `kind`, and `guards`;
/// crate-relative `file` paths (such as `src/lib.rs` or `tests/acceptance.rs`)
/// are prefixed with `crate_prefix` (such as `crates/simbiguity-wind` or
/// `xtask`).
pub fn parse_timing_inventory(
    crate_prefix: &str,
    text: &str,
) -> Result<Vec<InventoryEntry>, String> {
    let mut raw_entries: Vec<RawEntry> = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[entry]]" {
            raw_entries.push(RawEntry {
                line: line_no,
                ..RawEntry::default()
            });
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!(
                "line {line_no}: expected `key = value`, found `{line}`"
            ));
        };
        let Some(cur) = raw_entries.last_mut() else {
            return Err(format!(
                "line {line_no}: key appeared before the first [[entry]]"
            ));
        };
        let key = key.trim();
        let val = parse_toml_string(value.trim()).map_err(|m| format!("line {line_no}: {m}"))?;
        match key {
            "file" => cur.file = Some(val),
            "test" => cur.test = Some(val),
            "kind" => {
                cur.kind =
                    Some(TimingKind::parse(&val).map_err(|m| format!("line {line_no}: {m}"))?)
            }
            "guards" => cur.guards = Some(val),
            other => return Err(format!("line {line_no}: unknown key `{other}`")),
        }
    }

    let prefix = crate_prefix.trim_end_matches('/');
    let prefix_slash = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };

    raw_entries
        .into_iter()
        .enumerate()
        .map(|(idx, entry)| finalize_raw_entry(&prefix_slash, idx, entry))
        .collect()
}

/// Collects `(crate_prefix, path)` for every `crates/*/timing-inventory.toml`
/// and `xtask/timing-inventory.toml` under `root`, sorted by crate directory.
fn discover_inventory_files(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let crates_dir = root.join("crates");
    if crates_dir.is_dir() {
        let mut dirs: Vec<PathBuf> = fs::read_dir(&crates_dir)
            .map_err(|e| format!("reading {}: {e}", crates_dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let inv = dir.join("timing-inventory.toml");
            if inv.is_file() {
                let name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| format!("non-UTF-8 crate dir: {}", dir.display()))?;
                files.push((format!("crates/{name}"), inv));
            }
        }
    }
    let xtask_inv = root.join("xtask/timing-inventory.toml");
    if xtask_inv.is_file() {
        files.push(("xtask".to_string(), xtask_inv));
    }
    Ok(files)
}

/// Loads every per-crate timing inventory under `crates/*/timing-inventory.toml`
/// and `xtask/timing-inventory.toml`.
pub fn load_workspace_timing_inventory(root: &Path) -> Result<Vec<InventoryEntry>, String> {
    let mut all = Vec::new();
    for (prefix, path) in discover_inventory_files(root)? {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let entries = parse_timing_inventory(&prefix, &text)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        all.extend(entries);
    }
    Ok(all)
}
