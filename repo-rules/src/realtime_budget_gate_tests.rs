use std::fs;

use super::*;
use crate::json;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

fn sample_realtime_test(file: &str, test: &str) -> ScannedTimingTest {
    ScannedTimingTest {
        file: file.into(),
        test: test.into(),
        ignored_realtime_budget: true,
        asserts_fixed_wall_clock: true,
        ..ScannedTimingTest::default()
    }
}

/// `package_name_from_manifest` reads `name` only from `[package]`, ignoring
/// comments, other tables, and unquoted or missing values.
#[test]
fn package_name_from_manifest_parses_package_table_only() {
    let manifest = r#"
# comment
[workspace]
name = "wrong"

[package]
# name = "commented"
version = "0.1.0"
name = "simbiguity-render-wasm"

[dependencies]
name = "dep-not-pkg"
"#;
    assert_eq!(
        package_name_from_manifest(manifest).as_deref(),
        Some("simbiguity-render-wasm")
    );
    assert_eq!(
        package_name_from_manifest("[dependencies]\nname = \"x\"\n"),
        None
    );
    assert_eq!(
        package_name_from_manifest("[package]\nname = unquoted\n"),
        None
    );
    assert_eq!(package_name_from_manifest(""), None);
}

/// `package_dir_for_source_path` maps `crates/<dir>/...` and `xtask/...` paths
/// (with POSIX or Windows separators) and rejects paths outside both trees.
#[test]
fn package_dir_for_source_path_resolves_crates_xtask_and_rejects_outside() {
    let root = Path::new("/repo");
    assert_eq!(
        package_dir_for_source_path(root, "crates/simbiguity-render/src/trace/tests.rs"),
        Ok((
            root.join("crates/simbiguity-render"),
            "simbiguity-render".to_string()
        ))
    );
    assert_eq!(
        package_dir_for_source_path(root, r"crates\simbiguity-house-wasm\src\house.rs"),
        Ok((
            root.join("crates/simbiguity-house-wasm"),
            "simbiguity-house-wasm".to_string()
        ))
    );
    assert_eq!(
        package_dir_for_source_path(root, "xtask/src/walk_path.rs"),
        Ok((root.join("xtask"), "xtask".to_string()))
    );
    assert!(package_dir_for_source_path(root, "crates/").is_err());
    assert!(package_dir_for_source_path(root, "site/js/app.js").is_err());
}

/// `crate_name_for_source_path` prefers `[package].name` from `Cargo.toml`
/// when present and falls back to the directory name when no manifest exists.
#[test]
fn crate_name_for_source_path_prefers_manifest_name_with_dir_fallback() {
    let fixture = TempFixtureDir::create("repo-rules-rt-crate-name").unwrap();
    let custom_dir = fixture.path().join("crates/dir-alias");
    fs::create_dir_all(&custom_dir).unwrap();
    fs::write(
        custom_dir.join("Cargo.toml"),
        "[package]\nname = \"renamed-crate\"\n",
    )
    .unwrap();

    assert_eq!(
        crate_name_for_source_path(fixture.path(), "crates/dir-alias/src/lib.rs"),
        Ok("renamed-crate".to_string())
    );
    assert_eq!(
        crate_name_for_source_path(fixture.path(), "crates/no-manifest/src/lib.rs"),
        Ok("no-manifest".to_string())
    );
    assert!(crate_name_for_source_path(fixture.path(), "repo-rules/src/lib.rs").is_err());
}

