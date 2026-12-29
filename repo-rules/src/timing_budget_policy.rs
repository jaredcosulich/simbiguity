//! Policy validators comparing scanned workspace timing tests against per-crate
//! `timing-inventory.toml` declarations.

use crate::timing_budget::ScannedTimingTest;
use crate::timing_inventory::{inventory_path_for_source, InventoryEntry, TimingKind};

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

/// Returns `true` when `found` carries the ignore tag expected for a
/// `SameRunRatio` inventory entry (`same_run_ratio`, or `xtask_perf` for tests
/// already isolated in `xtask/`).
pub(crate) fn has_valid_same_run_ratio_ignore(file: &str, found: &ScannedTimingTest) -> bool {
    found.ignored_same_run_ratio || (file.starts_with("xtask/") && found.ignored_xtask_perf)
}

/// Returns a violation description when a `SameRunRatio` inventory entry lacks
/// its serial ignore tag or carries `#[ignore = "realtime_budget"]` instead.
pub(crate) fn same_run_ratio_ignore_violation(
    entry: &InventoryEntry,
    found: &ScannedTimingTest,
) -> Option<String> {
    if found.ignored_realtime_budget {
        Some(format!(
            "{} :: {} is a SameRunRatio regression guard and should carry #[ignore = \"same_run_ratio\"], not #[ignore = \"realtime_budget\"]",
            entry.file, entry.test
        ))
    } else if !has_valid_same_run_ratio_ignore(&entry.file, found) {
        Some(format!(
            "{} :: {} is a SameRunRatio regression guard and must carry #[ignore = \"same_run_ratio\"] for serial execution",
            entry.file, entry.test
        ))
    } else {
        None
    }
}

/// Reports every `SameRunRatio` inventory entry whose test is not ignored with
/// `#[ignore = "same_run_ratio"]` (or `#[ignore = "xtask_perf"]` in `xtask/`),
/// or that carries `#[ignore = "realtime_budget"]` instead.
pub fn find_unignored_same_run_ratio_tests(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut violations = Vec::new();
    for entry in inventory {
        if entry.kind != TimingKind::SameRunRatio {
            continue;
        }
        let Some(found) = scanned
            .iter()
            .find(|s| s.file == entry.file && s.test == entry.test)
        else {
            continue;
        };
        if let Some(msg) = same_run_ratio_ignore_violation(entry, found) {
            violations.push(msg);
        }
    }
    violations
}

/// Reports every test that invokes a ratio timing helper (`check_ratio_budget`,
/// `measure_interleaved_ratio`, `measure_step_cost_ratio`,
/// `check_step_cost_ratio`, or `p99_ratio`) without a matching entry in
/// `inventory`.
pub fn find_uninventoried_ratio_helper_callers(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut issues = Vec::new();
    for found in scanned.iter().filter(|s| s.uses_ratio_harness) {
        let matched = inventory
            .iter()
            .any(|e| e.file == found.file && e.test == found.test);
        if !matched {
            issues.push(format!(
                "uninventoried ratio helper caller: {} :: {} (add an entry to {})",
                found.file,
                found.test,
                inventory_path_for_source(&found.file)
            ));
        }
    }
    issues
}

/// Reports every regression guard that still asserts fixed wall-clock ms/s
/// instead of a same-run ratio, and every real-time budget or same-run ratio
/// guard missing its serial ignore attribute.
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
                if let Some(msg) = same_run_ratio_ignore_violation(entry, found) {
                    violations.push(msg);
                }
            }
            TimingKind::RealtimeBudget => {
                if !found.ignored_realtime_budget {
                    violations.push(format!(
                        "{} :: {} is a RealtimeBudget and must carry #[ignore = \"realtime_budget\"] for serial execution",
                        entry.file, entry.test
                    ));
                }
                if found.ignored_same_run_ratio {
                    violations.push(format!(
                        "{} :: {} is a RealtimeBudget and should not be #[ignore = \"same_run_ratio\"]",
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
