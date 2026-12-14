use std::process::Command;

use crate::realtime_budget_gate::{audit_workspace_realtime_budget_gates, realtime_budget_crates};
use crate::realtime_budget_proof::{count_timing_failures_in_ten_run_proof, TEN_RUN_PROOF_PATH};
use crate::repo_root;
use crate::timing_budget::{
    find_absolute_ms_regression_guards, find_uninventoried_timing_tests,
    scan_averaged_frame_time_tests_in_source, scan_timing_tests_in_source,
    scan_workspace_averaged_frame_time_tests, scan_workspace_timing_tests, InventoryEntry,
    ScannedTimingTest, TimingKind, TIMING_TEST_INVENTORY,
};

/// `scan_timing_tests_in_source` detects wall-clock, ratio-harness, and
/// `#[ignore = "realtime_budget"]` tests while skipping unrelated unit tests.
#[test]
fn scanner_classifies_ratio_realtime_and_plain_tests() {
    let src = r#"
/// Plain unit test with no timing calls.
#[test]
fn pure_math() {
    assert_eq!(2 + 2, 4);
}

/// Real-time 60 fps test.
#[test]
#[ignore = "realtime_budget"]
fn frame_budget() {
    let t = std::time::Instant::now();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(ms <= 16.7);
}

/// Same-run ratio test.
#[test]
fn ratio_guard() {
    let m = simbiguity_core::timing::measure_interleaved_ratio(5, || {}, || {});
    simbiguity_core::timing::check_ratio_budget(&m, 2.0, true, "demo").unwrap();
}
"#;
    let found = scan_timing_tests_in_source("crates/demo/src/lib.rs", src);
    assert_eq!(
        found,
        vec![
            ScannedTimingTest {
                file: "crates/demo/src/lib.rs".into(),
                test: "frame_budget".into(),
                ignored_realtime_budget: true,
                uses_ratio_harness: false,
                asserts_fixed_wall_clock: true,
            },
            ScannedTimingTest {
                file: "crates/demo/src/lib.rs".into(),
                test: "ratio_guard".into(),
                ignored_realtime_budget: false,
                uses_ratio_harness: true,
                asserts_fixed_wall_clock: false,
            },
        ]
    );
}

/// `find_uninventoried_timing_tests` flags both missing inventory entries and
/// stale entries that no longer match any scanned test.
#[test]
fn inventory_checker_flags_missing_and_stale_entries() {
    let scanned = vec![ScannedTimingTest {
        file: "crates/a/src/lib.rs".into(),
        test: "extra_timing_test".into(),
        ignored_realtime_budget: false,
        uses_ratio_harness: true,
        asserts_fixed_wall_clock: false,
    }];
    let inventory = [InventoryEntry {
        file: "crates/b/src/lib.rs",
        test: "deleted_timing_test",
        kind: TimingKind::SameRunRatio,
        guards: "old test",
    }];
    let issues = find_uninventoried_timing_tests(&scanned, &inventory);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(issues[0].contains("extra_timing_test"));
    assert!(issues[1].contains("deleted_timing_test"));
}

/// `find_absolute_ms_regression_guards` catches fixed-ms regression guards,
/// ratio guards missing a ratio harness, and real-time budgets missing
/// `#[ignore = "realtime_budget"]`.
#[test]
fn regression_guard_checker_catches_fixed_ms_and_unignored_realtime_tests() {
    let scanned = vec![
        ScannedTimingTest {
            file: "crates/a/src/lib.rs".into(),
            test: "bad_regression".into(),
            ignored_realtime_budget: false,
            uses_ratio_harness: false,
            asserts_fixed_wall_clock: true,
        },
        ScannedTimingTest {
            file: "crates/b/src/lib.rs".into(),
            test: "unignored_realtime".into(),
            ignored_realtime_budget: false,
            uses_ratio_harness: false,
            asserts_fixed_wall_clock: true,
        },
    ];
    let inventory = [
        InventoryEntry {
            file: "crates/a/src/lib.rs",
            test: "bad_regression",
            kind: TimingKind::SameRunRatio,
            guards: "regression guard",
        },
        InventoryEntry {
            file: "crates/b/src/lib.rs",
            test: "unignored_realtime",
            kind: TimingKind::RealtimeBudget,
            guards: "60 fps frame budget",
        },
    ];
    let violations = find_absolute_ms_regression_guards(&scanned, &inventory);
    assert_eq!(violations.len(), 3, "{violations:?}");
    assert!(violations
        .iter()
        .any(|v| v.contains("bad_regression") && v.contains("fixed wall-clock")));
    assert!(violations
        .iter()
        .any(|v| v.contains("unignored_realtime") && v.contains("realtime_budget")));
}

/// Required acceptance test (`timing_tests_inventoried == 0`): every timing
/// test in `crates/` and `xtask/` is classified in `TIMING_TEST_INVENTORY`,
/// with zero uninventoried tests and zero stale inventory entries.
#[test]
fn timing_tests_inventoried() {
    let scanned =
        scan_workspace_timing_tests(&repo_root()).expect("workspace sources are readable");
    let issues = find_uninventoried_timing_tests(&scanned, TIMING_TEST_INVENTORY);
    assert_eq!(
        issues.len(),
        0,
        "timing test inventory out of sync:\n  {}",
        issues.join("\n  ")
    );
}

/// Required acceptance test (`absolute_ms_regression_guards == 0`): zero
/// regression guards assert fixed milliseconds instead of a same-run ratio,
/// and every absolute real-time budget is isolated in the serial
/// `realtime_budget` test group.
#[test]
fn absolute_ms_regression_guards() {
    let scanned =
        scan_workspace_timing_tests(&repo_root()).expect("workspace sources are readable");
    let violations = find_absolute_ms_regression_guards(&scanned, TIMING_TEST_INVENTORY);
    assert_eq!(
        violations.len(),
        0,
        "timing test policy violations:\n  {}",
        violations.join("\n  ")
    );
}

