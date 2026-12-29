//! Zero-dependency GitHub Actions workflow parser and parallel-CI layout
//! verification for `.github/workflows/ci.yml`.
//!
//! Extracts `run:` commands, top-level `concurrency:` settings, and per-job
//! metadata (`runs-on`, `needs`, `env`, step names, and `run:` commands) so
//! workspace rules can verify that CI runs every check once on free standard
//! GitHub-hosted runners with timing suites isolated on their own runner.

pub use crate::ci_workflow_audit::{
    count_ci_script_invocations, count_codeyam_finalize_gates, extract_ci_on_branch_triggers,
    find_ci_parallel_layout_issues, find_codeyam_protection_issues, is_free_github_runner,
    CHROMIUM_SETUP_STEP_NAME, REQUIRED_STAGE_JOBS,
};

/// Top-level `concurrency:` configuration parsed from a GitHub Actions workflow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CiConcurrency {
    /// Concurrency group expression (e.g. `ci-${{ github.ref }}`).
    pub group: Option<String>,
    /// Whether superseded runs in the same group are cancelled.
    pub cancel_in_progress: bool,
}

/// Per-job metadata parsed from the `jobs:` section of a GitHub Actions workflow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CiJob {
    /// Job identifier key under `jobs:`.
    pub id: String,
    /// Runner label from `runs-on:`.
    pub runs_on: Option<String>,
    /// Upstream job dependencies from `needs:`.
    pub needs: Vec<String>,
    /// Executable command lines from every `run:` step in this job.
    pub run_commands: Vec<String>,
    /// Environment variable names declared in any `env:` block of this job.
    pub env_keys: Vec<String>,
    /// Step display names from `name:` entries in this job.
    pub step_names: Vec<String>,
    /// Optional `strategy.fail-fast` setting when declared on this job.
    pub fail_fast: Option<bool>,
    /// Matrix shard identifiers declared under `strategy.matrix.shard`.
    pub matrix_shards: Vec<String>,
}

/// Parsed top-level structure of a GitHub Actions workflow file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CiWorkflow {
    /// Optional top-level `concurrency:` block.
    pub concurrency: Option<CiConcurrency>,
    /// Jobs declared under `jobs:`, in source order.
    pub jobs: Vec<CiJob>,
}

pub(crate) fn strip_matching_quotes(raw_val: &str) -> &str {
    let val = raw_val.trim();
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

fn parse_yaml_scalar(raw_val: &str) -> String {
    strip_matching_quotes(raw_val).to_string()
}

pub(crate) fn parse_yaml_inline_list(raw_val: &str) -> Vec<String> {
    let val = raw_val.trim();
    if val.is_empty() {
        return Vec::new();
    }
    if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner
            .split(',')
            .map(parse_yaml_scalar)
            .filter(|s| !s.is_empty())
            .collect();
    }
    vec![parse_yaml_scalar(val)]
}

fn parse_yaml_run_value(trimmed: &str) -> Option<&str> {
    let key_part = trimmed.strip_prefix("- ").map_or(trimmed, str::trim_start);
    Some(strip_matching_quotes(key_part.strip_prefix("run:")?))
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopSection {
    Other,
    Concurrency,
    Jobs,
}

#[derive(Default)]
struct JobParseState {
    in_env: Option<usize>,
    in_needs_list: Option<usize>,
    in_strategy: Option<usize>,
    in_matrix: Option<usize>,
    in_shard_list: Option<usize>,
}

fn parse_concurrency_line(concurrency: &mut CiConcurrency, trimmed: &str) {
    if let Some(val) = trimmed.strip_prefix("group:") {
        let parsed = parse_yaml_scalar(val);
        if !parsed.is_empty() {
            concurrency.group = Some(parsed);
        }
    } else if let Some(val) = trimmed.strip_prefix("cancel-in-progress:") {
        concurrency.cancel_in_progress = parse_yaml_scalar(val) == "true";
    }
}

fn consume_indented_job_block(
    job: &mut CiJob,
    state: &mut JobParseState,
    trimmed: &str,
    indent: usize,
) -> bool {
    if let Some(env_indent) = state.in_env {
        if indent > env_indent {
            if let Some((key, _)) = trimmed.split_once(':') {
                let key = key.trim();
                if !key.is_empty() && !job.env_keys.iter().any(|k| k == key) {
                    job.env_keys.push(key.to_string());
                }
            }
            return true;
        }
        state.in_env = None;
    }
    if let Some(needs_indent) = state.in_needs_list {
        if indent > needs_indent {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let dep = parse_yaml_scalar(item);
                if !dep.is_empty() {
                    job.needs.push(dep);
                }
            }
            return true;
        }
        state.in_needs_list = None;
    }
    if let Some(strategy_indent) = state.in_strategy {
        if indent > strategy_indent {
            consume_strategy_line(job, state, trimmed, indent);
            return true;
        }
        state.in_strategy = None;
        state.in_matrix = None;
        state.in_shard_list = None;
    }
    false
}

