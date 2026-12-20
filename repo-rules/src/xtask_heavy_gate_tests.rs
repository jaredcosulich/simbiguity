use std::fs;
use std::process::Command;

use super::*;
use crate::json;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

/// `scan_xtask_heavy_tests_in_source` discovers only tests carrying
/// `#[ignore = "xtask_perf"]` or `#[ignore = "xtask_browser"]`, skipping plain
/// tests and other ignore reasons (`realtime_budget`, `reference_convergence`).
#[test]
fn scan_xtask_heavy_tests_in_source_finds_perf_and_browser_only() {
    let src = r#"
#[test]
fn fast_unit_test() {}

#[test]
#[ignore = "reference_convergence"]
fn flagship_reference_has_converged() {}

#[test]
#[ignore = "xtask_perf"]
fn wood_512_simd_speedup() {}

#[ignore = "xtask_browser"]
#[test]
fn browser_bench_repeatability() {}
"#;
    let found = scan_xtask_heavy_tests_in_source("xtask/src/demo.rs", src);
    assert_eq!(
        found,
        vec![
            ScannedXtaskHeavyTest {
                file: "xtask/src/demo.rs".into(),
                test: "wood_512_simd_speedup".into(),
                reason: XTASK_PERF_REASON.into(),
            },
            ScannedXtaskHeavyTest {
                file: "xtask/src/demo.rs".into(),
                test: "browser_bench_repeatability".into(),
                reason: XTASK_BROWSER_REASON.into(),
            },
        ]
    );
    assert!(scan_xtask_heavy_tests_in_source("xtask/src/empty.rs", "").is_empty());
}

/// `scan_workspace_xtask_heavy_tests` discovers both `xtask_perf` and
/// `xtask_browser` tests across `xtask/src/`.
#[test]
fn scan_workspace_xtask_heavy_tests_discovers_perf_and_browser_groups() {
    let found = scan_workspace_xtask_heavy_tests(&repo_root()).unwrap();
    let perf_names: Vec<&str> = found
        .iter()
        .filter(|t| t.reason == XTASK_PERF_REASON)
        .map(|t| t.test.as_str())
        .collect();
    let browser_names: Vec<&str> = found
        .iter()
        .filter(|t| t.reason == XTASK_BROWSER_REASON)
        .map(|t| t.test.as_str())
        .collect();
    assert!(
        perf_names.contains(&"walk_path_p99_frame_ratio"),
        "missing walk_path_p99_frame_ratio in {perf_names:?}"
    );
    assert!(
        perf_names.contains(&"wood_512_simd_speedup"),
        "missing wood_512_simd_speedup in {perf_names:?}"
    );
    assert!(
        browser_names.contains(&"browser_bench_repeatability"),
        "missing browser_bench_repeatability in {browser_names:?}"
    );
    assert!(
        browser_names.contains(&"remeasure_demo_ratio_measures_live_demo_in_chromium"),
        "missing remeasure_demo_ratio_measures_live_demo_in_chromium in {browser_names:?}"
    );
}

/// `find_uncovered_xtask_heavy_tests` pinpoints missing CI jobs, missing
/// `scripts/check-all.sh` stages, missing `.codeyam/editor.json` runners, and
/// non-serial browser runners, passing only when every gate matches its group.
#[test]
fn find_uncovered_xtask_heavy_tests_checks_job_stage_serial_and_editor_gates() {
    let fixture = TempFixtureDir::create("repo-rules-heavy-gates").unwrap();
    let scanned = vec![
        ScannedXtaskHeavyTest {
            file: "xtask/src/simd_tests.rs".into(),
            test: "wood_512_simd_speedup".into(),
            reason: XTASK_PERF_REASON.into(),
        },
        ScannedXtaskHeavyTest {
            file: "xtask/src/browser_bench_tests.rs".into(),
            test: "browser_bench_repeatability".into(),
            reason: XTASK_BROWSER_REASON.into(),
        },
    ];
    let empty_editor = json::parse(r#"{"testRunners": []}"#).unwrap();

    // Missing all gates for both groups
    let missing = find_uncovered_xtask_heavy_tests(
        fixture.path(),
        &scanned,
        "jobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - run: cargo fmt\n",
        "#!/bin/sh\ncargo test --workspace\n",
        &empty_editor,
    )
    .unwrap();
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(missing[0].contains(".github/workflows/ci.yml (rust-tests)"));
    assert!(missing[0].contains("scripts/check-all.sh (rust-tests/all)"));
    assert!(missing[0].contains(".codeyam/editor.json testRunners"));
    assert!(missing[1].contains(".github/workflows/ci.yml (browser, serial)"));
    assert!(missing[1].contains("scripts/check-all.sh (browser/all, serial)"));
    assert!(missing[1].contains(".codeyam/editor.json testRunners (serial)"));

    // Non-serial browser runner is rejected even when the test name matches
    let non_serial_ci = r#"
jobs:
  rust-tests:
    runs-on: ubuntu-latest
    steps:
      - run: cargo test -p xtask -- --ignored --skip browser_bench_repeatability
  browser:
    runs-on: ubuntu-latest
    steps:
      - run: cargo test -p xtask -- --ignored browser_bench_repeatability
"#;
    let non_serial_check_all = r#"#!/bin/sh
run_rust_tests() {
  cargo test --workspace
  cargo test -p xtask -- --ignored --skip browser_bench_repeatability
}
run_browser() {
  cargo test -p xtask -- --ignored browser_bench_repeatability
}
case "${1:-all}" in
  all)
    run_rust_tests
    cargo test -p xtask -- --ignored browser_bench_repeatability
    ;;
  rust-tests) run_rust_tests ;;
  browser) run_browser ;;
