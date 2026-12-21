use std::fs;

use super::*;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

/// `scan_ignored_tests_in_source` matches only the requested ignore reasons
/// regardless of attribute order relative to `#[test]`, and ignores plain or
/// unrelated ignored tests.
#[test]
fn scan_ignored_tests_in_source_filters_by_requested_reasons() {
    let src = r#"
#[test]
fn plain_test() {}

#[test]
#[ignore = "realtime_budget"]
fn budget_test() {}

#[test]
#[ignore = "xtask_perf"]
fn perf_test() {}

#[ignore = "xtask_browser"]
#[test]
fn browser_test() {}
"#;
    let found =
        scan_ignored_tests_in_source("xtask/src/demo.rs", src, &["xtask_perf", "xtask_browser"]);
    assert_eq!(
        found,
        vec![
            ScannedIgnoredTest {
                file: "xtask/src/demo.rs".into(),
                test: "perf_test".into(),
                reason: "xtask_perf".into(),
            },
            ScannedIgnoredTest {
                file: "xtask/src/demo.rs".into(),
                test: "browser_test".into(),
                reason: "xtask_browser".into(),
            },
        ]
    );
    assert!(scan_ignored_tests_in_source("xtask/src/demo.rs", src, &[]).is_empty());
}

/// `scan_workspace_ignored_tests` scans `crates/` and `xtask/` in the real
/// workspace and errors cleanly when a fixture root lacks source directories.
#[test]
fn scan_workspace_ignored_tests_reads_real_workspace() {
    let found = scan_workspace_ignored_tests(&repo_root(), &["reference_convergence"]).unwrap();
    let names: Vec<&str> = found.iter().map(|t| t.test.as_str()).collect();
    assert!(names.contains(&"flagship_reference_has_converged"));
    assert!(names.contains(&"materials_and_indirect_references_converged"));

    let empty = TempFixtureDir::create("repo-rules-ignored-scan-empty").unwrap();
    assert!(scan_workspace_ignored_tests(empty.path(), &["xtask_perf"])
        .unwrap()
        .is_empty());
}

/// `command_runs_ignored` requires `cargo test` with `--ignored` appearing
/// after the `--` harness separator.
#[test]
fn command_runs_ignored_checks_separator_and_subcommand() {
    assert!(command_runs_ignored("cargo test -p xtask -- --ignored"));
    assert!(command_runs_ignored(
        "cargo test --release -p xtask -- --ignored --test-threads=1 foo"
    ));
    assert!(!command_runs_ignored("cargo test -p xtask --ignored"));
    assert!(!command_runs_ignored("cargo test -p xtask -- foo"));
    assert!(!command_runs_ignored("cargo clippy -p xtask -- --ignored"));
    assert!(!command_runs_ignored(""));
}

/// `cargo_test_filter_matches_test` evaluates both positional filters and
/// `--skip` / `--skip=` exclusions under substring and `--exact` modes,
/// including quoted tokens and shell `$@` passthrough.
#[test]
fn cargo_test_filter_matches_test_evaluates_filters_and_skips() {
    // Wildcard + --skip excludes skipped names while matching all others
    let perf_cmd = "cargo test -p xtask -- --ignored --skip browser_bench --skip=reference_has_converged \"$@\"";
    assert!(cargo_test_filter_matches_test(
        perf_cmd,
        "wood_512_simd_speedup"
    ));
    assert!(!cargo_test_filter_matches_test(
        perf_cmd,
        "browser_bench_repeatability"
    ));
    assert!(!cargo_test_filter_matches_test(
        perf_cmd,
        "flagship_reference_has_converged"
    ));

    // --skip overrides matching positional filters
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored flip --skip \"clouds_flip\"",
        "clouds_flip_vs_reference"
    ));
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored flip --skip 'clouds_flip'",
        "house_flip_vs_reference"
    ));

    // --exact applies to both filters and --skip
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored --exact --skip foo foo_bar",
        "foo_bar"
    ));
    assert!(!cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored --exact --skip foo_bar foo_bar",
        "foo_bar"
    ));

    // Value-taking flags like --test-threads 1 do not become positional filters
    assert!(cargo_test_filter_matches_test(
        "cargo test -p xtask -- --ignored --test-threads 1 --color always",
        "any_test_name"
    ));
}

/// `command_covers_ignored_test`, `command_covers_ignored_test_serially`,
/// `any_command_covers_ignored_test`, and
/// `any_command_covers_ignored_test_serially` distinguish parallel vs serial
/// execution across inline commands and wrapper shell scripts.
#[test]
fn command_and_any_command_cover_parallel_and_serial_ignored_tests() {
    let fixture = TempFixtureDir::create("repo-rules-ignored-cover").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/perf.sh"),
        "#!/bin/sh\nexec cargo test -p xtask -- --ignored --skip browser_test \"$@\"\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/browser.sh"),
        "#!/bin/sh\nexec cargo test -p xtask -- --ignored --test-threads=1 browser_test \"$@\"\n",
    )
    .unwrap();

    assert_eq!(
        command_covers_ignored_test(fixture.path(), "sh scripts/perf.sh", "xtask", "simd_test"),
        Ok(true)
    );
    assert_eq!(
        command_covers_ignored_test(
            fixture.path(),
            "sh scripts/perf.sh",
            "xtask",
            "browser_test"
        ),
        Ok(false)
    );
    assert_eq!(
        command_covers_ignored_test_serially(
            fixture.path(),
            "sh scripts/perf.sh",
            "xtask",
            "simd_test"
        ),
        Ok(false)
    );
    assert_eq!(
        command_covers_ignored_test_serially(
            fixture.path(),
            "sh scripts/browser.sh",
            "xtask",
            "browser_test"
        ),
        Ok(true)
    );

    let cmds = vec![
        "cargo fmt --all -- --check".to_string(),
        "sh scripts/perf.sh".to_string(),
        "sh scripts/browser.sh".to_string(),
    ];
    assert_eq!(
        any_command_covers_ignored_test(fixture.path(), &cmds, "xtask", "simd_test"),
        Ok(true)
    );
    assert_eq!(
        any_command_covers_ignored_test(fixture.path(), &cmds, "xtask", "other_crate_test"),
        Ok(true)
    );
    assert_eq!(
        any_command_covers_ignored_test(fixture.path(), &cmds, "other-crate", "simd_test"),
        Ok(false)
    );
    assert_eq!(
        any_command_covers_ignored_test_serially(fixture.path(), &cmds, "xtask", "browser_test"),
        Ok(true)
    );
    assert_eq!(
        any_command_covers_ignored_test_serially(fixture.path(), &cmds, "xtask", "simd_test"),
        Ok(false)
    );
}

/// `load_workspace_gate_sources` loads CI, `scripts/check-all.sh`, and
/// `.codeyam/editor.json` from the workspace root and errors when any file is
/// absent.
#[test]
fn load_workspace_gate_sources_reads_real_workspace_and_errors_when_missing() {
    let (ci, check_all, editor) = load_workspace_gate_sources(&repo_root()).unwrap();
    assert!(ci.contains("jobs:"));
    assert!(check_all.contains("cargo test --workspace"));
    assert!(editor.get("testRunners").is_some());

    let empty = TempFixtureDir::create("repo-rules-gate-sources-empty").unwrap();
    assert!(load_workspace_gate_sources(empty.path()).is_err());
}