/// `realtime_budget_crates_from_scanned` filters to `ignored_realtime_budget`
/// and `ignored_same_run_ratio` tests, deduplicates crates, and sorts them
/// deterministically.
#[test]
fn realtime_budget_crates_from_scanned_filters_dedups_and_sorts() {
    let fixture = TempFixtureDir::create("repo-rules-rt-scanned").unwrap();
    let scanned = vec![
        sample_realtime_test("crates/zeta/src/a.rs", "t1"),
        sample_realtime_test("crates/alpha/src/b.rs", "t2"),
        sample_realtime_test("crates/zeta/src/c.rs", "t3"),
        ScannedTimingTest {
            file: "crates/beta/src/lib.rs".into(),
            test: "ratio_serial".into(),
            ignored_same_run_ratio: true,
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
        ScannedTimingTest {
            file: "crates/clock-unit/src/lib.rs".into(),
            test: "clock_helper".into(),
            uses_ratio_harness: true,
            ..ScannedTimingTest::default()
        },
    ];
    assert_eq!(
        realtime_budget_crates_from_scanned(fixture.path(), &scanned),
        Ok(vec![
            "alpha".to_string(),
            "beta".to_string(),
            "zeta".to_string()
        ])
    );
    assert_eq!(
        realtime_budget_crates_from_scanned(fixture.path(), &[]),
        Ok(Vec::new())
    );
}

/// `realtime_budget_crates` discovers the real workspace crates owning
/// `#[ignore = "realtime_budget"]` tests dynamically from the repository tree,
/// returning a sorted, deduplicated list that includes the pinned core subset.
#[test]
fn realtime_budget_crates_discovers_workspace_crates() {
    let crates = realtime_budget_crates(&repo_root()).unwrap();
    let mut sorted = crates.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        crates, sorted,
        "realtime_budget_crates must be sorted and deduplicated"
    );
    for pinned in [
        "simbiguity-glaciers",
        "simbiguity-house-wasm",
        "simbiguity-hurricanes",
        "simbiguity-optics",
        "simbiguity-render",
        "simbiguity-render-wasm",
        "simbiguity-wildfire",
    ] {
        assert!(
            crates.iter().any(|c| c == pinned),
            "expected pinned realtime-budget crate `{pinned}` in {crates:?}"
        );
    }
}

/// `format_cargo_package_flags` and `format_crate_output` format package lists
/// as `-p <crate>` flags or newline-separated names, including empty lists.
#[test]
fn format_cargo_package_flags_and_crate_output_handle_empty_and_multiple() {
    let crates = vec!["crate-a".to_string(), "crate-b".to_string()];
    assert_eq!(format_cargo_package_flags(&[]), "");
    assert_eq!(format_cargo_package_flags(&crates), "-p crate-a -p crate-b");
    assert_eq!(format_crate_output(&[], false), "");
    assert_eq!(format_crate_output(&[], true), "");
    assert_eq!(format_crate_output(&crates, false), "-p crate-a -p crate-b");
    assert_eq!(format_crate_output(&crates, true), "crate-a\ncrate-b");
}

/// `command_runs_ignored_serially` requires `cargo test` with both `--ignored`
/// and single-threaded execution (`--test-threads=1` or `--test-threads 1`).
#[test]
fn command_runs_ignored_serially_checks_cargo_ignored_and_single_thread() {
    assert!(command_runs_ignored_serially(
        "cargo test -p simbiguity-render -- --ignored --test-threads=1"
    ));
    assert!(command_runs_ignored_serially(
        "cargo test --no-fail-fast $pkgs -- --ignored --test-threads 1 \"$@\""
    ));
    assert!(!command_runs_ignored_serially(
        "cargo test -p simbiguity-render -- --ignored"
    ));
    assert!(!command_runs_ignored_serially(
        "cargo test -p simbiguity-render -- --test-threads=1"
    ));
    assert!(!command_runs_ignored_serially(
        "cargo test -p simbiguity-render -- --ignored --test-threads=2"
    ));
    assert!(!command_runs_ignored_serially(
        "cargo clippy -- --ignored --test-threads=1"
    ));
    assert!(!command_runs_ignored_serially(""));
}

