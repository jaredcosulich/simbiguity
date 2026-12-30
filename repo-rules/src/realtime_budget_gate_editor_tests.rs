use super::*;
use crate::json;
use crate::repo_root;
use crate::static_checks::{load_editor_json, TempFixtureDir};

fn sample_realtime_test(file: &str, test: &str) -> ScannedTimingTest {
    ScannedTimingTest {
        file: file.into(),
        test: test.into(),
        ignored_realtime_budget: true,
        asserts_fixed_wall_clock: true,
        ..ScannedTimingTest::default()
    }
}

/// `runner_command_by_name` returns the matching runner's `command` string and
/// ignores unnamed entries, missing commands, and non-matching runner names.
#[test]
fn runner_command_by_name_resolves_named_runner_command() {
    let doc = json::parse(
        r#"[
            {"name": "no-command"},
            {"command": "cargo test"},
            {"name": "realtime-budget", "command": "sh scripts/check-realtime-budgets.sh"}
        ]"#,
    )
    .unwrap();
    let runners = doc.items();
    assert_eq!(
        runner_command_by_name(runners, "realtime-budget"),
        Some("sh scripts/check-realtime-budgets.sh")
    );
    assert_eq!(runner_command_by_name(runners, "no-command"), None);
    assert_eq!(runner_command_by_name(runners, "missing"), None);
    assert_eq!(runner_command_by_name(&[], "realtime-budget"), None);
}

/// `partition_matches_file` requires both `sourceFilePatterns` and
/// `testFilePatterns` to match the file while `excludePatterns` does not.
#[test]
fn partition_matches_file_checks_source_test_and_exclude_patterns() {
    let full = json::parse(
        r#"{
            "sourceFilePatterns": ["crates/demo/**/*.rs"],
            "testFilePatterns": ["crates/demo/**/*.rs"],
            "excludePatterns": ["crates/demo/src/ignored.rs"]
        }"#,
    )
    .unwrap();
    assert!(partition_matches_file(&full, "crates/demo/src/lib.rs"));
    assert!(!partition_matches_file(&full, "crates/demo/src/ignored.rs"));
    assert!(!partition_matches_file(&full, "crates/other/src/lib.rs"));

    let missing_source = json::parse(
        r#"{
            "sourceFilePatterns": [],
            "testFilePatterns": ["crates/demo/**/*.rs"]
        }"#,
    )
    .unwrap();
    assert!(!partition_matches_file(
        &missing_source,
        "crates/demo/src/lib.rs"
    ));

    let missing_test = json::parse(
        r#"{
            "sourceFilePatterns": ["crates/demo/**/*.rs"],
            "testFilePatterns": []
        }"#,
    )
    .unwrap();
    assert!(!partition_matches_file(
        &missing_test,
        "crates/demo/src/lib.rs"
    ));

    let empty = json::parse("{}").unwrap();
    assert!(!partition_matches_file(&empty, "crates/demo/src/lib.rs"));
}

/// `editor_runner_covers_realtime_test` requires a `testRunners` entry that
/// executes the crate's ignored tests serially and matches the test's file in
/// both `sourceFilePatterns` and `testFilePatterns`.
#[test]
fn editor_runner_covers_realtime_test_requires_serial_command_and_both_patterns() {
    let fixture = TempFixtureDir::create("repo-rules-rt-editor").unwrap();
    let ok = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        editor_runner_covers_realtime_test(fixture.path(), &ok, "demo", "crates/demo/src/lib.rs"),
        Ok(true)
    );
    assert_eq!(
        editor_runner_covers_realtime_test(fixture.path(), &ok, "demo", "crates/other/src/lib.rs"),
        Ok(false)
    );

    let missing_test_pat = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": []
                }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        editor_runner_covers_realtime_test(
            fixture.path(),
            &missing_test_pat,
            "demo",
            "crates/demo/src/lib.rs"
        ),
        Ok(false)
    );
}

/// `editor_partition_covers_realtime_test` verifies that a `testPartitions`
/// entry references a serial runner covering the crate and matches the test
/// file in both `sourceFilePatterns` and `testFilePatterns` without excluding it.
#[test]
fn editor_partition_covers_realtime_test_checks_runner_and_partition_patterns() {
    let fixture = TempFixtureDir::create("repo-rules-rt-partition").unwrap();
    let ok = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "cargo",
                    "command": "cargo test --workspace"
                },
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1"
                }
            ],
            "testPartitions": [
                {
                    "name": "unit",
                    "runner": "cargo",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                },
                {
                    "name": "realtime-budget",
                    "runner": "realtime-budget",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"],
                    "excludePatterns": ["crates/demo/src/excluded.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        editor_partition_covers_realtime_test(
            fixture.path(),
            &ok,
            "demo",
            "crates/demo/src/lib.rs"
        ),
        Ok(true)
    );
    assert_eq!(
        editor_partition_covers_realtime_test(
            fixture.path(),
            &ok,
            "demo",
            "crates/demo/src/excluded.rs"
        ),
        Ok(false)
    );
    assert_eq!(
        editor_partition_covers_realtime_test(
            fixture.path(),
            &ok,
            "demo",
            "crates/other/src/lib.rs"
        ),
        Ok(false)
    );

    let unknown_runner = json::parse(
        r#"{
            "testRunners": [],
            "testPartitions": [
                {
                    "name": "realtime-budget",
                    "runner": "missing-runner",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        editor_partition_covers_realtime_test(
            fixture.path(),
            &unknown_runner,
            "demo",
            "crates/demo/src/lib.rs"
        ),
        Ok(false)
    );

    let missing_partitions = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1"
                }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        editor_partition_covers_realtime_test(
            fixture.path(),
            &missing_partitions,
            "demo",
            "crates/demo/src/lib.rs"
        ),
        Ok(false)
    );
}

