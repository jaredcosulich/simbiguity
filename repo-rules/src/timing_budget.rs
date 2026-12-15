//! Workspace timing-test inventory and regression-guard enforcement.
//!
//! Every test in `crates/` or `xtask/` that measures wall-clock or CPU time
//! (`Instant::now`, `CpuStopwatch`, or `simbiguity_core::timing`) must be
//! classified in its owning crate's `timing-inventory.toml`
//! (`crates/<crate>/timing-inventory.toml` or `xtask/timing-inventory.toml`),
//! loaded via [`load_workspace_timing_inventory`]:
//!
//! - [`TimingKind::RealtimeBudget`]: guards a real-time interactive target
//!   (such as a 16.7 ms 60 fps frame budget). Keeps its absolute threshold and
//!   must carry `#[ignore = "realtime_budget"]` so parallel workspace test runs
//!   cannot starve it; run serially via `-- --ignored --test-threads=1`.
//! - [`TimingKind::SameRunRatio`]: guards against performance regressions by
//!   comparing against a same-run reference loop (or a p99/median ratio).
//!   Must never assert fixed wall-clock milliseconds.
//! - [`TimingKind::PrintOnly`]: records timings for diagnostics without a
//!   timing assertion.
//! - [`TimingKind::ClockUnitTest`]: tests a timing/clock helper itself.

use std::fs;
use std::path::{Path, PathBuf};

pub use crate::timing_inventory::{
    inventory_path_for_source, load_workspace_timing_inventory, parse_timing_inventory,
    InventoryEntry, TimingKind,
};

/// One timing test discovered by scanning Rust source files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedTimingTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// True if the test carries `#[ignore = "realtime_budget"]`.
    pub ignored_realtime_budget: bool,
    /// True if the test body invokes a same-run ratio helper.
    pub uses_ratio_harness: bool,
    /// True if the test body asserts directly on a fixed wall-clock duration.
    pub asserts_fixed_wall_clock: bool,
}

/// Collects every `.rs` file under `crates/` and `xtask/`, sorted by path,
/// returning `(repo_relative_forward_slash_path, source_text)` pairs.
pub(crate) fn collect_workspace_rs_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for top in ["crates", "xtask"] {
        let dir = root.join(top);
        if dir.is_dir() {
            collect_rs(&dir, &mut files)?;
        }
    }
    files.sort();

    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).map_err(|e| format!("reading {rel}: {e}"))?;
        out.push((rel, text));
    }
    Ok(out)
}

/// Visits every `#[test]` function in `text`, passing its collected attributes,
/// function name, and full function body to `visit`.
pub(crate) fn for_each_test_fn(text: &str, mut visit: impl FnMut(&[&str], String, &str)) {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed == "#[test]" {
            let mut attrs = Vec::new();
            let mut back = i;
            while back > 0 {
                back -= 1;
                let prev = lines[back].trim();
                if prev.starts_with("#[") {
                    attrs.push(prev);
                } else {
                    break;
                }
            }
            let mut j = i + 1;
            let mut fn_name = None;
            while j < lines.len() {
                let line = lines[j].trim();
                if line.starts_with("#[") || line.is_empty() || line.starts_with("//") {
                    if line.starts_with("#[") {
                        attrs.push(line);
                    }
                    j += 1;
                    continue;
                }
                fn_name = parse_fn_name(line);
                break;
            }

            if let Some(name) = fn_name {
                let (body, end_idx) = extract_fn_body(&lines, j);
                visit(&attrs, name, &body);
                i = end_idx + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Scans every Rust file under `crates/` and `xtask/` for timing tests.
pub fn scan_workspace_timing_tests(root: &Path) -> Result<Vec<ScannedTimingTest>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_timing_tests_in_source(&rel, &text));
    }
    Ok(out)
}

/// Scans one Rust source file's text and returns every `#[test]` function that
/// invokes a wall clock, CPU stopwatch, or ratio-timing harness.
pub fn scan_timing_tests_in_source(file: &str, text: &str) -> Vec<ScannedTimingTest> {
    let mut out = Vec::new();
    for_each_test_fn(text, |attrs, name, body| {
        if body_uses_timing(body) {
            let ignored_realtime_budget = attrs
                .iter()
                .any(|a| a.contains("ignore") && a.contains("realtime_budget"));
            let uses_ratio_harness = body_uses_ratio_harness(body);
            let asserts_fixed_wall_clock = body_asserts_fixed_wall_clock(body);
            out.push(ScannedTimingTest {
                file: file.to_string(),
                test: name,
                ignored_realtime_budget,
                uses_ratio_harness,
                asserts_fixed_wall_clock,
            });
        }
    });
    out
}

