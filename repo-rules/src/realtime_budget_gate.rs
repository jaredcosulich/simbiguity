//! Dynamic crate discovery and CI/editor gate verification for serial
//! `#[ignore = "realtime_budget"]` timing tests.
//!
//! Discovers owning Cargo packages from [`crate::timing_budget::scan_workspace_timing_tests`]
//! and checks that `.github/workflows/ci.yml`, `scripts/check-all.sh`, and
//! `.codeyam/editor.json` run every discovered crate serially (`--ignored --test-threads=1`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::static_checks;
use crate::timing_budget::{scan_workspace_timing_tests, ScannedTimingTest};

/// Binary name inside `repo-rules` that prints `-p <crate> ...` for every
/// workspace crate holding at least one `#[ignore = "realtime_budget"]` test.
pub const REALTIME_CRATES_BIN: &str = "realtime-budget-crates";

/// Extracts `name = "..."` from the `[package]` table of a `Cargo.toml` file.
pub fn package_name_from_manifest(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            if key.trim() == "name" {
                let val = val.trim();
                if let Some(unquoted) = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

/// Maps a repo-relative Rust source path (`crates/<dir>/...` or `xtask/...`)
/// to its package directory under `root` and its fallback directory name.
fn package_dir_for_source_path(root: &Path, rel_path: &str) -> Result<(PathBuf, String), String> {
    let normalized = rel_path.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("crates/") {
        let dir_name = rest
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("cannot derive crate directory from '{rel_path}'"))?;
        Ok((root.join("crates").join(dir_name), dir_name.to_string()))
    } else if normalized.starts_with("xtask/") {
        Ok((root.join("xtask"), "xtask".to_string()))
    } else {
        Err(format!(
            "timing test path '{rel_path}' is outside crates/ and xtask/"
        ))
    }
}

pub(crate) fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))
}

/// Resolves the Cargo package name that owns a repo-relative Rust source path
/// such as `crates/simbiguity-render/src/trace/tests.rs` or `xtask/src/walk_path.rs`.
pub fn crate_name_for_source_path(root: &Path, rel_path: &str) -> Result<String, String> {
    let (pkg_dir, fallback_name) = package_dir_for_source_path(root, rel_path)?;
    let manifest_path = pkg_dir.join("Cargo.toml");
    if manifest_path.is_file() {
        let text = read_text(&manifest_path)?;
        if let Some(name) = package_name_from_manifest(&text) {
            return Ok(name);
        }
    }
    Ok(fallback_name)
}

/// Returns the sorted, deduplicated Cargo package names that contain at least
/// one `#[ignore = "realtime_budget"]` test in `scanned`.
pub fn realtime_budget_crates_from_scanned(
    root: &Path,
    scanned: &[ScannedTimingTest],
) -> Result<Vec<String>, String> {
    let mut crates = Vec::new();
    for test in scanned.iter().filter(|t| t.ignored_realtime_budget) {
        let name = crate_name_for_source_path(root, &test.file)?;
        if !crates.contains(&name) {
            crates.push(name);
        }
    }
    crates.sort();
    Ok(crates)
}

/// Scans the workspace under `root` and returns the sorted, deduplicated Cargo
/// package names holding `#[ignore = "realtime_budget"]` tests.
pub fn realtime_budget_crates(root: &Path) -> Result<Vec<String>, String> {
    let scanned = scan_workspace_timing_tests(root)?;
    realtime_budget_crates_from_scanned(root, &scanned)
}

