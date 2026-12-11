use crate::repo_root;
use crate::timing_budget::{
    find_absolute_ms_regression_guards, find_uninventoried_timing_tests,
    scan_timing_tests_in_source, scan_workspace_timing_tests, InventoryEntry, ScannedTimingTest,
    TimingKind, TIMING_TEST_INVENTORY,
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
