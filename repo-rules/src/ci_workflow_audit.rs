//! Parallel-CI layout verification helpers for `.github/workflows/ci.yml`.
//!
//! Enforces that CI uses free standard GitHub-hosted runners, cancels
//! superseded runs via top-level `concurrency`, splits checks across the five
//! named `scripts/check-all.sh` stage jobs with `budgets` alone on its runner,
//! runs Chromium setup only in `browser`, waits on all stages in `package`,
//! and runs build-site, real-time budgets, and reference convergence once each.

use std::fs;
use std::path::Path;

use crate::ci_workflow::{extract_ci_run_commands, parse_ci_workflow, CiJob, CiWorkflow};
use crate::shell_script::{
    extract_stage_commands, invoked_repo_script_with_arg, strip_exec_prefix,
};

/// Required stage jobs corresponding to the named stages of `scripts/check-all.sh`.
pub const REQUIRED_STAGE_JOBS: &[&str] = &["lint", "site", "rust-tests", "browser", "budgets"];

/// Step name in the `browser` job that installs Chromium and Playwright.
pub const CHROMIUM_SETUP_STEP_NAME: &str = "Ensure Chromium for WebGL2 shader parity";

/// Returns `true` only for standard free GitHub-hosted runner labels (rejecting
/// paid larger runners and `self-hosted`).
pub fn is_free_github_runner(runs_on: &str) -> bool {
    matches!(
        runs_on.trim(),
        "ubuntu-latest"
            | "ubuntu-24.04"
            | "ubuntu-22.04"
            | "macos-latest"
            | "macos-15"
            | "macos-14"
            | "macos-13"
            | "windows-latest"
            | "windows-2022"
            | "windows-2025"
    )
}

fn count_script_invocations_in_cmd(
    root: &Path,
    cmd: &str,
    target_script: &str,
    depth: usize,
) -> Result<usize, String> {
    if depth > 3 {
        return Ok(0);
    }
    let stripped = strip_exec_prefix(cmd);
    let Some((script_rel, stage)) = invoked_repo_script_with_arg(stripped) else {
        return Ok(0);
    };
    let mut total = usize::from(script_rel == target_script);
    let script_path = root.join(script_rel);
    if !script_path.is_file() {
        return Ok(total);
    }
    let body = fs::read_to_string(&script_path)
        .map_err(|e| format!("reading {}: {e}", script_path.display()))?;
    for line in extract_stage_commands(&body, stage) {
        total += count_script_invocations_in_cmd(root, &line, target_script, depth + 1)?;
    }
    Ok(total)
}

/// Counts how many times `target_script` (e.g. `scripts/check-realtime-budgets.sh`)
/// is executed across all `run:` steps of `ci_yaml`, expanding repo-local
/// `sh <script>.sh [stage]` wrappers via [`extract_stage_commands`].
pub fn count_ci_script_invocations(
    root: &Path,
    ci_yaml: &str,
    target_script: &str,
) -> Result<usize, String> {
    let mut total = 0;
    for cmd in extract_ci_run_commands(ci_yaml) {
        total += count_script_invocations_in_cmd(root, &cmd, target_script, 0)?;
    }
    Ok(total)
}

fn check_job_runners_and_hygiene(jobs: &[CiJob], issues: &mut Vec<String>) {
    for job in jobs {
        match job.runs_on.as_deref() {
            Some(runner) if is_free_github_runner(runner) => {}
            other => issues.push(format!(
                "job `{}` uses non-free or missing runs-on: {other:?}",
                job.id
            )),
        }
        if job
            .run_commands
            .iter()
            .any(|c| c.trim() == "sh scripts/check-all.sh")
        {
            issues.push(format!(
                "job `{}` invokes un-staged `sh scripts/check-all.sh`",
                job.id
            ));
        }
        if job.id != "browser" && job.step_names.iter().any(|s| s == CHROMIUM_SETUP_STEP_NAME) {
            issues.push(format!(
                "job `{}` installs Chromium outside the dedicated `browser` job",
                job.id
            ));
        }
    }
}

fn check_stage_and_package_jobs(wf: &CiWorkflow, issues: &mut Vec<String>) {
    let find_job = |id: &str| wf.jobs.iter().find(|j| j.id == id);

    for stage in REQUIRED_STAGE_JOBS {
        let expected_cmd = format!("sh scripts/check-all.sh {stage}");
        match find_job(stage) {
            None => issues.push(format!("missing required parallel stage job `{stage}`")),
            Some(job) => {
                if !job.run_commands.iter().any(|c| c.trim() == expected_cmd) {
                    issues.push(format!("job `{stage}` must invoke `{expected_cmd}`"));
                }
            }
        }
    }

    if let Some(budgets) = find_job("budgets") {
        if !budgets.needs.is_empty() {
            issues.push(format!(
                "job `budgets` should run independently on its own runner without needs: {:?}",
                budgets.needs
            ));
        }
    }

    if let Some(browser) = find_job("browser") {
        if !browser
            .step_names
            .iter()
            .any(|s| s == CHROMIUM_SETUP_STEP_NAME)
        {
            issues.push("job `browser` missing Chromium setup step".into());
        }
        for key in ["SHADOW_PARITY_REQUIRED", "WEBGPU_PARITY_REQUIRED"] {
            if !browser.env_keys.iter().any(|k| k == key) {
                issues.push(format!("job `browser` missing env var `{key}`"));
            }
        }
    }

    match find_job("package") {
        None => issues.push("missing `package` job".into()),
        Some(pkg) => {
            for stage in REQUIRED_STAGE_JOBS {
                if !pkg.needs.iter().any(|n| n == stage) {
                    issues.push(format!("job `package` missing `{stage}` in needs"));
                }
            }
        }
    }
}

