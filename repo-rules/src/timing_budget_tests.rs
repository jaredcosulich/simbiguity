use std::process::Command;

use crate::realtime_budget_gate::{audit_workspace_realtime_budget_gates, realtime_budget_crates};
use crate::realtime_budget_proof::{count_timing_failures_in_ten_run_proof, TEN_RUN_PROOF_PATH};
use crate::repo_root;
use crate::timing_budget::{
    find_absolute_ms_regression_guards, find_unignored_same_run_ratio_tests,
    find_uninventoried_ratio_helper_callers, find_uninventoried_timing_tests, has_ignore_tag,
    has_valid_same_run_ratio_ignore, inventory_path_for_source, load_workspace_timing_inventory,
    parse_timing_inventory, same_run_ratio_ignore_violation,
    scan_averaged_frame_time_tests_in_source, scan_timing_tests_in_source,
    scan_workspace_averaged_frame_time_tests, scan_workspace_timing_tests, InventoryEntry,
    ScannedTimingTest, TimingKind,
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
#[ignore = "same_run_ratio"]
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
                ignored_same_run_ratio: false,
                ignored_xtask_perf: false,
                uses_ratio_harness: false,
                asserts_fixed_wall_clock: true,
            },
            ScannedTimingTest {
                file: "crates/demo/src/lib.rs".into(),
                test: "ratio_guard".into(),
                ignored_realtime_budget: false,
                ignored_same_run_ratio: true,
                ignored_xtask_perf: false,
                uses_ratio_harness: true,
                asserts_fixed_wall_clock: false,
            },
        ]
    );

    let generic_walk = r#"
/// Generic walk-path ratio test.
#[test]
#[ignore = "xtask_perf"]
fn mechanisms_walk_p99_frame_ratio() {
    let costs = frame_costs::<Mechanisms>(3).unwrap();
    assert!(p99_ratio(&costs) <= P99_RATIO_BUDGET);
}
"#;
    let generic_found = scan_timing_tests_in_source("xtask/src/walk_path.rs", generic_walk);
    assert_eq!(
        generic_found,
        vec![ScannedTimingTest {
            file: "xtask/src/walk_path.rs".into(),
            test: "mechanisms_walk_p99_frame_ratio".into(),
            ignored_realtime_budget: false,
            ignored_same_run_ratio: false,
            ignored_xtask_perf: true,
            uses_ratio_harness: true,
            asserts_fixed_wall_clock: false,
        }]
    );
}

/// `find_uninventoried_timing_tests` flags both missing inventory entries and
/// stale entries that no longer match any scanned test.
#[test]
fn inventory_checker_flags_missing_and_stale_entries() {
    let scanned = vec![ScannedTimingTest {
        file: "crates/a/src/lib.rs".into(),
        test: "extra_timing_test".into(),
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    }];
    let inventory = [InventoryEntry {
        file: "crates/b/src/lib.rs".into(),
        test: "deleted_timing_test".into(),
        kind: TimingKind::SameRunRatio,
        guards: "old test".into(),
    }];
    let issues = find_uninventoried_timing_tests(&scanned, &inventory);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(issues[0].contains("extra_timing_test"));
    assert!(issues[0].contains("crates/a/timing-inventory.toml"));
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
            asserts_fixed_wall_clock: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/b/src/lib.rs".into(),
            test: "unignored_realtime".into(),
            asserts_fixed_wall_clock: true,
            ..ScannedTimingTest::default()
        },
    ];
    let inventory = [
        InventoryEntry {
            file: "crates/a/src/lib.rs".into(),
            test: "bad_regression".into(),
            kind: TimingKind::SameRunRatio,
            guards: "regression guard".into(),
        },
        InventoryEntry {
            file: "crates/b/src/lib.rs".into(),
            test: "unignored_realtime".into(),
            kind: TimingKind::RealtimeBudget,
            guards: "60 fps frame budget".into(),
        },
    ];
    let violations = find_absolute_ms_regression_guards(&scanned, &inventory);
    assert_eq!(violations.len(), 4, "{violations:?}");
    assert!(violations
        .iter()
        .any(|v| v.contains("bad_regression") && v.contains("fixed wall-clock")));
    assert!(violations
        .iter()
        .any(|v| v.contains("unignored_realtime") && v.contains("realtime_budget")));
}

