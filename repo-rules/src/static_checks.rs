//! Verifies that every step CI runs in `scripts/check-all.sh` is covered by
//! `.codeyam/editor.json` (`staticChecks` + `testRunners`) and that the
//! configured `build-site` budget gate refuses an over-budget WASM build
//! before commit.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::json::{self, Json};

static NEXT_FIXTURE_ID: AtomicUsize = AtomicUsize::new(0);

/// Required `inputs`/`filePatterns` entries on the `build-site` static check so
/// any Rust, script, or budget edit runs the WASM/bench/realism budget gate.
pub const REQUIRED_BUILD_SITE_INPUTS: &[&str] = &[
    "**/*.rs",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "scripts/build-site.sh",
    "scripts/check-budgets.sh",
    "site/pkg-budget/**",
    "site/pkg-baseline.txt",
    "site/bench-budget.txt",
    "site/realism-floor.txt",
];

/// Extracts every executable command line from a POSIX shell script, skipping
/// blank lines, `#` comments, `set -...` option lines, and opt-in env-flag
/// blocks of the form `if [ "${VAR:-0}" = "1" ]; then ... fi`.
pub fn extract_shell_commands(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_opt_in_if = false;
    for raw in script.lines() {
        let line = raw.trim();
        if in_opt_in_if {
            if line == "fi" {
                in_opt_in_if = false;
            }
            continue;
        }
        if line.starts_with("if [ \"${") && line.contains(":-0}\" = \"1\" ]; then") {
            in_opt_in_if = true;
            continue;
        }
        if line.is_empty() || line.starts_with('#') || line.starts_with("set -") || line == "set" {
            continue;
        }
        out.push(line.to_string());
    }
    out
}

/// If `cmd` invokes a repo-local shell script as `sh <path>.sh`, returns
/// `<path>.sh`.
fn invoked_shell_script(cmd: &str) -> Option<&str> {
    let mut parts = cmd.split_whitespace();
    let first = parts.next()?;
    let second = parts.next()?;
    if first == "sh" && parts.next().is_none() && second.ends_with(".sh") {
        Some(second)
    } else {
        None
    }
}

/// Extracts non-empty trimmed `command` strings from a named array section
/// (`staticChecks` or `testRunners`) in `.codeyam/editor.json`.
fn extract_section_commands(editor_json: &Json, section: &str) -> Vec<String> {
    editor_json
        .get(section)
        .map(Json::items)
        .unwrap_or(&[])
        .iter()
        .filter_map(|entry| entry.get("command").and_then(Json::as_str))
        .map(str::trim)
        .filter(|cmd| !cmd.is_empty())
        .map(str::to_string)
        .collect()
}

/// If `cmd` invokes a repo-local shell script (`sh <path>.sh`) that exists
/// under `root`, returns its extracted executable command lines.
fn expand_script_commands(root: &Path, cmd: &str) -> Result<Vec<String>, String> {
    let Some(script_rel) = invoked_shell_script(cmd) else {
        return Ok(Vec::new());
    };
    let script_path = root.join(script_rel);
    if !script_path.is_file() {
        return Ok(Vec::new());
    }
    let body = fs::read_to_string(&script_path)
        .map_err(|e| format!("failed to read {}: {e}", script_path.display()))?;
    Ok(extract_shell_commands(&body))
}

/// Collects every command covered by `.codeyam/editor.json`'s `staticChecks`
/// and `testRunners`, expanding any `sh <script>.sh` static check (such as
/// `scripts/check-extra.sh`) into its constituent executable lines as well.
pub fn collect_gated_commands(root: &Path, editor_json: &Json) -> Result<Vec<String>, String> {
    let mut covered = Vec::new();

    for cmd in extract_section_commands(editor_json, "staticChecks") {
        let expanded = expand_script_commands(root, &cmd)?;
        covered.push(cmd);
        covered.extend(expanded);
    }
    covered.extend(extract_section_commands(editor_json, "testRunners"));

    Ok(covered)
}

