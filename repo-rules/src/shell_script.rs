//! Zero-dependency POSIX shell script parser for workspace gate scripts.
//!
//! Extracts executable commands from flat or staged (`case ... in` + `fn() {`)
//! shell scripts, parses `sh`/`bash` repo-local script invocations, performs
//! depth-bounded recursive script matching, and reads `BROWSER_TESTS` lists.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Extracts executable command lines from a flat sequence of shell lines,
/// skipping blank lines, `#` comments, `set` option lines, and opt-in env-flag
/// blocks (`if [ "${VAR:-0}" = "1" ]; then ... fi`).
fn extract_flat_shell_commands<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_opt_in_if = false;
    for raw in lines {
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

fn parse_fn_header(raw: &str) -> Option<&str> {
    if raw.starts_with(char::is_whitespace) {
        return None;
    }
    let name = raw.strip_suffix("() {")?.trim_end();
    let valid = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some(name)
}

fn parse_case_arm_header(trimmed: &str) -> Option<(Vec<String>, &str)> {
    let (pat_str, rest) = trimmed.split_once(')')?;
    if pat_str.contains('(') {
        return None;
    }
    let pats: Vec<String> = pat_str
        .split('|')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    (!pats.is_empty()).then_some((pats, rest.trim()))
}

fn finish_case_arm(
    arms: &mut BTreeMap<String, Vec<String>>,
    patterns: Vec<String>,
    body: Vec<&str>,
) {
    let cmds = extract_flat_shell_commands(body);
    for pat in patterns {
        if pat != "*" {
            arms.insert(pat, cmds.clone());
        }
    }
}

fn advance_case_arm<'a>(
    arms: &mut BTreeMap<String, Vec<String>>,
    current_arm: &mut Option<(Vec<String>, Vec<&'a str>)>,
    raw: &'a str,
) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return;
    }
    if let Some((pats, mut body)) = current_arm.take() {
        if let Some(before) = trimmed.strip_suffix(";;") {
            if !before.trim().is_empty() {
                body.push(before.trim());
            }
            finish_case_arm(arms, pats, body);
        } else {
            body.push(raw);
            *current_arm = Some((pats, body));
        }
    } else if let Some((pats, rest)) = parse_case_arm_header(trimmed) {
        if let Some(before) = rest.strip_suffix(";;") {
            let body = if before.trim().is_empty() {
                Vec::new()
            } else {
                vec![before.trim()]
            };
            finish_case_arm(arms, pats, body);
        } else {
            let body = if rest.is_empty() {
                Vec::new()
            } else {
                vec![rest]
            };
            *current_arm = Some((pats, body));
        }
    }
}

type StageScriptMap = (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>);

fn parse_stage_script(script: &str) -> Option<StageScriptMap> {
    let mut functions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut arms: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current_fn: Option<(String, Vec<&str>)> = None;
    let mut in_case = false;
    let mut current_arm: Option<(Vec<String>, Vec<&str>)> = None;

    for raw in script.lines() {
        if let Some((name, mut body)) = current_fn.take() {
            if raw == "}" {
                functions.insert(name, extract_flat_shell_commands(body));
            } else {
                body.push(raw);
                current_fn = Some((name, body));
            }
            continue;
        }
        if in_case {
            if raw == "esac" {
                if let Some((pats, body)) = current_arm.take() {
                    finish_case_arm(&mut arms, pats, body);
                }
                in_case = false;
            } else {
                advance_case_arm(&mut arms, &mut current_arm, raw);
            }
            continue;
        }
        if let Some(name) = parse_fn_header(raw) {
            current_fn = Some((name.to_string(), Vec::new()));
        } else if raw.starts_with("case ") && raw.trim_end().ends_with(" in") {
            in_case = true;
        }
    }

    (!arms.is_empty()).then_some((functions, arms))
}

fn expand_stage_commands(
    commands: &[String],
    functions: &BTreeMap<String, Vec<String>>,
    depth: usize,
) -> Vec<String> {
    if depth > 8 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for cmd in commands {
        if let Some(body) = functions.get(cmd.as_str()) {
            out.extend(expand_stage_commands(body, functions, depth + 1));
        } else {
            out.push(cmd.clone());
        }
    }
    out
}

/// Extracts executable commands for a named stage of a POSIX shell script
/// (defaulting to `"all"` when `stage` is `None`). For scripts without a
/// top-level `case ... in` stage dispatcher, returns all flat executable lines.
pub fn extract_stage_commands(script: &str, stage: Option<&str>) -> Vec<String> {
    if let Some((functions, arms)) = parse_stage_script(script) {
        let target = stage.unwrap_or("all");
        return arms
            .get(target)
            .map(|cmds| expand_stage_commands(cmds, &functions, 0))
            .unwrap_or_default();
    }
    extract_flat_shell_commands(script.lines())
}

