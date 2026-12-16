//! CI, `scripts/check-all.sh`, and `.codeyam/editor.json` gate verification
//! for `#[ignore = "reference_convergence"]` path-traced reference tests.
//!
//! Expensive Monte Carlo convergence renders are separated out of the default
//! parallel `cargo test --workspace` suite behind
//! `#[ignore = "reference_convergence"]`. This module scans `crates/` and
//! `xtask/` for those tests and verifies that `.github/workflows/ci.yml`,
//! `scripts/check-all.sh` (after `cargo test --workspace`), and
//! `.codeyam/editor.json`'s `testRunners` all invoke `cargo test` with
//! `--ignored`, target the owning crate, and use a test-name filter that
//! actually matches every discovered test name.

use std::path::Path;

use crate::json::Json;
use crate::realtime_budget_gate::{
    cargo_test_targets_crate, crate_name_for_source_path, extract_ci_run_commands,
    invoked_repo_script, read_text, strip_exec_prefix,
};
use crate::static_checks;
use crate::timing_budget::{collect_workspace_rs_sources, for_each_test_fn};

/// Ignore reason marking path-traced reference convergence tests that run in
/// their own CI and editor group.
pub const REFERENCE_CONVERGENCE_REASON: &str = "reference_convergence";

/// One `#[ignore = "reference_convergence"]` test discovered by scanning Rust
/// source files under `crates/` and `xtask/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedConvergenceTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
}

/// Scans one Rust source file's text and returns every `#[test]` function
/// carrying `#[ignore = "reference_convergence"]`.
pub fn scan_convergence_tests_in_source(file: &str, text: &str) -> Vec<ScannedConvergenceTest> {
    let mut out = Vec::new();
    for_each_test_fn(text, |attrs, name, _body| {
        let is_convergence = attrs
            .iter()
            .any(|a| a.contains("ignore") && a.contains(REFERENCE_CONVERGENCE_REASON));
        if is_convergence {
            out.push(ScannedConvergenceTest {
                file: file.to_string(),
                test: name,
            });
        }
    });
    out
}

/// Scans every Rust source file under `crates/` and `xtask/` for
/// `#[ignore = "reference_convergence"]` tests.
pub fn scan_workspace_convergence_tests(
    root: &Path,
) -> Result<Vec<ScannedConvergenceTest>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_convergence_tests_in_source(&rel, &text));
    }
    Ok(out)
}

/// Returns `true` when `cmd` invokes `cargo test` and forwards `--ignored` to
/// the test harness after `--`.
pub fn command_runs_ignored(cmd: &str) -> bool {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let Some(cargo_idx) = tokens.iter().position(|t| *t == "cargo") else {
        return false;
    };
    if tokens.get(cargo_idx + 1) != Some(&"test") {
        return false;
    }
    let Some(sep_idx) = tokens[cargo_idx + 2..].iter().position(|t| *t == "--") else {
        return false;
    };
    let harness_args = &tokens[cargo_idx + 2 + sep_idx + 1..];
    harness_args.contains(&"--ignored")
}

fn is_shell_arg_passthrough(token: &str) -> bool {
    matches!(token, "\"$@\"" | "$@" | "\"$*\"" | "$*")
}

fn strip_quotes(token: &str) -> &str {
    if token.len() >= 2
        && ((token.starts_with('"') && token.ends_with('"'))
            || (token.starts_with('\'') && token.ends_with('\'')))
    {
        &token[1..token.len() - 1]
    } else {
        token
    }
}

/// Returns `true` when the libtest positional filters after `--` in `cmd`
/// allow `test_name` to run (either no static positional filter is present, or
/// at least one filter matches `test_name` — respecting `--exact`).
pub fn cargo_test_filter_matches_test(cmd: &str, test_name: &str) -> bool {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let Some(sep_idx) = tokens.iter().position(|t| *t == "--") else {
        return false;
    };
    let harness_args = &tokens[sep_idx + 1..];
    let has_exact = harness_args.contains(&"--exact");

    let mut filters = Vec::new();
    let mut i = 0;
    while i < harness_args.len() {
        let tok = harness_args[i];
        if matches!(
            tok,
            "--test-threads" | "--format" | "--color" | "--logfile" | "--skip"
        ) {
            i += 2;
            continue;
        }
        if tok.starts_with('-') || is_shell_arg_passthrough(tok) {
            i += 1;
            continue;
        }
        let unquoted = strip_quotes(tok);
        if !unquoted.is_empty() {
            filters.push(unquoted);
        }
        i += 1;
    }

    if filters.is_empty() {
        return true;
    }
    filters.iter().any(|filter| {
        if has_exact {
            test_name == *filter
        } else {
            test_name.contains(filter)
        }
    })
}

