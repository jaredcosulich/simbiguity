//! Dynamic crate discovery and CI/editor gate verification for serial
//! `#[ignore = "realtime_budget"]` and `#[ignore = "same_run_ratio"]` timing
//! tests.
//!
//! Discovers owning Cargo packages from [`crate::timing_budget::scan_workspace_timing_tests`]
//! and checks that `.github/workflows/ci.yml`, `scripts/check-all.sh`, and
//! `.codeyam/editor.json` run every discovered crate serially (`--ignored --test-threads=1`).

use std::path::Path;

pub use crate::ci_workflow::extract_ci_run_commands;
use crate::ignored_test_gate::load_workspace_gate_sources;
use crate::json::Json;
pub(crate) use crate::realtime_budget_crates::read_text;
pub use crate::realtime_budget_crates::{
    crate_name_for_source_path, format_cargo_package_flags, format_crate_output,
    package_name_from_manifest, realtime_budget_crates, realtime_budget_crates_from_scanned,
    REALTIME_CRATES_BIN,
};
use crate::shell_script::{command_or_script_matches, steps_after_workspace_test};
#[cfg(test)]
pub(crate) use crate::shell_script::{
    invoked_repo_script, invoked_repo_script_with_arg, strip_exec_prefix,
};
use crate::static_checks;
use crate::timing_budget::{scan_workspace_timing_tests, ScannedTimingTest};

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

/// Returns `true` when `cmd` (or a repo-local shell script it invokes, up to
/// depth 3) runs `crate_name`'s ignored tests serially (`--ignored` and
/// `--test-threads=1`).
pub fn command_covers_realtime_crate(
    root: &Path,
    cmd: &str,
    crate_name: &str,
) -> Result<bool, String> {
    let empty_vars = Vec::new();
    command_or_script_matches(
        root,
        cmd,
        0,
        &empty_vars,
        &dynamic_crate_vars,
        &|line, dyn_vars| {
            command_runs_ignored_serially(line)
                && cargo_test_targets_crate(line, crate_name, dyn_vars)
        },
    )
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
    let Some(after) = steps_after_workspace_test(check_all_src) else {
        return Ok(false);
    };
    any_command_covers_realtime_crate(root, &after, crate_name)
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
    static_checks::editor_runner_matches(editor_json, sample_file, |cmd| {
        command_covers_realtime_crate(root, cmd, crate_name)
    })
}

/// Finds the `command` string for the first `testRunners` entry matching `runner_name`.
fn runner_command_by_name<'a>(runners: &'a [Json], runner_name: &str) -> Option<&'a str> {
    runners.iter().find_map(|runner| {
        (runner.get("name").and_then(Json::as_str) == Some(runner_name))
            .then(|| runner.get("command").and_then(Json::as_str))
            .flatten()
    })
}

/// Returns `true` when `partition` matches `sample_file` in both
/// `sourceFilePatterns` and `testFilePatterns` and does not match
/// `excludePatterns`.
fn partition_matches_file(partition: &Json, sample_file: &str) -> bool {
    let matches_field = |field: &str| {
        static_checks::json_string_array(partition, field)
            .into_iter()
            .any(|pat| static_checks::glob_matches(pat, sample_file))
    };
    matches_field("sourceFilePatterns")
        && matches_field("testFilePatterns")
        && !matches_field("excludePatterns")
}

/// Returns `true` when `.codeyam/editor.json`'s `testPartitions` contains a
/// partition whose referenced `testRunners` entry runs `crate_name`'s ignored
/// tests serially and whose `sourceFilePatterns` and `testFilePatterns` both
/// match `sample_file` (without `excludePatterns` excluding it).
pub fn editor_partition_covers_realtime_test(
    root: &Path,
    editor_json: &Json,
    crate_name: &str,
    sample_file: &str,
) -> Result<bool, String> {
    let runners = editor_json
        .get("testRunners")
        .map(Json::items)
        .unwrap_or(&[]);
    let partitions = editor_json
        .get("testPartitions")
        .map(Json::items)
        .unwrap_or(&[]);

    for partition in partitions {
        let Some(runner_name) = partition.get("runner").and_then(Json::as_str) else {
            continue;
        };
        let Some(runner_cmd) = runner_command_by_name(runners, runner_name) else {
            continue;
        };
        if !command_covers_realtime_crate(root, runner_cmd, crate_name)? {
            continue;
        }
        if partition_matches_file(partition, sample_file) {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Returns a human-readable list of every `#[ignore = "realtime_budget"]` or
/// `#[ignore = "same_run_ratio"]` test in `scanned` that is NOT covered
/// serially by all four gates: `.github/workflows/ci.yml`,
/// `scripts/check-all.sh` (after parallel tests), `.codeyam/editor.json`
/// `testRunners`, and `.codeyam/editor.json` `testPartitions`.
pub fn find_uncovered_realtime_budget_tests(
    root: &Path,
    scanned: &[ScannedTimingTest],
    ci_yaml: &str,
    check_all_src: &str,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let mut uncovered = Vec::new();

    for test in scanned.iter().filter(|t| t.runs_in_serial_budget_runner()) {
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
        if !editor_partition_covers_realtime_test(root, editor_json, &crate_name, &test.file)? {
            missing_gates.push(".codeyam/editor.json testPartitions");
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
/// `#[ignore = "realtime_budget"]` and `#[ignore = "same_run_ratio"]` tests,
/// and returns `(serial_timing_test_count, uncovered_descriptions)`.
pub fn audit_workspace_realtime_budget_gates(root: &Path) -> Result<(usize, Vec<String>), String> {
    let scanned = scan_workspace_timing_tests(root)?;
    let realtime_count = scanned
        .iter()
        .filter(|t| t.runs_in_serial_budget_runner())
        .count();
    let (ci_yaml, check_all_src, editor_json) = load_workspace_gate_sources(root)?;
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

#[cfg(test)]
#[path = "realtime_budget_gate_editor_tests.rs"]
mod editor_tests;
