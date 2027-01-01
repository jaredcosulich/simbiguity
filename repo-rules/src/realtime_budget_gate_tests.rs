use std::fs;

use super::*;
use crate::static_checks::TempFixtureDir;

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