/// Required acceptance test (`timing_tests_inventoried == 0`): every timing
/// test in `crates/` and `xtask/` is classified in its crate's
/// `timing-inventory.toml`, with zero uninventoried tests and zero stale
/// inventory entries.
#[test]
fn timing_tests_inventoried() {
    let root = repo_root();
    let scanned = scan_workspace_timing_tests(&root).expect("workspace sources are readable");
    let inventory =
        load_workspace_timing_inventory(&root).expect("timing-inventory.toml files are readable");
    let issues = find_uninventoried_timing_tests(&scanned, &inventory);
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
    let root = repo_root();
    let scanned = scan_workspace_timing_tests(&root).expect("workspace sources are readable");
    let inventory =
        load_workspace_timing_inventory(&root).expect("timing-inventory.toml files are readable");
    let violations = find_absolute_ms_regression_guards(&scanned, &inventory);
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

/// `TimingKind::parse` accepts canonical PascalCase and snake_case spellings,
/// round-trips with `as_str`, and rejects unknown variants.
#[test]
fn timing_kind_parse_and_as_str_round_trip() {
    for (kind, snake) in [
        (TimingKind::RealtimeBudget, "realtime_budget"),
        (TimingKind::SameRunRatio, "same_run_ratio"),
        (TimingKind::PrintOnly, "print_only"),
        (TimingKind::ClockUnitTest, "clock_unit_test"),
    ] {
        assert_eq!(TimingKind::parse(kind.as_str()).unwrap(), kind);
        assert_eq!(TimingKind::parse(snake).unwrap(), kind);
    }
    assert!(TimingKind::parse("bogus")
        .unwrap_err()
        .contains("unknown timing kind"));
}

/// `inventory_path_for_source` maps crate and xtask source paths to their
/// owning per-crate `timing-inventory.toml` path.
#[test]
fn inventory_path_for_source_maps_crates_and_xtask() {
    assert_eq!(
        inventory_path_for_source("crates/simbiguity-wind/src/lib.rs"),
        "crates/simbiguity-wind/timing-inventory.toml"
    );
    assert_eq!(
        inventory_path_for_source("crates\\simbiguity-lava\\tests\\budget.rs"),
        "crates/simbiguity-lava/timing-inventory.toml"
    );
    assert_eq!(
        inventory_path_for_source("xtask/src/cpu_clock.rs"),
        "xtask/timing-inventory.toml"
    );
    assert_eq!(
        inventory_path_for_source("other/lib.rs"),
        "timing-inventory.toml"
    );
}

/// `parse_timing_inventory` prefixes crate-relative paths, preserves already
/// prefixed paths, and reports syntax, unknown-key, and missing-field errors.
#[test]
fn parse_timing_inventory_prefixes_paths_and_rejects_errors() {
    let valid = r#"
# Crate timing inventory
[[entry]]
file = "src/lib.rs"
test = "step_ratio"
kind = "SameRunRatio"
guards = "Step cost ratio"

[[entry]]
file = "crates/simbiguity-demo/tests/frame.rs"
test = "frame_budget"
kind = "realtime_budget"
guards = "60 fps frame target"
"#;
    let parsed = parse_timing_inventory("crates/simbiguity-demo", valid).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].file, "crates/simbiguity-demo/src/lib.rs");
    assert_eq!(parsed[0].kind, TimingKind::SameRunRatio);
    assert_eq!(parsed[1].file, "crates/simbiguity-demo/tests/frame.rs");
    assert_eq!(parsed[1].kind, TimingKind::RealtimeBudget);

    assert!(parse_timing_inventory("xtask", "file = \"src/a.rs\"\n")
        .unwrap_err()
        .contains("before the first [[entry]]"));
    assert!(
        parse_timing_inventory("xtask", "[[entry]]\nbogus = \"x\"\n")
            .unwrap_err()
            .contains("unknown key")
    );
    assert!(
        parse_timing_inventory("xtask", "[[entry]]\nfile = \"src/a.rs\"\n")
            .unwrap_err()
            .contains("missing `test`")
    );
}

