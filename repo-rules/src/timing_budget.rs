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
//!   Must never assert fixed wall-clock milliseconds, and must carry
//!   `#[ignore = "same_run_ratio"]` (or `#[ignore = "xtask_perf"]` in `xtask/`)
//!   so parallel workspace test runs cannot contend with it.
//! - [`TimingKind::PrintOnly`]: records timings for diagnostics without a
//!   timing assertion.
//! - [`TimingKind::ClockUnitTest`]: tests a timing/clock helper itself.

use std::path::Path;

pub use crate::timing_budget_policy::{
    find_absolute_ms_regression_guards, find_unignored_same_run_ratio_tests,
    find_uninventoried_ratio_helper_callers, find_uninventoried_timing_tests,
};
#[cfg(test)]
pub(crate) use crate::timing_budget_policy::{
    has_valid_same_run_ratio_ignore, same_run_ratio_ignore_violation,
};
use crate::timing_budget_scan::strip_line_comments;
pub(crate) use crate::timing_budget_scan::{collect_workspace_rs_sources, for_each_test_fn};
pub use crate::timing_inventory::{
    inventory_path_for_source, load_workspace_timing_inventory, parse_timing_inventory,
    InventoryEntry, TimingKind,
};

/// One timing test discovered by scanning Rust source files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScannedTimingTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// True if the test carries `#[ignore = "realtime_budget"]`.
    pub ignored_realtime_budget: bool,
    /// True if the test carries `#[ignore = "same_run_ratio"]`.
    pub ignored_same_run_ratio: bool,
    /// True if the test carries `#[ignore = "xtask_perf"]`.
    pub ignored_xtask_perf: bool,
    /// True if the test body invokes a same-run ratio helper.
    pub uses_ratio_harness: bool,
    /// True if the test body asserts directly on a fixed wall-clock duration.
    pub asserts_fixed_wall_clock: bool,
}

impl ScannedTimingTest {
    /// Returns `true` when this test belongs to the serial `realtime-budget`
    /// runner (`#[ignore = "realtime_budget"]` or `#[ignore = "same_run_ratio"]`).
    pub fn runs_in_serial_budget_runner(&self) -> bool {
        self.ignored_realtime_budget || self.ignored_same_run_ratio
    }
}

/// Returns `true` when any collected attribute carries `ignore` with `tag`.
pub(crate) fn has_ignore_tag(attrs: &[&str], tag: &str) -> bool {
    attrs
        .iter()
        .any(|a| a.contains("ignore") && a.contains(tag))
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
            out.push(ScannedTimingTest {
                file: file.to_string(),
                test: name,
                ignored_realtime_budget: has_ignore_tag(attrs, "realtime_budget"),
                ignored_same_run_ratio: has_ignore_tag(attrs, "same_run_ratio"),
                ignored_xtask_perf: has_ignore_tag(attrs, "xtask_perf"),
                uses_ratio_harness: body_uses_ratio_harness(body),
                asserts_fixed_wall_clock: body_asserts_fixed_wall_clock(body),
            });
        }
    });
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
        || code.contains("check_ratio_budget(")
        || code.contains("check_step_cost_ratio(")
        || code.contains("FramePacingStats::record(")
        || code.contains("frame_costs(")
        || code.contains("frame_costs::<")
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