/// Extracts every executable command line from a POSIX shell script, skipping
/// blank lines, `#` comments, `set -...` option lines, and opt-in env-flag
/// blocks of the form `if [ "${VAR:-0}" = "1" ]; then ... fi`. For staged
/// scripts (top-level `case ... in` dispatch), expands the default `all` stage.
pub fn extract_shell_commands(script: &str) -> Vec<String> {
    extract_stage_commands(script, None)
}

/// If `cmd` invokes a repo-local shell script as `sh <path>.sh` (with no
/// extra arguments), returns `<path>.sh`.
pub(crate) fn invoked_shell_script(cmd: &str) -> Option<&str> {
    let mut parts = cmd.split_whitespace();
    let first = parts.next()?;
    let second = parts.next()?;
    if first == "sh" && parts.next().is_none() && second.ends_with(".sh") {
        Some(second)
    } else {
        None
    }
}

/// Strips a leading `exec ` prefix (after trimming leading whitespace) from a
/// shell command line.
pub fn strip_exec_prefix(cmd: &str) -> &str {
    let trimmed = cmd.trim_start();
    trimmed
        .strip_prefix("exec ")
        .map_or(trimmed, str::trim_start)
}

/// If `cmd` invokes a repo-local shell script via `sh` or `bash`, returns the
/// script path and its optional first positional argument (e.g. a stage name).
pub fn invoked_repo_script_with_arg(cmd: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = cmd.split_whitespace();
    let (first, second) = (parts.next()?, parts.next()?);
    ((first == "sh" || first == "bash") && second.ends_with(".sh")).then(|| (second, parts.next()))
}

/// If `cmd` invokes a repo-local shell script via `sh` or `bash` (with or
/// without trailing arguments), returns the script path.
pub fn invoked_repo_script(cmd: &str) -> Option<&str> {
    invoked_repo_script_with_arg(cmd).map(|(script, _)| script)
}

/// Evaluates whether `cmd` directly satisfies `matches_line` or invokes a
/// repo-local shell script (up to recursion depth 3, honoring stage arguments)
/// whose commands satisfy `matches_line`.
pub(crate) fn command_or_script_matches<Ctx, B, M>(
    root: &Path,
    cmd: &str,
    depth: usize,
    empty_ctx: &Ctx,
    build_ctx: &B,
    matches_line: &M,
) -> Result<bool, String>
where
    B: Fn(&[String]) -> Ctx,
    M: Fn(&str, &Ctx) -> bool,
{
    if depth > 3 {
        return Ok(false);
    }
    let stripped = strip_exec_prefix(cmd);
    if matches_line(stripped, empty_ctx) {
        return Ok(true);
    }
    let Some((script_rel, stage)) = invoked_repo_script_with_arg(stripped) else {
        return Ok(false);
    };
    let script_path = root.join(script_rel);
    if !script_path.is_file() {
        return Ok(false);
    }
    let body = fs::read_to_string(&script_path)
        .map_err(|e| format!("reading {}: {e}", script_path.display()))?;
    let commands = extract_stage_commands(&body, stage);
    let ctx = build_ctx(&commands);
    for line in &commands {
        let trimmed = strip_exec_prefix(line);
        if matches_line(trimmed, &ctx) {
            return Ok(true);
        }
        if invoked_repo_script(trimmed).is_some()
            && command_or_script_matches(
                root,
                trimmed,
                depth + 1,
                empty_ctx,
                build_ctx,
                matches_line,
            )?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns the executable commands appearing strictly after
/// `cargo test --workspace` in `check_all_src`, or `None` when
/// `cargo test --workspace` is absent.
pub fn steps_after_workspace_test(check_all_src: &str) -> Option<Vec<String>> {
    let steps = extract_shell_commands(check_all_src);
    let idx = steps.iter().position(|s| s == "cargo test --workspace")?;
    Some(steps[idx + 1..].to_vec())
}

/// Extracts the non-empty entries declared inside `BROWSER_TESTS="..."` in a
/// POSIX shell script such as `scripts/check-all.sh`.
pub fn extract_browser_tests_list(script: &str) -> Vec<String> {
    let Some((_, after_open)) = script.split_once("BROWSER_TESTS=\"") else {
        return Vec::new();
    };
    let Some((body, _)) = after_open.split_once('"') else {
        return Vec::new();
    };
    body.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(str::to_string)
        .collect()
}

/// Returns 1-based line numbers of non-comment shell lines that pipe a
/// producer into `grep -q` (ignoring logical-OR `||` and comment lines).
pub fn find_grep_q_pipe_lines(script: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    for (idx, raw) in script.lines().enumerate() {
        let code = raw.trim_start();
        if code.starts_with('#') {
            continue;
        }
        let has_pipe = code.split("||").any(|seg| {
            let spaced = seg.replace('|', " | ");
            let squashed = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
            squashed.contains("| grep -q")
        });
        if has_pipe {
            hits.push(idx + 1);
        }
    }
    hits
}

#[cfg(test)]
#[path = "shell_script_tests.rs"]
mod tests;