esac
"#;
    let non_serial_editor = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "xtask-perf",
                    "command": "cargo test -p xtask -- --ignored --skip browser_bench_repeatability",
                    "sourceFilePatterns": ["xtask/src/simd_tests.rs"],
                    "testFilePatterns": ["xtask/src/simd_tests.rs"]
                },
                {
                    "name": "xtask-browser",
                    "command": "cargo test -p xtask -- --ignored browser_bench_repeatability",
                    "sourceFilePatterns": ["xtask/src/browser_bench_tests.rs"],
                    "testFilePatterns": ["xtask/src/browser_bench_tests.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    let serial_issues = find_uncovered_xtask_heavy_tests(
        fixture.path(),
        &scanned,
        non_serial_ci,
        non_serial_check_all,
        &non_serial_editor,
    )
    .unwrap();
    assert_eq!(serial_issues.len(), 1, "{serial_issues:?}");
    assert!(serial_issues[0].contains("browser_bench_repeatability"));

    // Fully covered (serial browser + perf in rust-tests) passes cleanly
    let full_ci = r#"
jobs:
  rust-tests:
    runs-on: ubuntu-latest
    steps:
      - run: cargo test -p xtask -- --ignored --skip browser_bench_repeatability
  browser:
    runs-on: ubuntu-latest
    steps:
      - run: cargo test -p xtask -- --ignored --test-threads=1 browser_bench_repeatability
"#;
    let full_check_all = r#"#!/bin/sh
run_rust_tests() {
  cargo test --workspace
  cargo test -p xtask -- --ignored --skip browser_bench_repeatability
}
run_browser() {
  cargo test -p xtask -- --ignored --test-threads=1 browser_bench_repeatability
}
case "${1:-all}" in
  all)
    run_rust_tests
    cargo test -p xtask -- --ignored --test-threads=1 browser_bench_repeatability
    ;;
  rust-tests) run_rust_tests ;;
  browser) run_browser ;;
esac
"#;
    let full_editor = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "xtask-perf",
                    "command": "cargo test -p xtask -- --ignored --skip browser_bench_repeatability",
                    "sourceFilePatterns": ["xtask/src/simd_tests.rs"],
                    "testFilePatterns": ["xtask/src/simd_tests.rs"]
                },
                {
                    "name": "xtask-browser",
                    "command": "cargo test -p xtask -- --ignored --test-threads=1 browser_bench_repeatability",
                    "sourceFilePatterns": ["xtask/src/browser_bench_tests.rs"],
                    "testFilePatterns": ["xtask/src/browser_bench_tests.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    let covered = find_uncovered_xtask_heavy_tests(
        fixture.path(),
        &scanned,
        full_ci,
        full_check_all,
        &full_editor,
    )
    .unwrap();
    assert!(covered.is_empty(), "{covered:?}");
}

/// `find_perf_runner_leaks` flags any `xtask_browser` or
/// `reference_convergence` test accidentally matched by CI's `rust-tests` job
/// (e.g., when a `--skip` flag is omitted from `scripts/check-xtask-perf.sh`).
#[test]
fn find_perf_runner_leaks_catches_unskipped_browser_and_convergence_tests() {
    let fixture = TempFixtureDir::create("repo-rules-heavy-leaks").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/check-xtask-perf.sh"),
        "#!/bin/sh\nexec cargo test -p xtask -- --ignored --skip flagship_reference_has_converged \"$@\"\n",
    )
    .unwrap();
    let ci_yaml = r#"
jobs:
  rust-tests:
    runs-on: ubuntu-latest
    steps:
      - run: sh scripts/check-xtask-perf.sh
"#;
    let non_perf = vec![
        ScannedIgnoredTest {
            file: "xtask/src/realism_tests.rs".into(),
            test: "flagship_reference_has_converged".into(),
            reason: REFERENCE_CONVERGENCE_REASON.into(),
        },
        ScannedIgnoredTest {
            file: "xtask/src/browser_bench_tests.rs".into(),
            test: "unskipped_chromium_test".into(),
            reason: XTASK_BROWSER_REASON.into(),
        },
    ];
    let leaks = find_perf_runner_leaks(fixture.path(), ci_yaml, &non_perf).unwrap();
    assert_eq!(leaks.len(), 1, "{leaks:?}");
    assert!(leaks[0].contains("unskipped_chromium_test"));
    assert!(leaks[0].contains("missing --skip"));
}

/// Every `#[ignore = "xtask_perf"]` and `#[ignore = "xtask_browser"]` test in
/// the real workspace is covered by valid POSIX wrapper scripts, the right CI
/// job (`rust-tests` or serial `browser`), `scripts/check-all.sh`, and
/// `.codeyam/editor.json` `testRunners`, with zero browser/convergence leaks
/// into `rust-tests`.
#[test]
fn xtask_heavy_tests_run_in_ci_check_all_and_editor() {
    let root = repo_root();
    for rel in [
        "scripts/check-xtask-perf.sh",
        "scripts/check-xtask-browser.sh",
    ] {
        let script = root.join(rel);
        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .unwrap_or_else(|e| panic!("sh -n failed to launch for {rel}: {e}"));
        assert!(
            syntax.status.success(),
            "{rel} failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );
    }

    let (count, issues) = audit_workspace_xtask_heavy_gates(&root)
        .expect("workspace xtask heavy gates must be readable");
    assert!(
        count >= 30,
        "expected at least 30 xtask_perf/xtask_browser tests, got {count}"
    );
    assert!(
        issues.is_empty(),
        "xtask heavy test gate violations:\n  {}",
        issues.join("\n  ")
    );

    let empty_root = TempFixtureDir::create("repo-rules-heavy-empty-root").unwrap();
    assert!(audit_workspace_xtask_heavy_gates(empty_root.path()).is_err());
}