/// Returns `true` when `check_all_cmd` (a line from `scripts/check-all.sh`) is
/// covered by at least one command in `gated`.
pub fn command_is_covered(check_all_cmd: &str, gated: &[String]) -> bool {
    let needle = check_all_cmd.trim();
    if gated.iter().any(|g| g == needle) {
        return true;
    }

    if needle == "cargo test --workspace" {
        return gated
            .iter()
            .any(|g| g.starts_with("cargo test --workspace"));
    }

    if let Some(target_glob) = needle.strip_prefix("node --test ") {
        let glob_trimmed = target_glob.trim();
        return gated
            .iter()
            .any(|g| g.starts_with("node --test ") && g.ends_with(glob_trimmed));
    }

    false
}

/// Reads and parses `.codeyam/editor.json` under `root`.
pub fn load_editor_json(root: &Path) -> Result<Json, String> {
    let editor_path = root.join(".codeyam/editor.json");
    let editor_src = fs::read_to_string(&editor_path)
        .map_err(|e| format!("failed to read {}: {e}", editor_path.display()))?;
    json::parse(&editor_src).map_err(|e| format!("failed to parse {}: {e}", editor_path.display()))
}

/// Returns every executable command in `scripts/check-all.sh` that is NOT
/// covered by any `staticChecks` or `testRunners` entry in
/// `.codeyam/editor.json`.
pub fn uncovered_check_all_steps(root: &Path) -> Result<Vec<String>, String> {
    let check_all_path = root.join("scripts/check-all.sh");
    let check_all_src = fs::read_to_string(&check_all_path)
        .map_err(|e| format!("failed to read {}: {e}", check_all_path.display()))?;
    let editor_json = load_editor_json(root)?;

    let gated = collect_gated_commands(root, &editor_json)?;
    let steps = extract_shell_commands(&check_all_src);

    Ok(steps
        .into_iter()
        .filter(|step| !command_is_covered(step, &gated))
        .collect())
}

/// Matches a repo-relative path against `.codeyam/editor.json` glob patterns:
/// exact paths, `prefix/**/suffix`, `**/*.ext`, `prefix/**`, and `**/filename`.
pub fn glob_matches(pattern: &str, rel_path: &str) -> bool {
    if pattern == rel_path {
        return true;
    }
    if let Some((prefix, suffix)) = pattern.split_once("/**/") {
        let in_prefix =
            rel_path.starts_with(prefix) && rel_path.as_bytes().get(prefix.len()) == Some(&b'/');
        if !in_prefix {
            return false;
        }
        if suffix == "*" || suffix == "**" {
            return true;
        }
        if let Some(ext) = suffix.strip_prefix('*') {
            return rel_path.ends_with(ext);
        }
        return rel_path.ends_with(&format!("/{suffix}"));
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

/// Extracts string elements from an array field on `entry`, or empty if absent.
pub(crate) fn json_string_array<'a>(entry: &'a Json, key: &str) -> Vec<&'a str> {
    entry
        .get(key)
        .map(|v| v.items().iter().filter_map(Json::as_str).collect())
        .unwrap_or_default()
}

/// Finds a named entry in `.codeyam/editor.json`'s `staticChecks` array,
/// returning an error if the `staticChecks` key is absent.
pub(crate) fn find_static_check<'a>(
    editor_json: &'a Json,
    name: &str,
) -> Result<Option<&'a Json>, String> {
    let checks = editor_json
        .get("staticChecks")
        .ok_or_else(|| "missing staticChecks in .codeyam/editor.json".to_string())?
        .items();
    Ok(checks
        .iter()
        .find(|e| e.get("name").and_then(Json::as_str) == Some(name)))
}

/// Verifies that `.codeyam/editor.json` has a `build-site` static check
/// invoking `sh scripts/build-site.sh` with matching `inputs` and
/// `filePatterns` covering all [`REQUIRED_BUILD_SITE_INPUTS`].
pub fn build_site_gate_ready(editor_json: &Json) -> Result<bool, String> {
    let Some(entry) = find_static_check(editor_json, "build-site")? else {
        return Ok(false);
    };

    if entry.get("command").and_then(Json::as_str) != Some("sh scripts/build-site.sh") {
        return Ok(false);
    }

    let inputs = json_string_array(entry, "inputs");
    let file_patterns = json_string_array(entry, "filePatterns");

    if inputs != file_patterns {
        return Ok(false);
    }

    Ok(REQUIRED_BUILD_SITE_INPUTS
        .iter()
        .all(|req| inputs.contains(req)))
}