/// `strip_exec_prefix`, `dynamic_crate_vars`, `cargo_test_targets_crate`, and
/// `invoked_repo_script` recognize dynamic crate assignments, explicit `-p` /
/// `--package` flags, `--workspace`, and shell script wrappers while rejecting
/// comments or unused variables.
#[test]
fn shell_helpers_parse_exec_dynamic_vars_and_package_targets() {
    assert_eq!(
        strip_exec_prefix("  exec cargo test --workspace"),
        "cargo test --workspace"
    );
    assert_eq!(
        strip_exec_prefix("cargo test --workspace"),
        "cargo test --workspace"
    );

    let cmds = vec![
        "pkgs=$(cargo run -q -p repo-rules --bin realtime-budget-crates)".to_string(),
        "export extra_pkgs=$(cargo run -p repo-rules --bin realtime-budget-crates)".to_string(),
        "not_dynamic=foo".to_string(),
        "1bad=$(realtime-budget-crates)".to_string(),
    ];
    let vars = dynamic_crate_vars(&cmds);
    assert_eq!(vars, vec!["pkgs".to_string(), "extra_pkgs".to_string()]);

    assert!(cargo_test_targets_crate(
        "cargo test $pkgs -- --ignored --test-threads=1",
        "any-crate",
        &vars
    ));
    assert!(cargo_test_targets_crate(
        "cargo test \"${extra_pkgs}\" -- --ignored --test-threads=1",
        "any-crate",
        &vars
    ));
    assert!(!cargo_test_targets_crate(
        "cargo test -p other -- --ignored --test-threads=1",
        "target-crate",
        &vars
    ));
    assert!(cargo_test_targets_crate(
        "cargo test --package=target-crate -- --ignored --test-threads=1",
        "target-crate",
        &[]
    ));
    assert!(cargo_test_targets_crate(
        "cargo test --package target-crate -- --ignored --test-threads=1",
        "target-crate",
        &[]
    ));
    assert!(cargo_test_targets_crate(
        "cargo test --workspace -- --ignored --test-threads=1",
        "target-crate",
        &[]
    ));
    assert_eq!(
        invoked_repo_script("sh scripts/check-realtime-budgets.sh {test_names}"),
        Some("scripts/check-realtime-budgets.sh")
    );
    assert_eq!(
        invoked_repo_script("bash scripts/run.sh"),
        Some("scripts/run.sh")
    );
    assert_eq!(invoked_repo_script("cargo test"), None);
}

/// `command_covers_realtime_crate` follows nested repo-local shell scripts,
/// respects dynamic crate discovery, rejects scripts that only mention the
/// helper in comments or drop `--test-threads=1`, and caps recursion depth.
#[test]
fn command_covers_realtime_crate_follows_scripts_and_blocks_cycles() {
    let fixture = TempFixtureDir::create("repo-rules-rt-scripts").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/rt.sh"),
        "#!/bin/sh\nset -eu\npkgs=$(cargo run -q -p repo-rules --bin realtime-budget-crates)\nexec cargo test $pkgs -- --ignored --test-threads=1 \"$@\"\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/wrapper.sh"),
        "#!/bin/sh\nsh scripts/rt.sh\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/comment-only.sh"),
        "#!/bin/sh\n# pkgs=$(cargo run -q -p repo-rules --bin realtime-budget-crates)\ncargo test -p other -- --ignored --test-threads=1\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/loop.sh"),
        "#!/bin/sh\nsh scripts/loop.sh\n",
    )
    .unwrap();

    assert_eq!(
        command_covers_realtime_crate(fixture.path(), "sh scripts/rt.sh", "simbiguity-render"),
        Ok(true)
    );
    assert_eq!(
        command_covers_realtime_crate(
            fixture.path(),
            "sh scripts/wrapper.sh",
            "simbiguity-house-wasm"
        ),
        Ok(true)
    );
    assert_eq!(
        command_covers_realtime_crate(
            fixture.path(),
            "sh scripts/comment-only.sh",
            "simbiguity-render"
        ),
        Ok(false)
    );
    assert_eq!(
        command_covers_realtime_crate(fixture.path(), "sh scripts/missing.sh", "simbiguity-render"),
        Ok(false)
    );
    assert_eq!(
        command_covers_realtime_crate(fixture.path(), "sh scripts/loop.sh", "simbiguity-render"),
        Ok(false)
    );
}

/// `extract_ci_run_commands` extracts single-line, quoted, list-prefixed, and
/// block-scalar `run:` commands while skipping comments and unrelated keys.
#[test]
fn extract_ci_run_commands_handles_single_line_quoted_and_block_scalars() {
    let yaml = r#"
jobs:
  rust:
    steps:
      - name: Inline
        run: sh scripts/check-all.sh
      - run: "sh scripts/check-realtime-budgets.sh"
      - name: Multi
        run: |-
          # a comment
          cargo fmt --all -- --check

          cargo test -p foo -- --ignored --test-threads=1
      - name: Next
        uses: actions/checkout@v4
"#;
    assert_eq!(
        extract_ci_run_commands(yaml),
        vec![
            "sh scripts/check-all.sh",
            "sh scripts/check-realtime-budgets.sh",
            "cargo fmt --all -- --check",
            "cargo test -p foo -- --ignored --test-threads=1",
        ]
    );
    assert!(extract_ci_run_commands("").is_empty());
}