/// Reports any discovered timing test missing from `inventory`, as well as any
/// stale `inventory` entry that no longer exists in `scanned`.
pub fn find_uninventoried_timing_tests(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut issues = Vec::new();
    for found in scanned {
        let matched = inventory
            .iter()
            .any(|e| e.file == found.file && e.test == found.test);
        if !matched {
            issues.push(format!(
                "uninventoried timing test: {} :: {} (add an entry to {})",
                found.file,
                found.test,
                inventory_path_for_source(&found.file)
            ));
        }
    }
    for entry in inventory {
        let present = scanned
            .iter()
            .any(|s| s.file == entry.file && s.test == entry.test);
        if !present {
            issues.push(format!(
                "stale inventory entry (no matching timing test): {} :: {}",
                entry.file, entry.test
            ));
        }
    }
    issues
}

/// Reports every regression guard that still asserts fixed wall-clock ms/s
/// instead of a same-run ratio, and every real-time budget missing its serial
/// `#[ignore = "realtime_budget"]` attribute.
pub fn find_absolute_ms_regression_guards(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut violations = Vec::new();
    for entry in inventory {
        let Some(found) = scanned
            .iter()
            .find(|s| s.file == entry.file && s.test == entry.test)
        else {
            continue;
        };
        match entry.kind {
            TimingKind::SameRunRatio => {
                if found.asserts_fixed_wall_clock {
                    violations.push(format!(
                        "{} :: {} still asserts a fixed wall-clock limit instead of a same-run ratio",
                        entry.file, entry.test
                    ));
                }
                if !found.uses_ratio_harness {
                    violations.push(format!(
                        "{} :: {} is marked SameRunRatio but does not call a ratio harness",
                        entry.file, entry.test
                    ));
                }
                if found.ignored_realtime_budget {
                    violations.push(format!(
                        "{} :: {} is a SameRunRatio regression guard and should not be #[ignore = \"realtime_budget\"]",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::RealtimeBudget => {
                if !found.ignored_realtime_budget {
                    violations.push(format!(
                        "{} :: {} is a RealtimeBudget and must carry #[ignore = \"realtime_budget\"] for serial execution",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::PrintOnly => {
                if found.asserts_fixed_wall_clock {
                    violations.push(format!(
                        "{} :: {} is marked PrintOnly but asserts a fixed wall-clock limit",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::ClockUnitTest => {}
        }
    }
    violations
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "target" || name.starts_with('.') {
                continue;
            }
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_fn_name(line: &str) -> Option<String> {
    let line = line.strip_prefix("pub ").unwrap_or(line);
    let line = line.strip_prefix("async ").unwrap_or(line);
    let rest = line.strip_prefix("fn ")?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

fn extract_fn_body(lines: &[&str], start_line: usize) -> (String, usize) {
    let mut body = String::new();
    let mut depth = 0i32;
    let mut opened = false;
    let mut idx = start_line;
    while idx < lines.len() {
        let line = lines[idx];
        body.push_str(line);
        body.push('\n');
        let (opens, closes) = count_braces_outside_literals(line);
        if opens > 0 {
            opened = true;
        }
        depth += opens - closes;
        if opened && depth <= 0 {
            break;
        }
        idx += 1;
    }
    (body, idx)
}

fn count_braces_outside_literals(line: &str) -> (i32, i32) {
    let mut opens = 0;
    let mut closes = 0;
    let mut chars = line.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '/' if chars.peek() == Some(&'/') => break,
            '\'' => {
                let mut look = chars.clone();
                let first = look.next();
                let second = look.next();
                if first == Some('\\') {
                    chars.next();
                    chars.next();
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    }
                } else if second == Some('\'') {
                    chars.next();
                    chars.next();
                }
            }
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

fn strip_line_comments(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'r'
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
                || (bytes[i - 1] == b'b'
                    && (i == 1 || !(bytes[i - 2].is_ascii_alphanumeric() || bytes[i - 2] == b'_'))))
        {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b'#' {
                j += 1;
            }
            if bytes.get(j) == Some(&b'"') {
                let hashes = j - (i + 1);
                i = j + 1;
                while i < bytes.len() {
                    if bytes[i] == b'"'
                        && i + 1 + hashes <= bytes.len()
                        && bytes[i + 1..i + 1 + hashes].iter().all(|&b| b == b'#')
                    {
                        i += 1 + hashes;
                        break;
                    }
                    i += 1;
                }
                out.push_str("\"\"");
                continue;
            }
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push_str("\"\"");
            continue;
        }
        let ch = body[i..].chars().next().expect("valid utf-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Scans every Rust file under `crates/` and `xtask/` for frame-time or
/// step-time tests that divide an elapsed wall-clock total by a frame/step
/// count and assert on the resulting average instead of raw per-frame p99/max.
pub fn scan_workspace_averaged_frame_time_tests(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_averaged_frame_time_tests_in_source(&rel, &text));
    }
    Ok(out)
}

/// Scans one Rust source file's text and returns every `#[test]` function that
/// asserts on an averaged frame/step duration (elapsed total divided by a
/// frame or step count).
pub fn scan_averaged_frame_time_tests_in_source(file: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_test_fn(text, |_attrs, name, body| {
        if body_asserts_averaged_frame_time(body) {
            out.push(format!("{file} :: {name}"));
        }
    });
    out
}

fn body_uses_timing(body: &str) -> bool {
    let code = strip_line_comments(body);
    code.contains("Instant::now(")
        || code.contains("CpuStopwatch::start(")
        || code.contains("measure_interleaved_ratio(")
        || code.contains("measure_step_cost_ratio(")
        || code.contains("FramePacingStats::record(")
        || code.contains("frame_costs(")
}

fn body_asserts_averaged_frame_time(body: &str) -> bool {
    let code = strip_line_comments(body);
    if !body_asserts_fixed_wall_clock(&code) {
        return false;
    }
    let compact: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let divides_elapsed = compact.contains(".elapsed()")
        && [
            "/ f64::from(frames)",
            "/ frames as f64",
            "/ (frames as f64)",
            "/ FRAMES as f64",
            "/ (FRAMES as f64)",
            "/ f64::from(steps)",
            "/ steps as f64",
            "/ (steps as f64)",
            "/ STEPS as f64",
            "/ (STEPS as f64)",
            "/ count as f64",
            "/ n as f64",
        ]
        .iter()
        .any(|pat| compact.contains(pat));
    let asserts_avg_var = compact.contains("assert!(")
        && (compact.contains("avg_ms")
            || compact.contains("mean_ms")
            || compact.contains("average_ms"));
    divides_elapsed || asserts_avg_var
}

fn body_uses_ratio_harness(body: &str) -> bool {
    let code = strip_line_comments(body);
    code.contains("measure_interleaved_ratio(")
        || code.contains("measure_step_cost_ratio(")
        || code.contains("check_ratio_budget(")
        || code.contains("check_step_cost_ratio(")
        || code.contains("p99_ratio(")
}

fn body_asserts_fixed_wall_clock(body: &str) -> bool {
    let code = strip_line_comments(body);
    if !(code.contains("Instant::now(") || code.contains(".elapsed()")) {
        return false;
    }
    // Any assertion comparing a wall-clock variable against a numeric literal
    // (rather than `> 0.0` finiteness) indicates an absolute wall-clock limit.
    let compact: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = compact.as_str();
    while let Some(pos) = rest.find("assert!(") {
        let after = &rest[pos + "assert!(".len()..];
        let end = after.find(';').unwrap_or(after.len());
        let expr = &after[..end];
        let mentions_time_var = [
            "ms <=",
            "ms <",
            "elapsed_ms <=",
            "elapsed_ms <",
            "per_step_ms <=",
            "per_frame_ms <=",
            "avg_ms <=",
            "best_ms <=",
            "projected_1000_s <=",
            "elapsed <=",
            "budget_ms",
            "BUDGET_MS",
        ]
        .iter()
        .any(|pat| expr.contains(pat));
        if mentions_time_var {
            return true;
        }
        rest = after;
    }
    false
}