/// Temporary directory removed automatically when dropped, with a unique
/// per-process counter so parallel tests never collide.
pub(crate) struct TempFixtureDir(PathBuf);

impl TempFixtureDir {
    pub(crate) fn create(prefix: &str) -> Result<Self, String> {
        let id = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("create temp dir: {e}"))?;
        Ok(Self(dir))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFixtureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes an isolated budget file, minimal `build-site.sh` bridge list, and
/// dummy WASM artifact of `actual_bytes` bytes into `dir`.
fn write_over_budget_fixture(
    dir: &Path,
    bridge_crate: &str,
    artifact_name: &str,
    budget_bytes: usize,
    actual_bytes: usize,
) -> Result<(PathBuf, PathBuf), String> {
    let budget_path = dir.join("pkg-budget.txt");
    let build_script = dir.join("build-site.sh");
    let artifact_path = dir.join(artifact_name);

    fs::write(
        &budget_path,
        format!("# reason: scratch over-budget check\n{artifact_name} {budget_bytes}\n"),
    )
    .map_err(|e| format!("write budget fixture: {e}"))?;
    fs::write(
        &build_script,
        format!("#!/usr/bin/env sh\nbridges=\"{bridge_crate}\"\n"),
    )
    .map_err(|e| format!("write build-site fixture: {e}"))?;
    fs::write(&artifact_path, vec![0u8; actual_bytes])
        .map_err(|e| format!("write wasm fixture: {e}"))?;

    Ok((budget_path, build_script))
}

/// Classifies the output of `scripts/check-budgets.sh` into allowed (`Ok(false)`),
/// refused for exceeding budget (`Ok(true)`), or an unexpected failure (`Err`).
pub(crate) fn interpret_budget_output(
    output: &Output,
    artifact_name: &str,
) -> Result<bool, String> {
    if output.status.success() {
        return Ok(false);
    }
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if combined.contains(artifact_name) && combined.contains("exceeds budget") {
        Ok(true)
    } else {
        Err(format!(
            "scripts/check-budgets.sh failed unexpectedly: {combined}"
        ))
    }
}

/// Runs the repository's real `scripts/check-budgets.sh` gate (the check
/// invoked by `scripts/build-site.sh`) against an isolated fixture where
/// `artifact_name` has `actual_bytes` bytes against a `budget_bytes` limit.
///
/// Returns `Ok(true)` when the gate refuses the artifact (non-zero exit naming
/// `artifact_name` and `"exceeds budget"`), and `Ok(false)` when it allows it.
pub fn check_over_budget_refusal(
    root: &Path,
    bridge_crate: &str,
    artifact_name: &str,
    budget_bytes: usize,
    actual_bytes: usize,
) -> Result<bool, String> {
    let script_path = root.join("scripts/check-budgets.sh");
    let script_abs = fs::canonicalize(&script_path)
        .map_err(|e| format!("resolve {}: {e}", script_path.display()))?;
    let fixture_dir = TempFixtureDir::create("repo-rules-over-budget")?;
    let (budget_path, build_script) = write_over_budget_fixture(
        fixture_dir.path(),
        bridge_crate,
        artifact_name,
        budget_bytes,
        actual_bytes,
    )?;

    let output = Command::new("sh")
        .current_dir(fixture_dir.path())
        .arg(&script_abs)
        .arg(&budget_path)
        .arg(fixture_dir.path())
        .arg(&build_script)
        .output()
        .map_err(|e| format!("run scripts/check-budgets.sh: {e}"))?;

    interpret_budget_output(&output, artifact_name)
}

#[cfg(test)]
#[path = "static_checks_tests.rs"]
mod tests;
