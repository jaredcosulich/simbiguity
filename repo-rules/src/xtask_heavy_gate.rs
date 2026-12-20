//! CI, `scripts/check-all.sh`, and `.codeyam/editor.json` gate verification
//! for `#[ignore = "xtask_perf"]` and `#[ignore = "xtask_browser"]` tests.
//!
//! Heavy `xtask` benchmark, walk-path timing, CPU realism, and live Chromium
//! tests are separated out of the default `xtask` partition behind explicit
//! ignore reasons so `cargo test -p xtask` stays sub-minute while every split
//! test remains enforced in `.github/workflows/ci.yml`, `scripts/check-all.sh`,
//! and `.codeyam/editor.json`'s `testRunners`.

use std::path::Path;

use crate::ci_workflow::parse_ci_workflow;
use crate::ignored_test_gate::{
    any_command_covers_ignored_test, any_command_covers_ignored_test_serially,
    command_covers_ignored_test, command_covers_ignored_test_serially, load_workspace_gate_sources,
    scan_ignored_tests_in_source, scan_workspace_ignored_tests, ScannedIgnoredTest,
};
use crate::json::Json;
use crate::realtime_budget_gate::crate_name_for_source_path;
use crate::reference_convergence_gate::REFERENCE_CONVERGENCE_REASON;
use crate::shell_script::{extract_stage_commands, steps_after_workspace_test};
use crate::static_checks;

/// Ignore reason marking heavy CPU/release-benchmark/realism tests in `xtask`.
pub const XTASK_PERF_REASON: &str = "xtask_perf";

/// Ignore reason marking live headless-Chromium browser/GPU tests in `xtask`.
pub const XTASK_BROWSER_REASON: &str = "xtask_browser";

/// One `#[ignore = "xtask_perf"]` or `#[ignore = "xtask_browser"]` test
/// discovered by scanning Rust source files under `crates/` and `xtask/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedXtaskHeavyTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// Ignore reason (`"xtask_perf"` or `"xtask_browser"`).
    pub reason: String,
}

/// Scans one Rust source file's text and returns every `#[test]` function
/// carrying `#[ignore = "xtask_perf"]` or `#[ignore = "xtask_browser"]`.
pub fn scan_xtask_heavy_tests_in_source(file: &str, text: &str) -> Vec<ScannedXtaskHeavyTest> {
    scan_ignored_tests_in_source(file, text, &[XTASK_PERF_REASON, XTASK_BROWSER_REASON])
        .into_iter()
        .map(|t| ScannedXtaskHeavyTest {
            file: t.file,
            test: t.test,
            reason: t.reason,
        })
        .collect()
}

/// Scans every Rust source file under `crates/` and `xtask/` for
/// `#[ignore = "xtask_perf"]` and `#[ignore = "xtask_browser"]` tests.
pub fn scan_workspace_xtask_heavy_tests(root: &Path) -> Result<Vec<ScannedXtaskHeavyTest>, String> {
    Ok(
        scan_workspace_ignored_tests(root, &[XTASK_PERF_REASON, XTASK_BROWSER_REASON])?
            .into_iter()
            .map(|t| ScannedXtaskHeavyTest {
                file: t.file,
                test: t.test,
                reason: t.reason,
            })
            .collect(),
    )
}

fn ci_job_commands(ci_yaml: &str, job_id: &str) -> Vec<String> {
    parse_ci_workflow(ci_yaml)
        .jobs
        .into_iter()
        .find(|job| job.id == job_id)
        .map(|job| job.run_commands)
        .unwrap_or_default()
}

struct GateCommands {
    ci_rust_tests: Vec<String>,
    ci_browser: Vec<String>,
    check_all_after_parallel: Vec<String>,
    check_all_rust_tests: Vec<String>,
    check_all_all: Vec<String>,
    check_all_browser: Vec<String>,
}

impl GateCommands {
    fn from_sources(ci_yaml: &str, check_all_src: &str) -> Self {
        Self {
            ci_rust_tests: ci_job_commands(ci_yaml, "rust-tests"),
            ci_browser: ci_job_commands(ci_yaml, "browser"),
            check_all_after_parallel: steps_after_workspace_test(check_all_src).unwrap_or_default(),
            check_all_rust_tests: extract_stage_commands(check_all_src, Some("rust-tests")),
            check_all_all: extract_stage_commands(check_all_src, None),
            check_all_browser: extract_stage_commands(check_all_src, Some("browser")),
        }
    }
}

fn missing_gates_for_perf_test(
    root: &Path,
    crate_name: &str,
    test: &ScannedXtaskHeavyTest,
    gates: &GateCommands,
    editor_json: &Json,
) -> Result<Vec<&'static str>, String> {
    let mut missing = Vec::new();
    if !any_command_covers_ignored_test(root, &gates.ci_rust_tests, crate_name, &test.test)? {
        missing.push(".github/workflows/ci.yml (rust-tests)");
    }
    let in_all = any_command_covers_ignored_test(
        root,
        &gates.check_all_after_parallel,
        crate_name,
        &test.test,
    )?;
    let in_stage =
        any_command_covers_ignored_test(root, &gates.check_all_rust_tests, crate_name, &test.test)?;
    if !(in_all && in_stage) {
        missing.push("scripts/check-all.sh (rust-tests/all)");
    }
    let editor_covered = static_checks::editor_runner_matches(editor_json, &test.file, |cmd| {
        command_covers_ignored_test(root, cmd, crate_name, &test.test)
    })?;
    if !editor_covered {
        missing.push(".codeyam/editor.json testRunners");
    }
    Ok(missing)
}