fn consume_strategy_line(job: &mut CiJob, state: &mut JobParseState, trimmed: &str, indent: usize) {
    if let Some(shard_indent) = state.in_shard_list {
        if indent > shard_indent {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let shard = parse_yaml_scalar(item);
                if !shard.is_empty() {
                    job.matrix_shards.push(shard);
                }
            }
            return;
        }
        state.in_shard_list = None;
    }
    if let Some(matrix_indent) = state.in_matrix {
        if indent > matrix_indent {
            if let Some(val) = trimmed.strip_prefix("shard:") {
                let items = parse_yaml_inline_list(val);
                if items.is_empty() {
                    state.in_shard_list = Some(indent);
                } else {
                    job.matrix_shards.extend(items);
                }
            }
            return;
        }
        state.in_matrix = None;
    }
    if let Some(val) = trimmed.strip_prefix("fail-fast:") {
        match parse_yaml_scalar(val).as_str() {
            "true" => job.fail_fast = Some(true),
            "false" => job.fail_fast = Some(false),
            _ => {}
        }
    } else if trimmed == "matrix:" {
        state.in_matrix = Some(indent);
    }
}

fn parse_job_header_line(
    job: &mut CiJob,
    state: &mut JobParseState,
    key_part: &str,
    indent: usize,
) {
    if let Some(val) = key_part.strip_prefix("runs-on:") {
        let parsed = parse_yaml_scalar(val);
        if !parsed.is_empty() {
            job.runs_on = Some(parsed);
        }
    } else if let Some(val) = key_part.strip_prefix("needs:") {
        let items = parse_yaml_inline_list(val);
        if items.is_empty() {
            state.in_needs_list = Some(indent);
        } else {
            job.needs.extend(items);
        }
    } else if key_part == "strategy:" {
        state.in_strategy = Some(indent);
    }
}

fn parse_job_body_line(
    job: &mut CiJob,
    state: &mut JobParseState,
    lines: &[&str],
    idx: &mut usize,
    indent: usize,
) {
    let trimmed = lines[*idx].trim();
    if consume_indented_job_block(job, state, trimmed, indent) {
        *idx += 1;
        return;
    }
    if let Some(val) = parse_yaml_run_value(trimmed) {
        if is_yaml_block_scalar(val) {
            let (block, next_i) = collect_yaml_block_commands(lines, *idx + 1, indent);
            job.run_commands.extend(block);
            *idx = next_i;
            return;
        }
        if !val.is_empty() {
            job.run_commands.push(val.to_string());
        }
        *idx += 1;
        return;
    }
    let key_part = trimmed.strip_prefix("- ").map_or(trimmed, str::trim_start);
    if indent == 4 {
        parse_job_header_line(job, state, key_part, indent);
    }
    if key_part == "env:" {
        state.in_env = Some(indent);
    } else if indent >= 6 {
        if let Some(val) = key_part.strip_prefix("name:") {
            let parsed = parse_yaml_scalar(val);
            if !parsed.is_empty() {
                job.step_names.push(parsed);
            }
        }
    }
    *idx += 1;
}

/// Parses a GitHub Actions workflow YAML file into its top-level `concurrency`
/// block and ordered `jobs` metadata.
pub fn parse_ci_workflow(ci_yaml: &str) -> CiWorkflow {
    let mut workflow = CiWorkflow::default();
    let mut section = TopSection::Other;
    let mut job_state = JobParseState::default();
    let lines: Vec<&str> = ci_yaml.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0 {
            job_state = JobParseState::default();
            if trimmed == "concurrency:" {
                section = TopSection::Concurrency;
                workflow.concurrency = Some(CiConcurrency::default());
            } else if trimmed == "jobs:" {
                section = TopSection::Jobs;
            } else {
                section = TopSection::Other;
            }
            i += 1;
            continue;
        }
        match section {
            TopSection::Concurrency => {
                if let Some(conc) = workflow.concurrency.as_mut() {
                    parse_concurrency_line(conc, trimmed);
                }
                i += 1;
            }
            TopSection::Jobs => {
                if indent == 2 {
                    if let Some(job_id) = trimmed.strip_suffix(':') {
                        workflow.jobs.push(CiJob {
                            id: job_id.trim().to_string(),
                            ..CiJob::default()
                        });
                        job_state = JobParseState::default();
                    }
                    i += 1;
                } else if let Some(job) = workflow.jobs.last_mut() {
                    parse_job_body_line(job, &mut job_state, &lines, &mut i, indent);
                } else {
                    i += 1;
                }
            }
            TopSection::Other => i += 1,
        }
    }

    workflow
}

#[cfg(test)]
#[path = "ci_workflow_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ci_workflow_shard_tests.rs"]
mod shard_tests;