/// `ci_covers_realtime_crate` and `check_all_runs_realtime_after_parallel`
/// verify that CI runs the serial step and that `scripts/check-all.sh` places
/// it strictly after `cargo test --workspace`.
#[test]
fn ci_and_check_all_gates_require_serial_step_after_parallel_tests() {
    let fixture = TempFixtureDir::create("repo-rules-rt-ci").unwrap();
    let ci_ok = "steps:\n  - name: RT\n    run: cargo test -p demo -- --ignored --test-threads=1\n";
    let ci_parallel = "steps:\n  - name: RT\n    run: cargo test -p demo -- --ignored\n";
    assert_eq!(
        ci_covers_realtime_crate(fixture.path(), ci_ok, "demo"),
        Ok(true)
    );
    assert_eq!(
        ci_covers_realtime_crate(fixture.path(), ci_parallel, "demo"),
        Ok(false)
    );

    let after =
        "#!/bin/sh\ncargo test --workspace\ncargo test -p demo -- --ignored --test-threads=1\n";
    let before =
        "#!/bin/sh\ncargo test -p demo -- --ignored --test-threads=1\ncargo test --workspace\n";
    let missing_parallel = "#!/bin/sh\ncargo test -p demo -- --ignored --test-threads=1\n";
    assert_eq!(
        check_all_runs_realtime_after_parallel(fixture.path(), after, "demo"),
        Ok(true)
    );
    assert_eq!(
        check_all_runs_realtime_after_parallel(fixture.path(), before, "demo"),
        Ok(false)
    );
    assert_eq!(
        check_all_runs_realtime_after_parallel(fixture.path(), missing_parallel, "demo"),
        Ok(false)
    );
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

/// `find_uncovered_realtime_budget_tests` reports every missing gate per
/// `realtime_budget` test and returns empty when all three gates cover it.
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

    let full_editor = json::parse(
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

/// `audit_workspace_realtime_budget_gates` succeeds on the real repository and
/// errors cleanly when a required gate file is missing.
#[test]
fn audit_workspace_realtime_budget_gates_checks_real_repo_and_errors_on_missing_files() {
    let (count, uncovered) = audit_workspace_realtime_budget_gates(&repo_root()).unwrap();
    assert!(
        count >= 6,
        "expected at least 6 realtime_budget tests, got {count}"
    );
    assert!(uncovered.is_empty(), "uncovered: {uncovered:?}");

    let empty_root = TempFixtureDir::create("repo-rules-rt-empty-root").unwrap();
    assert!(audit_workspace_realtime_budget_gates(empty_root.path()).is_err());
}

/// `ci_covers_realtime_crate` resolves only the requested stage when CI runs
/// `sh scripts/check-all.sh <stage>`, passing on `budgets` and failing when CI
/// only runs non-budget stages such as `lint` or `site`.
#[test]
fn ci_covers_realtime_crate_honors_check_all_stage_argument() {
    let fixture = TempFixtureDir::create("repo-rules-rt-stage").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/check-realtime-budgets.sh"),
        "#!/bin/sh\nexec cargo test -p demo -- --ignored --test-threads=1\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/check-all.sh"),
        r#"#!/bin/sh
run_lint() {
  cargo fmt --all -- --check
}
run_budgets() {
  sh scripts/check-realtime-budgets.sh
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
        ci_covers_realtime_crate(fixture.path(), ci_with_budgets, "demo"),
        Ok(true)
    );
    assert_eq!(
        ci_covers_realtime_crate(fixture.path(), ci_lint_only, "demo"),
        Ok(false)
    );
    assert_eq!(
        invoked_repo_script_with_arg("sh scripts/check-all.sh budgets"),
        Some(("scripts/check-all.sh", Some("budgets")))
    );
}