fn missing_gates_for_browser_test(
    root: &Path,
    crate_name: &str,
    test: &ScannedXtaskHeavyTest,
    gates: &GateCommands,
    editor_json: &Json,
) -> Result<Vec<&'static str>, String> {
    let mut missing = Vec::new();
    if !any_command_covers_ignored_test_serially(root, &gates.ci_browser, crate_name, &test.test)? {
        missing.push(".github/workflows/ci.yml (browser, serial)");
    }
    let in_all = any_command_covers_ignored_test_serially(
        root,
        &gates.check_all_all,
        crate_name,
        &test.test,
    )?;
    let in_stage = any_command_covers_ignored_test_serially(
        root,
        &gates.check_all_browser,
        crate_name,
        &test.test,
    )?;
    if !(in_all && in_stage) {
        missing.push("scripts/check-all.sh (browser/all, serial)");
    }
    let editor_covered = static_checks::editor_runner_matches(editor_json, &test.file, |cmd| {
        command_covers_ignored_test_serially(root, cmd, crate_name, &test.test)
    })?;
    if !editor_covered {
        missing.push(".codeyam/editor.json testRunners (serial)");
    }
    Ok(missing)
}

/// Returns a human-readable list of every `#[ignore = "xtask_perf"]` or
/// `#[ignore = "xtask_browser"]` test in `scanned` that is NOT covered by its
/// designated CI job (`rust-tests` or serial `browser`), `scripts/check-all.sh`
/// stages, and `.codeyam/editor.json` `testRunners`.
pub fn find_uncovered_xtask_heavy_tests(
    root: &Path,
    scanned: &[ScannedXtaskHeavyTest],
    ci_yaml: &str,
    check_all_src: &str,
    editor_json: &Json,
) -> Result<Vec<String>, String> {
    let gates = GateCommands::from_sources(ci_yaml, check_all_src);
    let mut uncovered = Vec::new();

    for test in scanned {
        let crate_name = crate_name_for_source_path(root, &test.file)?;
        let missing_gates = if test.reason == XTASK_BROWSER_REASON {
            missing_gates_for_browser_test(root, &crate_name, test, &gates, editor_json)?
        } else {
            missing_gates_for_perf_test(root, &crate_name, test, &gates, editor_json)?
        };
        if !missing_gates.is_empty() {
            uncovered.push(format!(
                "{} :: {} ({}, crate `{crate_name}`) missing runner in: {}",
                test.file,
                test.test,
                test.reason,
                missing_gates.join(", ")
            ));
        }
    }

    Ok(uncovered)
}

/// Returns a human-readable list of every non-perf ignored test (such as
/// `xtask_browser` or `reference_convergence`) that is accidentally matched by
/// CI's `rust-tests` job (for example, because `scripts/check-xtask-perf.sh`
/// forgot a `--skip` entry).
pub fn find_perf_runner_leaks(
    root: &Path,
    ci_yaml: &str,
    non_perf_tests: &[ScannedIgnoredTest],
) -> Result<Vec<String>, String> {
    let ci_rust_cmds = ci_job_commands(ci_yaml, "rust-tests");
    let mut leaks = Vec::new();
    for test in non_perf_tests {
        let crate_name = crate_name_for_source_path(root, &test.file)?;
        if any_command_covers_ignored_test(root, &ci_rust_cmds, &crate_name, &test.test)? {
            leaks.push(format!(
                "{} :: {} ({}, crate `{crate_name}`) leaks into CI rust-tests job (missing --skip in check-xtask-perf.sh)",
                test.file, test.test, test.reason
            ));
        }
    }
    Ok(leaks)
}

/// Loads `.github/workflows/ci.yml`, `scripts/check-all.sh`, and
/// `.codeyam/editor.json` under `root`, scans the workspace for
/// `#[ignore = "xtask_perf"]` and `#[ignore = "xtask_browser"]` tests, checks
/// both gate coverage and `rust-tests` leak isolation, and returns
/// `(heavy_test_count, issue_descriptions)`.
pub fn audit_workspace_xtask_heavy_gates(root: &Path) -> Result<(usize, Vec<String>), String> {
    let scanned = scan_workspace_xtask_heavy_tests(root)?;
    let (ci_yaml, check_all_src, editor_json) = load_workspace_gate_sources(root)?;
    let mut issues =
        find_uncovered_xtask_heavy_tests(root, &scanned, &ci_yaml, &check_all_src, &editor_json)?;
    let non_perf =
        scan_workspace_ignored_tests(root, &[XTASK_BROWSER_REASON, REFERENCE_CONVERGENCE_REASON])?;
    issues.extend(find_perf_runner_leaks(root, &ci_yaml, &non_perf)?);
    Ok((scanned.len(), issues))
}

#[cfg(test)]
#[path = "xtask_heavy_gate_tests.rs"]
mod tests;
