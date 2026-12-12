//! Guards the `9a1011fd` WASM budget-gate investigation note and verifies that
//! any `crates/simbiguity-render/` change pushing a render-linked WASM binary
//! over its `site/pkg-budget.txt` limit is matched by `.codeyam/editor.json`'s
//! `build-site` static check and refused by `scripts/check-budgets.sh`.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::json::Json;
use crate::static_checks::{self, TempFixtureDir};
use crate::wasm_budget;

/// Path (relative to the repository root) of the `9a1011fd` root-cause note.
pub const INVESTIGATION_NOTE_PATH: &str = "docs/wasm-budget-gate-9a1011fd.md";

/// The three WASM artifacts pushed over budget when `9a1011fd` was rebased onto
/// `26b90082`, alongside the exact over-budget byte deltas recorded in `d112b554`.
pub const REGRESSED_RENDER_WASM_ARTIFACTS: &[(&str, usize)] = &[
    ("simbiguity_waves_wasm.simd.wasm", 518),
    ("simbiguity_plants_wasm.wasm", 181),
    ("simbiguity_plants_wasm.simd.wasm", 303),
];

/// Required evidence tokens in [`INVESTIGATION_NOTE_PATH`] confirming the root
/// cause, run records, quoted rules, toolchain check, and fix.
const REQUIRED_EVIDENCE_MARKERS: &[&str] = &[
    "9a1011fd",
    "26b90082",
    "5d51b5b",
    "54c84190408f229e",
    "05bb057f34e7f018",
    "FAST_MODE",
    "queueHeadClaimedAt",
    "push:sync",
    "verify-build",
    "build-site",
    "simbiguity_waves_wasm.simd.wasm",
    "simbiguity_plants_wasm.wasm",
    "simbiguity_plants_wasm.simd.wasm",
    "rust-toolchain.toml",
    "1.99.0",
];

/// Checks that `note` contains every required evidence marker identifying the
/// `9a1011fd` root cause, quoted run records, and gate rules.
///
/// Returns `Ok(())` when all markers are present, or `Err(missing)` listing the
/// absent markers.
pub fn validate_investigation_note(note: &str) -> Result<(), Vec<&'static str>> {
    let missing: Vec<&'static str> = REQUIRED_EVIDENCE_MARKERS
        .iter()
        .copied()
        .filter(|marker| !note.contains(marker))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

/// Lists every `crates/*-wasm` bridge crate whose `Cargo.toml` depends on
/// `simbiguity-render`, sorted by crate name.
pub fn render_dependent_wasm_crates(root: &Path) -> Result<Vec<String>, String> {
    let mut bridges = Vec::new();
    for dir in crate::crate_dirs(root)? {
        let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.ends_with("-wasm") {
            continue;
        }
        let manifest_path = dir.join("Cargo.toml");
        let manifest = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
        let (workspace_deps, _) = crate::dependencies(&manifest);
        if workspace_deps.iter().any(|dep| dep == "simbiguity-render") {
            bridges.push(name.to_string());
        }
    }
    bridges.sort();
    Ok(bridges)
}

/// Returns `true` when `partitions` contains an entry named `partition_name`
/// whose `dependsOn` array includes `dep_name`.
fn partition_depends_on(partitions: &[Json], partition_name: &str, dep_name: &str) -> bool {
    partitions.iter().any(|entry| {
        entry.get("name").and_then(Json::as_str) == Some(partition_name)
            && static_checks::json_string_array(entry, "dependsOn").contains(&dep_name)
    })
}

/// Returns every `*-wasm` crate depending on `simbiguity-render` whose
/// `.codeyam/editor.json` `testPartitions` entry is missing or omits
/// `"simbiguity-render"` from `dependsOn`.
pub fn missing_render_partition_deps(
    root: &Path,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let partitions = editor_json
        .get("testPartitions")
        .ok_or_else(|| "missing testPartitions in .codeyam/editor.json".to_string())?
        .items();

    let mut missing = Vec::new();
    for crate_name in render_dependent_wasm_crates(root)? {
        if !partition_depends_on(partitions, &crate_name, "simbiguity-render") {
            missing.push(crate_name);
        }
    }
    Ok(missing)
}