/// Required acceptance test (`realtime_budgets_run_in_ci_and_editor == 1`):
/// whenever at least one `#[ignore = "realtime_budget"]` test exists, CI
/// (`.github/workflows/ci.yml`), `scripts/check-all.sh` (after parallel tests),
/// and a `.codeyam/editor.json` test runner all execute every discovered
/// real-time budget crate serially (`--ignored --test-threads=1`).
#[test]
fn realtime_budgets_run_in_ci_and_editor() {
    let root = repo_root();
    let script = root.join("scripts/check-realtime-budgets.sh");
    let syntax = Command::new("sh")
        .arg("-n")
        .arg(&script)
        .output()
        .expect("sh -n should execute on scripts/check-realtime-budgets.sh");
    assert!(
        syntax.status.success(),
        "scripts/check-realtime-budgets.sh failed sh -n: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let (realtime_count, uncovered) = audit_workspace_realtime_budget_gates(&root)
        .expect("workspace real-time budget gates must be readable");
    assert!(
        realtime_count > 0,
        "expected at least one #[ignore = \"realtime_budget\"] test in the workspace"
    );
    let crates = realtime_budget_crates(&root).expect("realtime budget crates should resolve");
    assert!(
        !crates.is_empty(),
        "dynamic realtime_budget crate discovery must return at least one crate"
    );
    let all_covered = usize::from(uncovered.is_empty());
    assert_eq!(
        all_covered,
        1,
        "realtime_budget tests missing serial CI/check-all/editor gate:\n  {}",
        uncovered.join("\n  ")
    );
}

/// Required acceptance test (`ignored_realtime_tests_without_a_runner == 0`):
/// zero `#[ignore = "realtime_budget"]` tests lack a serial runner across CI,
/// `scripts/check-all.sh`, and `.codeyam/editor.json`.
#[test]
fn ignored_realtime_tests_without_a_runner() {
    let (_, uncovered) = audit_workspace_realtime_budget_gates(&repo_root())
        .expect("workspace real-time budget gates must be readable");
    assert_eq!(
        uncovered.len(),
        0,
        "ignored realtime_budget tests without a serial runner:\n  {}",
        uncovered.join("\n  ")
    );
}

/// Required acceptance test (`timing_failures_in_10_runs == 0`): verifies the
/// recorded 10-run proof (`docs/realtime-budget-10-run-proof.md`, 5 parallel +
/// 5 loaded runs alongside `scripts/build-site.sh`, each followed by the serial
/// `realtime_budget` step) reports zero timing failures and every one of the 6
/// real-time budgets stayed within its unloosened limit.
#[test]
fn timing_failures_in_10_runs() {
    let report_path = repo_root().join(TEN_RUN_PROOF_PATH);
    let report = std::fs::read_to_string(&report_path)
        .expect("docs/realtime-budget-10-run-proof.md must exist and be readable");
    let failures = count_timing_failures_in_ten_run_proof(&report)
        .expect("10-run proof report must record 5 parallel, 5 loaded, and all 6 budgets");
    assert_eq!(
        failures, 0,
        "expected 0 timing failures across 10 runs (5 parallel + 5 loaded), found {failures}"
    );
}

/// `scan_averaged_frame_time_tests_in_source` flags tests that divide an
/// elapsed total by frame/step counts or assert on `avg_ms`, while ignoring
/// raw per-frame `FramePacingStats` tests, print-only averaged diagnostics,
/// and non-timing unit tests.
#[test]
fn averaged_frame_time_scanner_catches_averages_and_allows_raw_pacing() {
    let src = r#"
/// Averaged frame-time test over 20 frames.
#[test]
#[ignore = "realtime_budget"]
fn averaged_frames() {
    let frames = 20u32;
    let start = std::time::Instant::now();
    let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
    assert!(ms <= 16.7);
}

/// Averaged step-time test over 30 steps.
#[test]
#[ignore = "realtime_budget"]
fn averaged_steps() {
    let steps = 30usize;
    let start = std::time::Instant::now();
    let ms = start.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    assert!(ms < 250.0);
}

/// Raw per-frame pacing test using FramePacingStats.
#[test]
#[ignore = "realtime_budget"]
fn raw_pacing_ok() {
    let stats = simbiguity_core::timing::FramePacingStats::record(120, |_| {});
    stats.check_budget(16.7, true, "ok").unwrap();
}

/// Print-only averaged timing diagnostic with no assertion.
#[test]
fn print_only_diagnostic() {
    let steps = 100usize;
    let start = std::time::Instant::now();
    let per_step_ms = start.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    println!("{per_step_ms:.3}");
}
"#;
    let found = scan_averaged_frame_time_tests_in_source("crates/demo/src/lib.rs", src);
    assert_eq!(
        found,
        vec![
            "crates/demo/src/lib.rs :: averaged_frames".to_string(),
            "crates/demo/src/lib.rs :: averaged_steps".to_string(),
        ]
    );
}

/// Required acceptance test (`averaged_frame_time_tests == 0`): zero
/// frame-time or step-time tests in the workspace assert on an averaged
/// wall-clock duration instead of raw per-frame p99 and max.
#[test]
fn averaged_frame_time_tests() {
    let found = scan_workspace_averaged_frame_time_tests(&repo_root())
        .expect("workspace sources are readable");
    assert_eq!(
        found.len(),
        0,
        "frame-time tests still asserting on an average:\n  {}",
        found.join("\n  ")
    );
}