/// `load_workspace_timing_inventory` loads entries across multiple crate
/// `timing-inventory.toml` files and `xtask/timing-inventory.toml`, and
/// `find_uninventoried_timing_tests` names the crate's `timing-inventory.toml`.
#[test]
fn load_workspace_timing_inventory_aggregates_per_crate_files() {
    let root = std::env::temp_dir().join(format!("repo-rules-timing-inv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("crates/simbiguity-alpha")).unwrap();
    std::fs::create_dir_all(root.join("xtask")).unwrap();

    std::fs::write(
        root.join("crates/simbiguity-alpha/timing-inventory.toml"),
        "[[entry]]\nfile = \"src/lib.rs\"\ntest = \"alpha_ratio\"\nkind = \"SameRunRatio\"\nguards = \"Alpha step\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("xtask/timing-inventory.toml"),
        "[[entry]]\nfile = \"src/cpu_clock.rs\"\ntest = \"clock_test\"\nkind = \"ClockUnitTest\"\nguards = \"Clock helper\"\n",
    )
    .unwrap();

    let entries = load_workspace_timing_inventory(&root).expect("inventory loads");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].file, "crates/simbiguity-alpha/src/lib.rs");
    assert_eq!(entries[1].file, "xtask/src/cpu_clock.rs");

    let missing_test = ScannedTimingTest {
        file: "crates/simbiguity-alpha/src/lib.rs".to_string(),
        test: "new_unlisted_test".to_string(),
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    let issues = find_uninventoried_timing_tests(&[missing_test], &entries);
    assert!(
        issues
            .iter()
            .any(|m| m.contains("crates/simbiguity-alpha/timing-inventory.toml")),
        "expected crate timing-inventory.toml hint, got: {issues:?}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `scan_timing_tests_in_source` ignores timing helper names inside raw string
/// literals so parser tests holding source fixtures are not flagged as
/// uninventoried timing tests.
#[test]
fn scanner_ignores_timing_calls_inside_raw_string_fixtures() {
    let src = concat!(
        "/// Parser unit test with a timing-code fixture string.\n",
        "#[test]\n",
        "fn parses_timing_fixture() {\n",
        "    let fixture = r#\"\n",
        "fn sample() { let _ = measure_step_cost_ratio(&mut x, 5); }\n",
        "\"#;\n",
        "    assert!(fixture.contains(\"measure_step_cost_ratio\"));\n",
        "}\n",
    );
    let found = scan_timing_tests_in_source("xtask/src/timing_survey.rs", src);
    assert!(found.is_empty(), "expected no timing tests, got: {found:?}");
}

/// `ScannedTimingTest::runs_in_serial_budget_runner` selects only tests tagged
/// with `realtime_budget` or `same_run_ratio`, excluding `xtask_perf` and
/// default-run timing tests.
#[test]
fn scanned_timing_test_runs_in_serial_budget_runner_matches_serial_tags_only() {
    let default_run = ScannedTimingTest::default();
    assert!(!default_run.runs_in_serial_budget_runner());

    let realtime = ScannedTimingTest {
        ignored_realtime_budget: true,
        ..ScannedTimingTest::default()
    };
    assert!(realtime.runs_in_serial_budget_runner());

    let ratio = ScannedTimingTest {
        ignored_same_run_ratio: true,
        ..ScannedTimingTest::default()
    };
    assert!(ratio.runs_in_serial_budget_runner());

    let xtask_perf = ScannedTimingTest {
        ignored_xtask_perf: true,
        ..ScannedTimingTest::default()
    };
    assert!(!xtask_perf.runs_in_serial_budget_runner());

    let both = ScannedTimingTest {
        ignored_realtime_budget: true,
        ignored_same_run_ratio: true,
        ..ScannedTimingTest::default()
    };
    assert!(both.runs_in_serial_budget_runner());
}

/// `has_ignore_tag` returns true only when an attribute contains both `ignore`
/// and the requested tag string, rejecting unrelated attributes and empty lists.
#[test]
fn has_ignore_tag_matches_ignore_attribute_and_tag_only() {
    assert!(!has_ignore_tag(&[], "same_run_ratio"));
    assert!(has_ignore_tag(
        &["#[ignore = \"same_run_ratio\"]"],
        "same_run_ratio"
    ));
    assert!(!has_ignore_tag(
        &["#[ignore = \"realtime_budget\"]"],
        "same_run_ratio"
    ));
    assert!(!has_ignore_tag(
        &["#[cfg(feature = \"same_run_ratio\")]"],
        "same_run_ratio"
    ));
    assert!(has_ignore_tag(
        &["#[allow(dead_code)]", "#[ignore = \"xtask_perf\"]"],
        "xtask_perf"
    ));
}

/// `has_valid_same_run_ratio_ignore` and `same_run_ratio_ignore_violation`
/// accept `same_run_ratio` everywhere, accept `xtask_perf` only under `xtask/`,
/// and flag missing ignore attributes or `realtime_budget` mis-tagging.
#[test]
fn same_run_ratio_ignore_violation_enforces_tag_and_xtask_perf_exception() {
    let crate_entry = InventoryEntry {
        file: "crates/simbiguity-demo/src/lib.rs".into(),
        test: "demo_ratio".into(),
        kind: TimingKind::SameRunRatio,
        guards: "demo".into(),
    };
    let xtask_entry = InventoryEntry {
        file: "xtask/src/walk_path.rs".into(),
        test: "walk_ratio".into(),
        kind: TimingKind::SameRunRatio,
        guards: "walk".into(),
    };

    let ok_ratio = ScannedTimingTest {
        file: crate_entry.file.clone(),
        test: crate_entry.test.clone(),
        ignored_same_run_ratio: true,
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    assert!(has_valid_same_run_ratio_ignore(
        &crate_entry.file,
        &ok_ratio
    ));
    assert_eq!(
        same_run_ratio_ignore_violation(&crate_entry, &ok_ratio),
        None
    );

    let ok_xtask = ScannedTimingTest {
        file: xtask_entry.file.clone(),
        test: xtask_entry.test.clone(),
        ignored_xtask_perf: true,
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    assert!(has_valid_same_run_ratio_ignore(
        &xtask_entry.file,
        &ok_xtask
    ));
    assert_eq!(
        same_run_ratio_ignore_violation(&xtask_entry, &ok_xtask),
        None
    );

    let bad_xtask_tag_in_crate = ScannedTimingTest {
        file: crate_entry.file.clone(),
        test: crate_entry.test.clone(),
        ignored_xtask_perf: true,
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    assert!(!has_valid_same_run_ratio_ignore(
        &crate_entry.file,
        &bad_xtask_tag_in_crate
    ));
    assert!(
        same_run_ratio_ignore_violation(&crate_entry, &bad_xtask_tag_in_crate)
            .expect("xtask_perf outside xtask/ must be rejected")
            .contains("same_run_ratio")
    );

    let wrong_realtime = ScannedTimingTest {
        file: crate_entry.file.clone(),
        test: crate_entry.test.clone(),
        ignored_realtime_budget: true,
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    assert!(
        same_run_ratio_ignore_violation(&crate_entry, &wrong_realtime)
            .expect("realtime_budget tag on SameRunRatio must be rejected")
            .contains("not #[ignore = \"realtime_budget\"]")
    );

    let unignored = ScannedTimingTest {
        file: crate_entry.file.clone(),
        test: crate_entry.test.clone(),
        uses_ratio_harness: true,
        ..ScannedTimingTest::default()
    };
    assert!(same_run_ratio_ignore_violation(&crate_entry, &unignored)
        .expect("unignored SameRunRatio must be rejected")
        .contains("serial execution"));
}

/// `find_unignored_same_run_ratio_tests` flags `SameRunRatio` entries missing
/// `#[ignore = "same_run_ratio"]` or mis-tagged `realtime_budget`, while
/// passing properly ignored entries, `xtask_perf` tests under `xtask/`, and
/// non-ratio kinds.
#[test]
fn find_unignored_same_run_ratio_tests_reports_missing_or_wrong_ignore_tags() {
    let scanned = vec![
        ScannedTimingTest {
            file: "crates/a/src/lib.rs".into(),
            test: "ok_ratio".into(),
            ignored_same_run_ratio: true,
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "xtask/src/walk_path.rs".into(),
            test: "xtask_ratio".into(),
            ignored_xtask_perf: true,
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/b/src/lib.rs".into(),
            test: "unignored_ratio".into(),
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/c/src/lib.rs".into(),
            test: "wrong_tag_ratio".into(),
            ignored_realtime_budget: true,
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/d/src/lib.rs".into(),
            test: "helper_unit".into(),
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
    ];
    let inventory = [
        InventoryEntry {
            file: "crates/a/src/lib.rs".into(),
            test: "ok_ratio".into(),
            kind: TimingKind::SameRunRatio,
            guards: "ok".into(),
        },
        InventoryEntry {
            file: "xtask/src/walk_path.rs".into(),
            test: "xtask_ratio".into(),
            kind: TimingKind::SameRunRatio,
            guards: "xtask".into(),
        },
        InventoryEntry {
            file: "crates/b/src/lib.rs".into(),
            test: "unignored_ratio".into(),
            kind: TimingKind::SameRunRatio,
            guards: "missing ignore".into(),
        },
        InventoryEntry {
            file: "crates/c/src/lib.rs".into(),
            test: "wrong_tag_ratio".into(),
            kind: TimingKind::SameRunRatio,
            guards: "wrong tag".into(),
        },
        InventoryEntry {
            file: "crates/d/src/lib.rs".into(),
            test: "helper_unit".into(),
            kind: TimingKind::ClockUnitTest,
            guards: "clock helper".into(),
        },
        InventoryEntry {
            file: "crates/e/src/lib.rs".into(),
            test: "missing_from_scan".into(),
            kind: TimingKind::SameRunRatio,
            guards: "stale".into(),
        },
    ];

    let violations = find_unignored_same_run_ratio_tests(&scanned, &inventory);
    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(violations
        .iter()
        .any(|v| v.contains("unignored_ratio") && v.contains("same_run_ratio")));
    assert!(violations
        .iter()
        .any(|v| v.contains("wrong_tag_ratio") && v.contains("realtime_budget")));
    assert!(find_unignored_same_run_ratio_tests(&[], &[]).is_empty());
}

/// `find_uninventoried_ratio_helper_callers` flags tests calling a ratio
/// helper without an inventory entry, while allowing inventoried `SameRunRatio`
/// and `ClockUnitTest` callers and ignoring non-ratio timing tests.
#[test]
fn find_uninventoried_ratio_helper_callers_flags_only_missing_ratio_callers() {
    let scanned = vec![
        ScannedTimingTest {
            file: "crates/simbiguity-alpha/src/lib.rs".into(),
            test: "unlisted_ratio_caller".into(),
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/simbiguity-alpha/src/lib.rs".into(),
            test: "listed_clock_unit".into(),
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/simbiguity-beta/src/lib.rs".into(),
            test: "non_ratio_timing".into(),
            uses_ratio_harness: false,
            ..ScannedTimingTest::default()
        },
    ];
    let inventory = [InventoryEntry {
        file: "crates/simbiguity-alpha/src/lib.rs".into(),
        test: "listed_clock_unit".into(),
        kind: TimingKind::ClockUnitTest,
        guards: "ratio helper unit test".into(),
    }];

    let issues = find_uninventoried_ratio_helper_callers(&scanned, &inventory);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("unlisted_ratio_caller"));
    assert!(issues[0].contains("crates/simbiguity-alpha/timing-inventory.toml"));
    assert!(find_uninventoried_ratio_helper_callers(&[], &inventory).is_empty());
}

/// Required acceptance test (`same_run_ratio_tests_are_ignored_for_the_serial_runner == 0`):
/// every `SameRunRatio` entry in the workspace timing inventory carries
/// `#[ignore = "same_run_ratio"]` (or `#[ignore = "xtask_perf"]` in `xtask/`)
/// so zero ratio regression tests run in the default parallel `cargo test`.
#[test]
fn same_run_ratio_tests_are_ignored_for_the_serial_runner() {
    let root = repo_root();
    let scanned = scan_workspace_timing_tests(&root).expect("workspace sources are readable");
    let inventory =
        load_workspace_timing_inventory(&root).expect("timing-inventory.toml files are readable");
    let violations = find_unignored_same_run_ratio_tests(&scanned, &inventory);
    assert_eq!(
        violations.len(),
        0,
        "SameRunRatio timing tests left in the default parallel run:\n  {}",
        violations.join("\n  ")
    );
}

/// Required acceptance test (`ratio_helpers_are_only_called_from_inventoried_tests == 0`):
/// every workspace test invoking `check_ratio_budget`, `measure_interleaved_ratio`,
/// `measure_step_cost_ratio`, `check_step_cost_ratio`, or `p99_ratio` is declared
/// in its crate's `timing-inventory.toml`.
#[test]
fn ratio_helpers_are_only_called_from_inventoried_tests() {
    let root = repo_root();
    let scanned = scan_workspace_timing_tests(&root).expect("workspace sources are readable");
    let inventory =
        load_workspace_timing_inventory(&root).expect("timing-inventory.toml files are readable");
    let issues = find_uninventoried_ratio_helper_callers(&scanned, &inventory);
    assert_eq!(
        issues.len(),
        0,
        "ratio timing helper callers missing from timing-inventory.toml:\n  {}",
        issues.join("\n  ")
    );
}
