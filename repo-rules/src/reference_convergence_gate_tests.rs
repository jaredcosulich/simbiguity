use std::fs;
use std::process::Command;

use super::*;
use crate::json;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

/// `scan_convergence_tests_in_source` discovers only tests carrying
/// `#[ignore = "reference_convergence"]`, skipping plain tests and other ignore
/// reasons such as `realtime_budget`.
#[test]
fn scan_convergence_tests_in_source_finds_only_reference_convergence_tests() {
    let src = r#"
/// Plain test.
#[test]
fn regular_test() {}

/// Real-time budget test.
#[test]
#[ignore = "realtime_budget"]
fn frame_budget() {}

/// Convergence test with ignore after #[test].
#[test]
#[ignore = "reference_convergence"]
fn flagship_reference_has_converged() {}

/// Convergence test with ignore before #[test].
#[ignore = "reference_convergence"]
#[test]
fn house_reference_has_converged() {}
"#;
    let found = scan_convergence_tests_in_source("xtask/src/realism_tests.rs", src);
    assert_eq!(
        found,
        vec![
            ScannedConvergenceTest {
                file: "xtask/src/realism_tests.rs".into(),
                test: "flagship_reference_has_converged".into(),
            },
            ScannedConvergenceTest {
                file: "xtask/src/realism_tests.rs".into(),
                test: "house_reference_has_converged".into(),
            },
        ]
    );
    assert!(scan_convergence_tests_in_source("xtask/src/empty.rs", "").is_empty());
}

/// `scan_workspace_convergence_tests` discovers all three path-traced reference
/// convergence tests in `xtask/src/realism_tests.rs`.
#[test]
fn scan_workspace_convergence_tests_discovers_flagship_and_house() {
    let found = scan_workspace_convergence_tests(&repo_root()).unwrap();
    let names: Vec<&str> = found.iter().map(|t| t.test.as_str()).collect();
    assert!(
        names.contains(&"flagship_reference_has_converged"),
        "missing flagship_reference_has_converged in {names:?}"
    );
    assert!(
        names.contains(&"house_reference_has_converged"),
        "missing house_reference_has_converged in {names:?}"
    );
    assert!(
        names.contains(&"materials_and_indirect_references_converged"),
        "missing materials_and_indirect_references_converged in {names:?}"
    );
}

/// `command_runs_ignored` requires `cargo test` with `--ignored` forwarded to
/// the test harness after `--`.
#[test]
fn command_runs_ignored_requires_cargo_test_and_ignored_flag() {
    assert!(command_runs_ignored(
        "cargo test -p xtask -- --ignored reference_has_converged \"$@\""
    ));
    assert!(command_runs_ignored(
        "cargo test --release -p xtask -- --ignored"
    ));
    assert!(!command_runs_ignored(
        "cargo test -p xtask -- reference_has_converged"
    ));
    assert!(!command_runs_ignored(
        "cargo test -p xtask --ignored reference_has_converged"
    ));
    assert!(!command_runs_ignored("cargo clippy -p xtask -- --ignored"));
    assert!(!command_runs_ignored(""));
}

/// `cargo_test_filter_matches_test` verifies that positional libtest filters
/// actually match the test function name, catching silent 0-test mismatches
/// such as filtering by the ignore reason `reference_convergence` instead of
/// `reference_has_converged`.
#[test]
fn cargo_test_filter_matches_test_catches_silent_zero_test_filters() {
    // Substring filter matching both convergence tests
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored reference_has_converged \"$@\"",
        "flagship_reference_has_converged"
    ));
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored reference_has_converged \"$@\"",
        "house_reference_has_converged"
    ));
    // Silent bug: filtering by the ignore reason matches neither test
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored reference_convergence \"$@\"",
        "flagship_reference_has_converged"
    ));
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored reference_convergence \"$@\"",
        "house_reference_has_converged"
    ));
    // No positional filter runs all ignored tests in the target crate
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored --test-threads 1 \"$@\"",
        "flagship_reference_has_converged"
    ));
    // --exact requires exact name equality
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored --exact flagship_reference_has_converged",
        "flagship_reference_has_converged"
    ));
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask --release -- --ignored --exact reference_has_converged",
        "flagship_reference_has_converged"
    ));
    // Missing `--` separator fails
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask --release",
        "flagship_reference_has_converged"
    ));
}