/// `find_uncovered_realtime_budget_tests` reports every missing gate (CI,
/// `check-all.sh`, `testRunners`, and `testPartitions`) per `realtime_budget`
/// test and returns empty only when all four gates cover it.
#[test]
fn find_uncovered_realtime_budget_tests_pinpoints_each_missing_gate() {
    let fixture = TempFixtureDir::create("repo-rules-rt-uncovered").unwrap();
    let scanned = vec![sample_realtime_test("crates/demo/src/lib.rs", "frame_16ms")];
    let empty_editor = json::parse(r#"{"testRunners": []}"#).unwrap();

    let missing_all = find_uncovered_realtime_budget_tests(
        fixture.path(),
        &scanned,
        "steps: []\n",
        "#!/bin/sh\ncargo test --workspace\n",
        &empty_editor,
    )
    .unwrap();
    assert_eq!(missing_all.len(), 1);
    assert!(missing_all[0].contains(".github/workflows/ci.yml"));
    assert!(missing_all[0].contains("scripts/check-all.sh"));
    assert!(missing_all[0].contains(".codeyam/editor.json testRunners"));
    assert!(missing_all[0].contains(".codeyam/editor.json testPartitions"));

    let runner_only_editor = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ],
            "testPartitions": []
        }"#,
    )
    .unwrap();
    let missing_partition = find_uncovered_realtime_budget_tests(
        fixture.path(),
        &scanned,
        "steps:\n  - run: cargo test -p demo -- --ignored --test-threads=1\n",
        "#!/bin/sh\ncargo test --workspace\ncargo test -p demo -- --ignored --test-threads=1\n",
        &runner_only_editor,
    )
    .unwrap();
    assert_eq!(missing_partition.len(), 1);
    assert!(missing_partition[0].contains(".codeyam/editor.json testPartitions"));
    assert!(!missing_partition[0].contains(".codeyam/editor.json testRunners"));

    let full_editor = json::parse(
        r#"{
            "testRunners": [
                {
                    "name": "realtime-budget",
                    "command": "cargo test -p demo -- --ignored --test-threads=1",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ],
            "testPartitions": [
                {
                    "name": "realtime-budget",
                    "runner": "realtime-budget",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ]
        }"#,
    )
    .unwrap();
    let covered = find_uncovered_realtime_budget_tests(
        fixture.path(),
        &scanned,
        "steps:\n  - run: cargo test -p demo -- --ignored --test-threads=1\n",
        "#!/bin/sh\ncargo test --workspace\ncargo test -p demo -- --ignored --test-threads=1\n",
        &full_editor,
    )
    .unwrap();
    assert!(covered.is_empty(), "{covered:?}");
}

/// `audit_workspace_realtime_budget_gates` succeeds on the real repository
/// (including `simbiguity-lava-wasm` in both `testRunners` and
/// `testPartitions`) and errors cleanly when a required gate file is missing.
#[test]
fn audit_workspace_realtime_budget_gates_checks_real_repo_and_errors_on_missing_files() {
    let root = repo_root();
    let editor_json = load_editor_json(&root).unwrap();
    assert_eq!(
        editor_runner_covers_realtime_test(
            &root,
            &editor_json,
            "simbiguity-lava-wasm",
            "crates/simbiguity-lava-wasm/src/tests.rs"
        ),
        Ok(true)
    );
    assert_eq!(
        editor_partition_covers_realtime_test(
            &root,
            &editor_json,
            "simbiguity-lava-wasm",
            "crates/simbiguity-lava-wasm/src/tests.rs"
        ),
        Ok(true)
    );

    let (count, uncovered) = audit_workspace_realtime_budget_gates(&root).unwrap();
    assert!(
        count >= 6,
        "expected at least 6 realtime_budget tests, got {count}"
    );
    assert!(uncovered.is_empty(), "uncovered: {uncovered:?}");

    let empty_root = TempFixtureDir::create("repo-rules-rt-empty-root").unwrap();
    assert!(audit_workspace_realtime_budget_gates(empty_root.path()).is_err());
}