/// Audits `ci_yaml` against the parallel free-runner CI contract:
/// top-level concurrency cancellation, free standard runners only, all five
/// `scripts/check-all.sh` stage jobs with no bare un-staged run, isolated
/// `budgets` runner, single execution of budgets/convergence/build-site,
/// Chromium setup scoped to `browser`, and `package` depending on every stage.
pub fn find_ci_parallel_layout_issues(root: &Path, ci_yaml: &str) -> Result<Vec<String>, String> {
    let wf = parse_ci_workflow(ci_yaml);
    let mut issues = Vec::new();

    match &wf.concurrency {
        Some(c) if c.group.as_deref().is_some_and(|g| !g.is_empty()) && c.cancel_in_progress => {}
        _ => issues.push(
            "ci.yml must declare top-level concurrency with group and cancel-in-progress: true"
                .into(),
        ),
    }

    check_job_runners_and_hygiene(&wf.jobs, &mut issues);
    check_stage_and_package_jobs(&wf, &mut issues);

    for once_script in [
        "scripts/build-site.sh",
        "scripts/check-realtime-budgets.sh",
        "scripts/check-reference-convergence.sh",
    ] {
        let count = count_ci_script_invocations(root, ci_yaml, once_script)?;
        if count != 1 {
            issues.push(format!(
                "{once_script} must run exactly once across CI, found {count} invocation(s)"
            ));
        }
    }

    Ok(issues)
}

fn strip_yaml_quotes(raw: &str) -> &str {
    let val = raw.trim();
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

fn parse_inline_branches(raw: &str) -> Vec<String> {
    let val = raw.trim();
    if val.is_empty() {
        return Vec::new();
    }
    if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner
            .split(',')
            .map(|item| strip_yaml_quotes(item).to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    vec![strip_yaml_quotes(val).to_string()]
}

/// Extracts top-level `on:` trigger events and their configured `branches:`
/// filters (inline `[main]` or multiline `- main` lists) from a GitHub Actions
/// workflow YAML file.
pub fn extract_ci_on_branch_triggers(ci_yaml: &str) -> Vec<(String, Vec<String>)> {
    let mut triggers: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_on = false;
    let mut in_branches_list: Option<usize> = None;

    for raw in ci_yaml.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0 {
            in_on = trimmed == "on:";
            in_branches_list = None;
            continue;
        }
        if !in_on {
            continue;
        }
        if let Some(list_indent) = in_branches_list {
            if indent > list_indent {
                if let Some(item) = trimmed.strip_prefix("- ") {
                    let branch = strip_yaml_quotes(item).to_string();
                    if !branch.is_empty() {
                        if let Some((_, branches)) = triggers.last_mut() {
                            branches.push(branch);
                        }
                    }
                }
                continue;
            }
            in_branches_list = None;
        }
        if indent == 2 {
            if let Some(event) = trimmed.strip_suffix(':') {
                triggers.push((event.trim().to_string(), Vec::new()));
            }
        } else if indent == 4 {
            if let Some(val) = trimmed.strip_prefix("branches:") {
                let inline = parse_inline_branches(val);
                if inline.is_empty() {
                    in_branches_list = Some(indent);
                } else if let Some((_, branches)) = triggers.last_mut() {
                    branches.extend(inline);
                }
            }
        }
    }

    triggers
}

/// Counts how many of the two required CodeYam finalize verification commands
/// (`verify-no-deferred-finalize` and `verify-full-finalize`) appear across
/// `run:` steps extracted by [`extract_ci_run_commands`].
pub fn count_codeyam_finalize_gates(ci_yaml: &str) -> usize {
    let cmds = extract_ci_run_commands(ci_yaml);
    let has_no_deferred = cmds
        .iter()
        .any(|c| c.contains("verify-no-deferred-finalize"));
    let has_full_finalize = cmds.iter().any(|c| c.contains("verify-full-finalize"));
    usize::from(has_no_deferred) + usize::from(has_full_finalize)
}

/// Audits `.github/workflows/codeyam-protection.yml` to verify that it triggers
/// on both `pull_request` and `push` targeting `main`, and runs both
/// `verify-no-deferred-finalize` and `verify-full-finalize`.
pub fn find_codeyam_protection_issues(ci_yaml: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let triggers = extract_ci_on_branch_triggers(ci_yaml);
    for event in ["pull_request", "push"] {
        let targets_main = triggers
            .iter()
            .any(|(ev, branches)| ev == event && branches.iter().any(|b| b == "main"));
        if !targets_main {
            issues.push(format!(
                "codeyam-protection.yml must trigger on `{event}` targeting `main`"
            ));
        }
    }

    let cmds = extract_ci_run_commands(ci_yaml);
    for required in ["verify-no-deferred-finalize", "verify-full-finalize"] {
        if !cmds.iter().any(|c| c.contains(required)) {
            issues.push(format!(
                "codeyam-protection.yml must run `codeyam-editor editor {required}`"
            ));
        }
    }

    issues
}