/// Formats package names as Cargo `-p <crate>` CLI flags.
pub fn format_cargo_package_flags(crates: &[String]) -> String {
    crates
        .iter()
        .map(|name| format!("-p {name}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Formats discovered real-time budget crates for CLI stdout: one package name
/// per line when `names_only` is true, or space-separated `-p <crate>` flags.
pub fn format_crate_output(crates: &[String], names_only: bool) -> String {
    if names_only {
        crates.join("\n")
    } else {
        format_cargo_package_flags(crates)
    }
}

/// Returns `true` when `cmd` invokes `cargo test` with both `--ignored` and
/// single-threaded execution (`--test-threads=1` or `--test-threads 1`).
pub fn command_runs_ignored_serially(cmd: &str) -> bool {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let Some(cargo_idx) = tokens.iter().position(|t| *t == "cargo") else {
        return false;
    };
    if tokens.get(cargo_idx + 1) != Some(&"test") {
        return false;
    }
    let has_ignored = tokens.contains(&"--ignored");
    let has_serial = tokens.contains(&"--test-threads=1")
        || tokens
            .windows(2)
            .any(|pair| pair[0] == "--test-threads" && pair[1] == "1");
    has_ignored && has_serial
}

pub(crate) fn strip_exec_prefix(cmd: &str) -> &str {
    let trimmed = cmd.trim_start();
    trimmed
        .strip_prefix("exec ")
        .map_or(trimmed, str::trim_start)
}

fn dynamic_crate_vars(commands: &[String]) -> Vec<String> {
    let mut vars = Vec::new();
    for line in commands {
        let t = line.trim();
        let rest = t
            .strip_prefix("export ")
            .or_else(|| t.strip_prefix("local "))
            .unwrap_or(t)
            .trim_start();
        let Some((lhs, rhs)) = rest.split_once('=') else {
            continue;
        };
        let valid_ident = !lhs.is_empty()
            && !lhs.starts_with(|c: char| c.is_ascii_digit())
            && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid_ident && rhs.contains(REALTIME_CRATES_BIN) && !vars.iter().any(|v| v == lhs) {
            vars.push(lhs.to_string());
        }
    }
    vars
}

fn references_dynamic_var(tokens: &[&str], dynamic_vars: &[String]) -> bool {
    tokens.iter().any(|tok| {
        let Some(rest) = tok.trim_matches('"').strip_prefix('$') else {
            return false;
        };
        let inner = rest
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .unwrap_or(rest);
        dynamic_vars.iter().any(|var| var == inner)
    })
}

pub(crate) fn cargo_test_targets_crate(
    cmd: &str,
    crate_name: &str,
    dynamic_vars: &[String],
) -> bool {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    if cmd.contains(REALTIME_CRATES_BIN)
        || references_dynamic_var(&tokens, dynamic_vars)
        || tokens.contains(&"--workspace")
    {
        return true;
    }
    let eq_flag = format!("--package={crate_name}");
    tokens.iter().any(|t| *t == eq_flag)
        || tokens
            .windows(2)
            .any(|p| (p[0] == "-p" || p[0] == "--package") && p[1] == crate_name)
}

// Accepts `sh`/`bash` and trailing args (e.g. `{test_names}`), unlike `static_checks::invoked_shell_script`.
pub(crate) fn invoked_repo_script(cmd: &str) -> Option<&str> {
    let mut parts = cmd.split_whitespace();
    let (first, second) = (parts.next()?, parts.next()?);
    ((first == "sh" || first == "bash") && second.ends_with(".sh")).then_some(second)
}

fn script_covers_realtime_crate(
    root: &Path,
    script_rel: &str,
    crate_name: &str,
    depth: usize,
) -> Result<bool, String> {
    let script_path = root.join(script_rel);
    if !script_path.is_file() {
        return Ok(false);
    }
    let body = read_text(&script_path)?;
    let commands = static_checks::extract_shell_commands(&body);
    let dyn_vars = dynamic_crate_vars(&commands);
    for line in &commands {
        let trimmed = strip_exec_prefix(line);
        if command_runs_ignored_serially(trimmed)
            && cargo_test_targets_crate(trimmed, crate_name, &dyn_vars)
        {
            return Ok(true);
        }
        if invoked_repo_script(trimmed).is_some()
            && command_covers_realtime_crate_depth(root, trimmed, crate_name, depth + 1)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns `true` when `cmd` (or a repo-local shell script it invokes, up to
/// depth 3) runs `crate_name`'s ignored tests serially (`--ignored` and
/// `--test-threads=1`).
pub fn command_covers_realtime_crate(
    root: &Path,
    cmd: &str,
    crate_name: &str,
) -> Result<bool, String> {
    command_covers_realtime_crate_depth(root, cmd, crate_name, 0)
}

fn command_covers_realtime_crate_depth(
    root: &Path,
    cmd: &str,
    crate_name: &str,
    depth: usize,
) -> Result<bool, String> {
    if depth > 3 {
        return Ok(false);
    }
    let stripped = strip_exec_prefix(cmd);
    if command_runs_ignored_serially(stripped)
        && cargo_test_targets_crate(stripped, crate_name, &[])
    {
        return Ok(true);
    }
    let Some(script_rel) = invoked_repo_script(stripped) else {
        return Ok(false);
    };
    script_covers_realtime_crate(root, script_rel, crate_name, depth)
}

fn parse_yaml_run_value(trimmed: &str) -> Option<&str> {
    let key_part = trimmed.strip_prefix("- ").map_or(trimmed, str::trim_start);
    let val = key_part.strip_prefix("run:")?.trim();
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        Some(&val[1..val.len() - 1])
    } else {
        Some(val)
    }
}

fn is_yaml_block_scalar(val: &str) -> bool {
    matches!(val, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn collect_yaml_block_commands(
    lines: &[&str],
    start: usize,
    parent_indent: usize,
) -> (Vec<String>, usize) {
    let mut commands = Vec::new();
    let mut idx = start;
    while idx < lines.len() {
        let next = lines[idx];
        if next.trim().is_empty() {
            idx += 1;
            continue;
        }
        let next_indent = next.len() - next.trim_start().len();
        if next_indent <= parent_indent {
            break;
        }
        let cmd = next.trim();
        if !cmd.starts_with('#') {
            commands.push(cmd.to_string());
        }
        idx += 1;
    }
    (commands, idx)
}

/// Extracts every `run:` command line from a GitHub Actions workflow YAML file,
/// handling both single-line (`run: cmd`) and block scalar (`run: |`) steps.
pub fn extract_ci_run_commands(ci_yaml: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let lines: Vec<&str> = ci_yaml.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let raw = lines[i];
        let indent = raw.len() - raw.trim_start().len();
        if let Some(val) = parse_yaml_run_value(raw.trim()) {
            if is_yaml_block_scalar(val) {
                let (block, next_i) = collect_yaml_block_commands(&lines, i + 1, indent);
                commands.extend(block);
                i = next_i;
                continue;
            }
            if !val.is_empty() {
                commands.push(val.to_string());
            }
        }
        i += 1;
    }

    commands
}

/// Returns `true` when any command in `commands` covers `crate_name` serially.
fn any_command_covers_realtime_crate(
    root: &Path,
    commands: &[String],
    crate_name: &str,
) -> Result<bool, String> {
    for cmd in commands {
        if command_covers_realtime_crate(root, cmd, crate_name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns `true` when `.github/workflows/ci.yml` has at least one step whose
/// `run:` command executes `crate_name`'s ignored tests serially.
pub fn ci_covers_realtime_crate(
    root: &Path,
    ci_yaml: &str,
    crate_name: &str,
) -> Result<bool, String> {
    any_command_covers_realtime_crate(root, &extract_ci_run_commands(ci_yaml), crate_name)
}

/// Returns `true` when `scripts/check-all.sh` runs `cargo test --workspace`
/// and then runs a serial ignored-test step covering `crate_name` afterwards.
pub fn check_all_runs_realtime_after_parallel(
    root: &Path,
    check_all_src: &str,
    crate_name: &str,
) -> Result<bool, String> {
    let steps = static_checks::extract_shell_commands(check_all_src);
    let Some(idx) = steps.iter().position(|s| s == "cargo test --workspace") else {
        return Ok(false);
    };
    any_command_covers_realtime_crate(root, &steps[idx + 1..], crate_name)
}

/// Returns `true` when `.codeyam/editor.json`'s `testRunners` contains a
/// runner that both runs `crate_name`'s ignored tests serially and matches
/// `sample_file` in both `sourceFilePatterns` and `testFilePatterns`.
pub fn editor_runner_covers_realtime_test(
    root: &Path,
    editor_json: &Json,
    crate_name: &str,
    sample_file: &str,
) -> Result<bool, String> {
    let runners = editor_json
        .get("testRunners")
        .map(Json::items)
        .unwrap_or(&[]);

    for runner in runners {
        let Some(cmd) = runner.get("command").and_then(Json::as_str) else {
            continue;
        };
        if !command_covers_realtime_crate(root, cmd, crate_name)? {
            continue;
        }
        let matches_field = |field: &str| {
            static_checks::json_string_array(runner, field)
                .into_iter()
                .any(|pat| static_checks::glob_matches(pat, sample_file))
        };
        if matches_field("sourceFilePatterns") && matches_field("testFilePatterns") {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Returns a human-readable list of every `#[ignore = "realtime_budget"]` test
/// in `scanned` that is NOT covered serially by all three gates:
/// `.github/workflows/ci.yml`, `scripts/check-all.sh` (after parallel tests),
/// and `.codeyam/editor.json` `testRunners`.
pub fn find_uncovered_realtime_budget_tests(
    root: &Path,
    scanned: &[ScannedTimingTest],
    ci_yaml: &str,
    check_all_src: &str,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let mut uncovered = Vec::new();

    for test in scanned.iter().filter(|t| t.ignored_realtime_budget) {
        let crate_name = crate_name_for_source_path(root, &test.file)?;
        let mut missing_gates = Vec::new();
        if !ci_covers_realtime_crate(root, ci_yaml, &crate_name)? {
            missing_gates.push(".github/workflows/ci.yml");
        }
        if !check_all_runs_realtime_after_parallel(root, check_all_src, &crate_name)? {
            missing_gates.push("scripts/check-all.sh");
        }
        if !editor_runner_covers_realtime_test(root, editor_json, &crate_name, &test.file)? {
            missing_gates.push(".codeyam/editor.json testRunners");
        }
        if !missing_gates.is_empty() {
            uncovered.push(format!(
                "{} :: {} (crate `{crate_name}`) missing serial runner in: {}",
                test.file,
                test.test,
                missing_gates.join(", ")
            ));
        }
    }

    Ok(uncovered)
}

/// Loads `.github/workflows/ci.yml`, `scripts/check-all.sh`, and
/// `.codeyam/editor.json` under `root`, scans the workspace for
/// `#[ignore = "realtime_budget"]` tests, and returns `(realtime_test_count,
/// uncovered_descriptions)`.
pub fn audit_workspace_realtime_budget_gates(root: &Path) -> Result<(usize, Vec<String>), String> {
    let scanned = scan_workspace_timing_tests(root)?;
    let realtime_count = scanned.iter().filter(|t| t.ignored_realtime_budget).count();
    let ci_yaml = read_text(&root.join(".github/workflows/ci.yml"))?;
    let check_all_src = read_text(&root.join("scripts/check-all.sh"))?;
    let editor_json = static_checks::load_editor_json(root)?;
    let uncovered = find_uncovered_realtime_budget_tests(
        root,
        &scanned,
        &ci_yaml,
        &check_all_src,
        &editor_json,
    )?;
    Ok((realtime_count, uncovered))
}

#[cfg(test)]
#[path = "realtime_budget_gate_tests.rs"]
mod tests;
