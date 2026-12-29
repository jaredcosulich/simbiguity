//! Verifies that every step CI runs in `scripts/check-all.sh` is covered by
//! `.codeyam/editor.json` (`staticChecks` + `testRunners`) and that the
//! configured `build-site` budget gate refuses an over-budget WASM build
//! before commit.

use std::fs;
use std::path::Path;

use crate::json::{self, Json};
pub(crate) use crate::shell_script::invoked_shell_script;
pub use crate::shell_script::{extract_shell_commands, extract_stage_commands};
pub use crate::static_checks_budget::check_over_budget_refusal;
pub(crate) use crate::static_checks_budget::{interpret_budget_output, TempFixtureDir};

/// Required `inputs`/`filePatterns` entries on the `build-site` static check so
/// any Rust, script, or budget edit runs the WASM/bench/realism budget gate.
pub const REQUIRED_BUILD_SITE_INPUTS: &[&str] = &[
    "**/*.rs",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "scripts/build-site.sh",
    "scripts/build-site-mt.sh",
    "scripts/build-site-cache.py",
    "scripts/check-budgets.sh",
    "scripts/check-budget-allowances.sh",
    "scripts/check-release-baseline.awk",
    "site/pkg-budget/**",
    "site/pkg-baseline.txt",
    "site/bench-budget.txt",
    "site/realism-floor.txt",
];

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

/// Expands partitioned `node --test` runners (whose `command` omits the glob so
/// `testPartitions[].runnerArgs` supply per-partition files) into synthetic
/// `<command> "<glob>"` coverage entries derived from each runner's
/// `testFilePatterns`, provided at least one partition references the runner
/// with non-empty `runnerArgs`.
fn expand_partitioned_node_runners(editor_json: &Json) -> Vec<String> {
    let partitions = editor_json
        .get("testPartitions")
        .map(Json::items)
        .unwrap_or(&[]);
    let runners = editor_json
        .get("testRunners")
        .map(Json::items)
        .unwrap_or(&[]);

    let mut expanded = Vec::new();
    for runner in runners {
        let Some(name) = runner.get("name").and_then(Json::as_str) else {
            continue;
        };
        let Some(cmd) = runner
            .get("command")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|cmd| cmd.starts_with("node --test "))
        else {
            continue;
        };
        let has_partition_args = partitions.iter().any(|part| {
            part.get("runner").and_then(Json::as_str) == Some(name)
                && !json_string_array(part, "runnerArgs").is_empty()
        });
        if !has_partition_args {
            continue;
        }
        for pat in json_string_array(runner, "testFilePatterns") {
            expanded.push(format!("{cmd} \"{pat}\""));
        }
    }
    expanded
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
    covered.extend(expand_partitioned_node_runners(editor_json));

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
/// exact paths, `**/dir/**`, `prefix/**/suffix`, `**/*.ext`, `prefix/**`, and
/// `**/filename`.
pub fn glob_matches(pattern: &str, rel_path: &str) -> bool {
    if pattern == rel_path {
        return true;
    }
    if let Some(middle) = pattern
        .strip_prefix("**/")
        .and_then(|s| s.strip_suffix("/**"))
    {
        return !middle.is_empty()
            && (rel_path.starts_with(&format!("{middle}/"))
                || rel_path.contains(&format!("/{middle}/")));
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

/// Returns `true` when `.codeyam/editor.json`'s `testRunners` contains a
/// runner whose `command` satisfies `cmd_covers` and whose
/// `sourceFilePatterns` and `testFilePatterns` both match `sample_file`.
pub(crate) fn editor_runner_matches<F>(
    editor_json: &Json,
    sample_file: &str,
    mut cmd_covers: F,
) -> Result<bool, String>
where
    F: FnMut(&str) -> Result<bool, String>,
{
    let runners = editor_json
        .get("testRunners")
        .map(Json::items)
        .unwrap_or(&[]);

    for runner in runners {
        let Some(cmd) = runner.get("command").and_then(Json::as_str) else {
            continue;
        };
        if !cmd_covers(cmd)? {
            continue;
        }
        let matches_field = |field: &str| {
            json_string_array(runner, field)
                .into_iter()
                .any(|pat| glob_matches(pat, sample_file))
        };
        if matches_field("sourceFilePatterns") && matches_field("testFilePatterns") {
            return Ok(true);
        }
    }

    Ok(false)
}

#[cfg(test)]
#[path = "static_checks_tests.rs"]
mod tests;
