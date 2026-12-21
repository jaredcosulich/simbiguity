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

use crate::ci_workflow::extract_ci_run_commands;
use crate::ignored_test_gate::{
    any_command_covers_ignored_test, command_covers_ignored_test, load_workspace_gate_sources,
    scan_ignored_tests_in_source, scan_workspace_ignored_tests,
};
pub use crate::ignored_test_gate::{cargo_test_filter_matches_test, command_runs_ignored};
use crate::json::Json;
use crate::realtime_budget_gate::crate_name_for_source_path;
use crate::shell_script::steps_after_workspace_test;
use crate::static_checks;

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
    scan_ignored_tests_in_source(file, text, &[REFERENCE_CONVERGENCE_REASON])
        .into_iter()
        .map(|t| ScannedConvergenceTest {
            file: t.file,
            test: t.test,
        })
        .collect()
}

/// Scans every Rust source file under `crates/` and `xtask/` for
/// `#[ignore = "reference_convergence"]` tests.
pub fn scan_workspace_convergence_tests(
    root: &Path,
) -> Result<Vec<ScannedConvergenceTest>, String> {
    Ok(
        scan_workspace_ignored_tests(root, &[REFERENCE_CONVERGENCE_REASON])?
            .into_iter()
            .map(|t| ScannedConvergenceTest {
                file: t.file,
                test: t.test,
            })
            .collect(),
    )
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
    command_covers_ignored_test(root, cmd, crate_name, test_name)
}

/// Returns `true` when `.github/workflows/ci.yml` has at least one `run:` step
/// that executes `crate_name`'s `test_name` under `-- --ignored`.
pub fn ci_covers_convergence_test(
    root: &Path,
    ci_yaml: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    any_command_covers_ignored_test(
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
    let Some(after) = steps_after_workspace_test(check_all_src) else {
        return Ok(false);
    };
    any_command_covers_ignored_test(root, &after, crate_name, test_name)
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
    static_checks::editor_runner_matches(editor_json, sample_file, |cmd| {
        command_covers_convergence_test(root, cmd, crate_name, test_name)
    })
}

fn missing_gates_for_convergence_test(
    root: &Path,
    crate_name: &str,
    test: &ScannedConvergenceTest,
    ci_yaml: &str,
    check_all_src: &str,
    editor_json: &Json,
) -> Result<Vec<&'static str>, String> {
    let mut missing = Vec::new();
    if !ci_covers_convergence_test(root, ci_yaml, crate_name, &test.test)? {
        missing.push(".github/workflows/ci.yml");
    }
    if !check_all_runs_convergence_after_parallel(root, check_all_src, crate_name, &test.test)? {
        missing.push("scripts/check-all.sh");
    }
    if !editor_runner_covers_convergence_test(
        root,
        editor_json,
        crate_name,
        &test.file,
        &test.test,
    )? {
        missing.push(".codeyam/editor.json testRunners");
    }
    Ok(missing)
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
        let missing_gates = missing_gates_for_convergence_test(
            root,
            &crate_name,
            test,
            ci_yaml,
            check_all_src,
            editor_json,
        )?;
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
    let (ci_yaml, check_all_src, editor_json) = load_workspace_gate_sources(root)?;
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