/// Matches a repo-relative path against the simple glob subset used in
/// `.codeyam/editor.json` `staticChecks` (`**/*.ext`, `prefix/**`, exact path).
pub fn static_check_glob_matches(pattern: &str, rel_path: &str) -> bool {
    if pattern == rel_path {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix("**/*") {
        return rel_path.ends_with(suffix);
    }
    if let Some(prefix) = pattern.strip_suffix("/**") {
        return rel_path.starts_with(prefix)
            && rel_path.as_bytes().get(prefix.len()) == Some(&b'/');
    }
    if let Some(rest) = pattern.strip_prefix("**/") {
        return rel_path == rest || rel_path.ends_with(&format!("/{rest}"));
    }
    false
}

/// Returns `true` when `.codeyam/editor.json`'s `build-site` static check is
/// ready and both its `filePatterns` and `inputs` match `rel_path` (for
/// example, a changed file under `crates/simbiguity-render/src/`).
pub fn build_site_matches_path(editor_json: &Json, rel_path: &str) -> Result<bool, String> {
    if !static_checks::build_site_gate_ready(editor_json)? {
        return Ok(false);
    }
    let Some(entry) = static_checks::find_static_check(editor_json, "build-site")? else {
        return Ok(false);
    };
    let matches_field = |field: &str| {
        static_checks::json_string_array(entry, field)
            .into_iter()
            .any(|pat| static_check_glob_matches(pat, rel_path))
    };
    Ok(matches_field("filePatterns") && matches_field("inputs"))
}

/// Populates `dir` with dummy WASM files for every entry in `entries`, sizing
/// `target_artifact` to `budget + over_bytes` and every other entry to its
/// exact `budget` (so neither over-budget nor downward-ratchet checks trip on
/// non-target artifacts).
fn write_real_budget_fixture(
    dir: &Path,
    entries: &[(String, u64)],
    target_artifact: &str,
    over_bytes: usize,
) -> Result<(), String> {
    let mut found_target = false;
    for (artifact, budget) in entries {
        let base =
            usize::try_from(*budget).map_err(|e| format!("budget overflow for {artifact}: {e}"))?;
        let size = if artifact == target_artifact {
            found_target = true;
            base.saturating_add(over_bytes)
        } else {
            base
        };
        fs::write(dir.join(artifact), vec![0u8; size])
            .map_err(|e| format!("write fixture {artifact}: {e}"))?;
    }
    if !found_target {
        return Err(format!("{target_artifact} not found in budget entries"));
    }
    Ok(())
}

/// Runs the repository's real `scripts/check-budgets.sh` against the real
/// `site/pkg-budget.txt` and `scripts/build-site.sh` with `target_artifact`
/// inflated to `limit + over_bytes` (all other artifacts set within budget).
///
/// Returns `Ok(true)` when the budget gate refuses `target_artifact` with a
/// non-zero exit naming the artifact and `"exceeds budget"`.
pub fn check_real_budget_refuses_artifact(
    root: &Path,
    target_artifact: &str,
    over_bytes: usize,
) -> Result<bool, String> {
    let real_budget_path = root.join("site/pkg-budget.txt");
    let real_build_script = root.join("scripts/build-site.sh");
    let budget_src = fs::read_to_string(&real_budget_path)
        .map_err(|e| format!("failed to read {}: {e}", real_budget_path.display()))?;
    let entries = wasm_budget::parse_budget_entries(&budget_src)?;

    let pkg_dir = TempFixtureDir::create("repo-rules-render-budget")?;
    write_real_budget_fixture(pkg_dir.path(), &entries, target_artifact, over_bytes)?;

    let output = Command::new("sh")
        .current_dir(pkg_dir.path())
        .arg(root.join("scripts/check-budgets.sh"))
        .arg(&real_budget_path)
        .arg(pkg_dir.path())
        .arg(&real_build_script)
        .output()
        .map_err(|e| format!("run scripts/check-budgets.sh: {e}"))?;

    static_checks::interpret_budget_output(&output, target_artifact)
}

#[cfg(test)]
#[path = "render_budget_gate_tests.rs"]
mod tests;