fn script_covers_convergence_test(
    root: &Path,
    script_rel: &str,
    crate_name: &str,
    test_name: &str,
    depth: usize,
) -> Result<bool, String> {
    let script_path = root.join(script_rel);
    if !script_path.is_file() {
        return Ok(false);
    }
    let body = read_text(&script_path)?;
    let commands = static_checks::extract_shell_commands(&body);
    for line in &commands {
        let trimmed = strip_exec_prefix(line);
        if command_runs_ignored(trimmed)
            && cargo_test_targets_crate(trimmed, crate_name, &[])
            && cargo_test_filter_matches_test(trimmed, test_name)
        {
            return Ok(true);
        }
        if invoked_repo_script(trimmed).is_some()
            && command_covers_convergence_test_depth(
                root,
                trimmed,
                crate_name,
                test_name,
                depth + 1,
            )?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns `true` when `cmd` (or a repo-local shell script it invokes, up to
/// depth 3) runs `crate_name`'s `test_name` with `cargo test -- --ignored`
/// and a matching test-name filter.
pub fn command_covers_convergence_test(
    root: &Path,
    cmd: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    command_covers_convergence_test_depth(root, cmd, crate_name, test_name, 0)
}

fn command_covers_convergence_test_depth(
    root: &Path,
    cmd: &str,
    crate_name: &str,
    test_name: &str,
    depth: usize,
) -> Result<bool, String> {
    if depth > 3 {
        return Ok(false);
    }
    let stripped = strip_exec_prefix(cmd);
    if command_runs_ignored(stripped)
        && cargo_test_targets_crate(stripped, crate_name, &[])
        && cargo_test_filter_matches_test(stripped, test_name)
    {
        return Ok(true);
    }
    let Some(script_rel) = invoked_repo_script(stripped) else {
        return Ok(false);
    };
    script_covers_convergence_test(root, script_rel, crate_name, test_name, depth)
}

fn any_command_covers_convergence_test(
    root: &Path,
    commands: &[String],
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    for cmd in commands {
        if command_covers_convergence_test(root, cmd, crate_name, test_name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns `true` when `.github/workflows/ci.yml` has at least one `run:` step
/// that executes `crate_name`'s `test_name` under `-- --ignored`.
pub fn ci_covers_convergence_test(
    root: &Path,
    ci_yaml: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    any_command_covers_convergence_test(
        root,
        &extract_ci_run_commands(ci_yaml),
        crate_name,
        test_name,
    )
}

/// Returns `true` when `scripts/check-all.sh` runs `cargo test --workspace`
/// and then runs an ignored-test step covering `crate_name`'s `test_name`
/// afterwards.
pub fn check_all_runs_convergence_after_parallel(
    root: &Path,
    check_all_src: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    let steps = static_checks::extract_shell_commands(check_all_src);
    let Some(idx) = steps.iter().position(|s| s == "cargo test --workspace") else {
        return Ok(false);
    };
    any_command_covers_convergence_test(root, &steps[idx + 1..], crate_name, test_name)
}

/// Returns `true` when `.codeyam/editor.json`'s `testRunners` contains a
/// runner that both executes `crate_name`'s `test_name` under `-- --ignored`
/// and matches `sample_file` in both `sourceFilePatterns` and
/// `testFilePatterns`.
pub fn editor_runner_covers_convergence_test(
    root: &Path,
    editor_json: &Json,
    crate_name: &str,
    sample_file: &str,
    test_name: &str,
) -> Result<bool, String> {
    let runners = editor_json
        .get("testRunners")
        .map(Json::items)
        .unwrap_or(&[]);

    for runner in runners {
        let Some(cmd) = runner.get("command").and_then(Json::as_str) else {
            continue;
        };
        if !command_covers_convergence_test(root, cmd, crate_name, test_name)? {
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

/// Returns a human-readable list of every `#[ignore = "reference_convergence"]`
/// test in `scanned` that is NOT covered by all three gates:
/// `.github/workflows/ci.yml`, `scripts/check-all.sh` (after parallel tests),
/// and `.codeyam/editor.json` `testRunners`.
pub fn find_uncovered_reference_convergence_tests(
    root: &Path,
    scanned: &[ScannedConvergenceTest],
    ci_yaml: &str,
    check_all_src: &str,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let mut uncovered = Vec::new();

    for test in scanned {
        let crate_name = crate_name_for_source_path(root, &test.file)?;
        let mut missing_gates = Vec::new();
        if !ci_covers_convergence_test(root, ci_yaml, &crate_name, &test.test)? {
            missing_gates.push(".github/workflows/ci.yml");
        }
        if !check_all_runs_convergence_after_parallel(root, check_all_src, &crate_name, &test.test)?
        {
            missing_gates.push("scripts/check-all.sh");
        }
        if !editor_runner_covers_convergence_test(
            root,
            editor_json,
            &crate_name,
            &test.file,
            &test.test,
        )? {
            missing_gates.push(".codeyam/editor.json testRunners");
        }
        if !missing_gates.is_empty() {
            uncovered.push(format!(
                "{} :: {} (crate `{crate_name}`) missing convergence runner in: {}",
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
/// `#[ignore = "reference_convergence"]` tests, and returns
/// `(convergence_test_count, uncovered_descriptions)`.
pub fn audit_workspace_reference_convergence_gates(
    root: &Path,
) -> Result<(usize, Vec<String>), String> {
    let scanned = scan_workspace_convergence_tests(root)?;
    let ci_yaml = read_text(&root.join(".github/workflows/ci.yml"))?;
    let check_all_src = read_text(&root.join("scripts/check-all.sh"))?;
    let editor_json = static_checks::load_editor_json(root)?;
    let uncovered = find_uncovered_reference_convergence_tests(
        root,
        &scanned,
        &ci_yaml,
        &check_all_src,
        &editor_json,
    )?;
    Ok((scanned.len(), uncovered))
}

#[cfg(test)]
#[path = "reference_convergence_gate_tests.rs"]
mod tests;