/// `cargo_test_filter_matches_test` honors `--skip` and `--skip=` exclusions
/// (both substring and `--exact` modes), ensuring skipped tests are never
/// counted as covered even when a wildcard or matching positional filter is
/// present.
#[test]
fn cargo_test_filter_matches_test_honors_skip_exclusions() {
    let cmd = "cargo test -p xtask -- --ignored --skip reference_has_converged --skip=references_converged \"$@\"";
    assert!(!cargo_test_filter_matches_test(
        cmd,
        "flagship_reference_has_converged"
    ));
    assert!(!cargo_test_filter_matches_test(
        cmd,
        "materials_and_indirect_references_converged"
    ));
    assert!(cargo_test_filter_matches_test(cmd, "wood_512_simd_speedup"));
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored references_converged --skip materials_and_indirect",
        "materials_and_indirect_references_converged"
    ));
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored reference_has_converged references_converged \"$@\"",
        "materials_and_indirect_references_converged"
    ));
}

/// `command_covers_convergence_test` follows nested repo-local shell scripts,
/// rejects non-matching filters or commands missing `--ignored`, and bounds
/// recursion depth against script cycles.
#[test]
fn command_covers_convergence_test_follows_scripts_and_blocks_bad_filters_and_cycles() {
    let fixture = TempFixtureDir::create("repo-rules-conv-scripts").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/conv.sh"),
        "#!/bin/sh\nset -eu\nexec cargo test -p xtask -- --ignored reference_has_converged \"$@\"\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/wrapper.sh"),
        "#!/bin/sh\nsh scripts/conv.sh\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/wrong-filter.sh"),
        "#!/bin/sh\nexec cargo test -p xtask -- --ignored reference_convergence \"$@\"\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/loop.sh"),
        "#!/bin/sh\nsh scripts/loop.sh\n",
    )
    .unwrap();

    assert_eq!(
        command_covers_convergence_test(
            fixture.path(),
            "sh scripts/conv.sh",
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(true)
    );
    assert_eq!(
        command_covers_convergence_test(
            fixture.path(),
            "sh scripts/wrapper.sh",
            "xtask",
            "house_reference_has_converged"
        ),
        Ok(true)
    );
    assert_eq!(
        command_covers_convergence_test(
            fixture.path(),
            "sh scripts/wrong-filter.sh",
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(false)
    );
    assert_eq!(
        command_covers_convergence_test(
            fixture.path(),
            "sh scripts/missing.sh",
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(false)
    );
    assert_eq!(
        command_covers_convergence_test(
            fixture.path(),
            "sh scripts/loop.sh",
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(false)
    );
}

/// `ci_covers_convergence_test`, `check_all_runs_convergence_after_parallel`,
/// `editor_runner_covers_convergence_test`, and
/// `find_uncovered_reference_convergence_tests` pinpoint each missing gate and
/// pass only when CI, `check-all.sh`, and `.codeyam/editor.json` all cover the
/// test.
#[test]
fn convergence_gate_checks_pinpoint_missing_gates_and_pass_when_all_three_cover() {
    let fixture = TempFixtureDir::create("repo-rules-conv-gates").unwrap();
    let scanned = vec![ScannedConvergenceTest {
        file: "xtask/src/realism_tests.rs".into(),
        test: "flagship_reference_has_converged".into(),
    }];
    let empty_editor = json::parse(r#"{"testRunners": []}"#).unwrap();

    let missing = find_uncovered_reference_convergence_tests(
        fixture.path(),
        &scanned,
        "steps: []\n",
        "#!/bin/sh\ncargo test --workspace\n",
        &empty_editor,
    )
    .unwrap();
    assert_eq!(missing.len(), 1);
    assert!(missing[0].contains(".github/workflows/ci.yml"));
    assert!(missing[0].contains("scripts/check-all.sh"));
    assert!(missing[0].contains(".codeyam/editor.json testRunners"));

    // Ordering matters in scripts/check-all.sh: must come after `cargo test --workspace`
    assert_eq!(
        check_all_runs_convergence_after_parallel(
            fixture.path(),
            "#!/bin/sh\ncargo test -p xtask -- --ignored reference_has_converged\ncargo test --workspace\n",
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(false)
    );

    let full_editor = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "reference-convergence",
                    "command": "cargo test -p xtask -- --ignored reference_has_converged",
                    "sourceFilePatterns": ["xtask/**/*.rs"],
                    "testFilePatterns": ["xtask/**/*.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    let covered = find_uncovered_reference_convergence_tests(
        fixture.path(),
        &scanned,
        "steps:\n  - run: cargo test -p xtask -- --ignored reference_has_converged\n",
        "#!/bin/sh\ncargo test --workspace\ncargo test -p xtask -- --ignored reference_has_converged\n",
        &full_editor,
    )
    .unwrap();
    assert!(covered.is_empty(), "{covered:?}");
}

/// Every `#[ignore = "reference_convergence"]` test in the real workspace is
/// covered by valid POSIX `scripts/check-reference-convergence.sh`, CI
/// (`.github/workflows/ci.yml`), `scripts/check-all.sh` (after parallel tests),
/// and a `.codeyam/editor.json` test runner whose filter actually matches the
/// test name.
#[test]
fn reference_convergence_runs_in_ci_and_editor() {
    let root = repo_root();
    let script = root.join("scripts/check-reference-convergence.sh");
    let syntax = Command::new("sh")
        .arg("-n")
        .arg(&script)
        .output()
        .expect("sh -n should execute on scripts/check-reference-convergence.sh");
    assert!(
        syntax.status.success(),
        "scripts/check-reference-convergence.sh failed sh -n: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let (count, uncovered) = audit_workspace_reference_convergence_gates(&root)
        .expect("workspace reference convergence gates must be readable");
    assert!(
        count >= 3,
        "expected at least 3 #[ignore = \"reference_convergence\"] tests, got {count}"
    );
    assert!(
        uncovered.is_empty(),
        "reference_convergence tests missing CI/check-all/editor gate:\n  {}",
        uncovered.join("\n  ")
    );

    let empty_root = TempFixtureDir::create("repo-rules-conv-empty-root").unwrap();
    assert!(audit_workspace_reference_convergence_gates(empty_root.path()).is_err());
}

/// `ci_covers_convergence_test` resolves only the requested stage when CI runs
/// `sh scripts/check-all.sh <stage>`, passing on `budgets` and failing when CI
/// omits the `budgets` stage and only runs `lint`.
#[test]
fn ci_covers_convergence_test_honors_check_all_stage_argument() {
    let fixture = TempFixtureDir::create("repo-rules-conv-stage").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture
            .path()
            .join("scripts/check-reference-convergence.sh"),
        "#!/bin/sh\nexec cargo test -p xtask -- --ignored reference_has_converged \"$@\"\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/check-all.sh"),
        r#"#!/bin/sh
run_lint() {
  cargo fmt --all -- --check
}
run_budgets() {
  sh scripts/check-reference-convergence.sh
}
case "${1:-all}" in
  all)
    run_lint
    run_budgets
    ;;
  lint) run_lint ;;
  budgets) run_budgets ;;
esac
"#,
    )
    .unwrap();

    let ci_with_budgets =
        "jobs:\n  budgets:\n    steps:\n      - run: sh scripts/check-all.sh budgets\n";
    let ci_lint_only = "jobs:\n  lint:\n    steps:\n      - run: sh scripts/check-all.sh lint\n";
    assert_eq!(
        ci_covers_convergence_test(
            fixture.path(),
            ci_with_budgets,
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(true)
    );
    assert_eq!(
        ci_covers_convergence_test(
            fixture.path(),
            ci_lint_only,
            "xtask",
            "flagship_reference_has_converged"
        ),
        Ok(false)
    );
}
