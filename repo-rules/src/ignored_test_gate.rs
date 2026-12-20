//! Shared source scanning, libtest filter evaluation, and shell/CI command
//! matching for `#[ignore = "..."]` test suites.
//!
//! Used by [`crate::reference_convergence_gate`], [`crate::xtask_heavy_gate`],
//! and [`crate::realtime_budget_gate`] so ignored test suites share one parser
//! for `--ignored`, `--skip`, positional filters, serial `--test-threads=1`
//! execution, and workspace gate file loading.

use std::path::Path;

use crate::json::Json;
use crate::realtime_budget_gate::{
    cargo_test_targets_crate, command_runs_ignored_serially, read_text,
};
use crate::shell_script::command_or_script_matches;
use crate::static_checks;
use crate::timing_budget::{collect_workspace_rs_sources, for_each_test_fn};

/// One `#[ignore = "<reason>"]` test discovered by scanning Rust source files
/// under `crates/` and `xtask/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedIgnoredTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// Matched ignore reason literal (e.g. `"xtask_perf"` or `"reference_convergence"`).
    pub reason: String,
}

/// Scans one Rust source file's text and returns every `#[test]` function
/// carrying `#[ignore = "<reason>"]` for any reason in `reasons`.
pub fn scan_ignored_tests_in_source(
    file: &str,
    text: &str,
    reasons: &[&str],
) -> Vec<ScannedIgnoredTest> {
    let mut out = Vec::new();
    for_each_test_fn(text, |attrs, name, _body| {
        for &reason in reasons {
            if attrs
                .iter()
                .any(|a| a.contains("ignore") && a.contains(reason))
            {
                out.push(ScannedIgnoredTest {
                    file: file.to_string(),
                    test: name.clone(),
                    reason: reason.to_string(),
                });
                break;
            }
        }
    });
    out
}

/// Scans every Rust source file under `crates/` and `xtask/` for `#[test]`
/// functions carrying any ignore reason in `reasons`.
pub fn scan_workspace_ignored_tests(
    root: &Path,
    reasons: &[&str],
) -> Result<Vec<ScannedIgnoredTest>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_ignored_tests_in_source(&rel, &text, reasons));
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

fn extract_libtest_filters_and_skips<'a>(
    harness_args: &'a [&'a str],
) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let mut i = 0;
    while i < harness_args.len() {
        let tok = harness_args[i];
        if tok == "--skip" {
            if let Some(next) = harness_args.get(i + 1) {
                let unquoted = strip_quotes(next);
                if !unquoted.is_empty() {
                    skips.push(unquoted);
                }
            }
            i += 2;
            continue;
        }
        if let Some(val) = tok.strip_prefix("--skip=") {
            let unquoted = strip_quotes(val);
            if !unquoted.is_empty() {
                skips.push(unquoted);
            }
            i += 1;
            continue;
        }
        if matches!(tok, "--test-threads" | "--format" | "--color" | "--logfile") {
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
    (filters, skips)
}

/// Returns `true` when the libtest positional filters and `--skip` rules after
/// `--` in `cmd` allow `test_name` to run (not excluded by any `--skip`
/// pattern, and either no static positional filter is present or at least one
/// filter matches `test_name` — respecting `--exact`).
pub fn cargo_test_filter_matches_test(cmd: &str, test_name: &str) -> bool {
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let Some(sep_idx) = tokens.iter().position(|t| *t == "--") else {
        return false;
    };
    let harness_args = &tokens[sep_idx + 1..];
    let has_exact = harness_args.contains(&"--exact");
    let (filters, skips) = extract_libtest_filters_and_skips(harness_args);

    let matches_pat = |pat: &&str| {
        if has_exact {
            test_name == *pat
        } else {
            test_name.contains(pat)
        }
    };
    if skips.iter().any(matches_pat) {
        return false;
    }
    if filters.is_empty() {
        return true;
    }
    filters.iter().any(matches_pat)
}

/// Returns `true` when `cmd` (or a repo-local shell script it invokes, up to
/// depth 3) runs `crate_name`'s `test_name` with `cargo test -- --ignored`
/// and a matching libtest filter/skip configuration.
pub fn command_covers_ignored_test(
    root: &Path,
    cmd: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    command_or_script_matches(root, cmd, 0, &(), &|_| (), &|line, ()| {
        command_runs_ignored(line)
            && cargo_test_targets_crate(line, crate_name, &[])
            && cargo_test_filter_matches_test(line, test_name)
    })
}

/// Returns `true` when `cmd` (or a repo-local shell script it invokes, up to
/// depth 3) runs `crate_name`'s `test_name` serially (`-- --ignored` and
/// `--test-threads=1` / `--test-threads 1`) with a matching libtest filter.
pub fn command_covers_ignored_test_serially(
    root: &Path,
    cmd: &str,
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    command_or_script_matches(root, cmd, 0, &(), &|_| (), &|line, ()| {
        command_runs_ignored(line)
            && command_runs_ignored_serially(line)
            && cargo_test_targets_crate(line, crate_name, &[])
            && cargo_test_filter_matches_test(line, test_name)
    })
}

/// Returns `true` when any command in `commands` covers `crate_name`'s
/// `test_name` under `-- --ignored`.
pub fn any_command_covers_ignored_test(
    root: &Path,
    commands: &[String],
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    for cmd in commands {
        if command_covers_ignored_test(root, cmd, crate_name, test_name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns `true` when any command in `commands` covers `crate_name`'s
/// `test_name` serially under `-- --ignored --test-threads=1`.
pub fn any_command_covers_ignored_test_serially(
    root: &Path,
    commands: &[String],
    crate_name: &str,
    test_name: &str,
) -> Result<bool, String> {
    for cmd in commands {
        if command_covers_ignored_test_serially(root, cmd, crate_name, test_name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Loads `.github/workflows/ci.yml`, `scripts/check-all.sh`, and
/// `.codeyam/editor.json` under `root`.
pub fn load_workspace_gate_sources(root: &Path) -> Result<(String, String, Json), String> {
    let ci_yaml = read_text(&root.join(".github/workflows/ci.yml"))?;
    let check_all_src = read_text(&root.join("scripts/check-all.sh"))?;
    let editor_json = static_checks::load_editor_json(root)?;
    Ok((ci_yaml, check_all_src, editor_json))
}

#[cfg(test)]
#[path = "ignored_test_gate_tests.rs"]
mod tests;
