//! Unit and repository-rule tests for `strategy.matrix.shard` parsing and
//! `BROWSER_SHARD` CI layout enforcement on `.github/workflows/ci.yml`.

use std::fs;

use super::*;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

const SHARDED_PARALLEL_CI: &str = r#"name: CI

on:
  push:
    branches: [main]
  pull_request:

concurrency:
  group: ci-${{ github.ref }}
  cancel-in-progress: true

jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - name: Lint
        run: sh scripts/check-all.sh lint

  site:
    runs-on: ubuntu-latest
    steps:
      - name: Site
        run: sh scripts/check-all.sh site

  rust-tests:
    needs: [site]
    runs-on: ubuntu-latest
    steps:
      - name: Rust tests
        run: sh scripts/check-all.sh rust-tests

  browser:
    needs: [site]
    runs-on: ubuntu-latest
    timeout-minutes: 60
    strategy:
      fail-fast: false
      matrix:
        shard: [1, 2, 3, 4]
    steps:
      - name: Ensure Chromium for WebGL2 shader parity
        run: echo ok
      - name: Browser suites
        env:
          SHADOW_PARITY_REQUIRED: "1"
          WEBGPU_PARITY_REQUIRED: "1"
          BROWSER_SHARD: ${{ matrix.shard }}
        run: sh scripts/check-all.sh browser

  budgets:
    runs-on: ubuntu-latest
    steps:
      - name: Budgets
        run: sh scripts/check-all.sh budgets

  package:
    needs: [lint, rust-tests, site, browser, budgets]
    runs-on: ubuntu-latest
    steps:
      - name: Verify
        run: cargo run -p xtask -- publish --dry-run
"#;

fn write_minimal_check_all_fixture(root: &std::path::Path) {
    fs::create_dir_all(root.join("scripts")).unwrap();
    fs::write(
        root.join("scripts/check-all.sh"),
        "#!/bin/sh\ncase \"${1:-all}\" in\n  lint) cargo fmt ;;\n  site) sh scripts/build-site.sh ;;\n  rust-tests) cargo test ;;\n  browser) node --test site/integration/shadow-parity.test.js ;;\n  budgets)\n    sh scripts/check-realtime-budgets.sh\n    sh scripts/check-reference-convergence.sh\n    ;;\nesac\n",
    )
    .unwrap();
    for helper in [
        "scripts/build-site.sh",
        "scripts/check-realtime-budgets.sh",
        "scripts/check-reference-convergence.sh",
    ] {
        fs::write(root.join(helper), "#!/bin/sh\necho ok\n").unwrap();
    }
}

/// `parse_ci_workflow` parses job-level `strategy.fail-fast` and inline or
/// multiline `strategy.matrix.shard` lists without leaking parser state into
/// subsequent steps or jobs.
#[test]
fn parse_ci_workflow_extracts_strategy_matrix_shards_and_fail_fast() {
    let wf = parse_ci_workflow(SHARDED_PARALLEL_CI);
    let browser = wf.jobs.iter().find(|j| j.id == "browser").unwrap();
    assert_eq!(browser.fail_fast, Some(false));
    assert_eq!(browser.matrix_shards, vec!["1", "2", "3", "4"]);
    assert!(browser.env_keys.iter().any(|k| k == "BROWSER_SHARD"));
    assert!(browser
        .run_commands
        .iter()
        .any(|c| c == "sh scripts/check-all.sh browser"));

    // Following job must not inherit strategy state.
    let budgets = wf.jobs.iter().find(|j| j.id == "budgets").unwrap();
    assert_eq!(budgets.fail_fast, None);
    assert!(budgets.matrix_shards.is_empty());

    // Multiline YAML list for `matrix.shard` and `fail-fast: true`.
    let multiline = r#"jobs:
  browser:
    runs-on: ubuntu-latest
    strategy:
      fail-fast: true
      matrix:
        shard:
          - 1
          - "2"
          - '3'
    steps:
      - name: Run
        run: sh scripts/check-all.sh browser
  after:
    runs-on: ubuntu-latest
    steps:
      - run: echo after
"#;
    let multi_wf = parse_ci_workflow(multiline);
    let multi_browser = &multi_wf.jobs[0];
    assert_eq!(multi_browser.fail_fast, Some(true));
    assert_eq!(multi_browser.matrix_shards, vec!["1", "2", "3"]);
    assert_eq!(
        multi_browser.run_commands,
        vec!["sh scripts/check-all.sh browser"]
    );
    assert!(multi_wf.jobs[1].matrix_shards.is_empty());
    assert_eq!(multi_wf.jobs[1].fail_fast, None);
}

/// `find_ci_parallel_layout_issues` accepts a matrix-sharded `browser` job
/// that sets `BROWSER_SHARD` and flags a matrix-sharded `browser` job that
/// omits `BROWSER_SHARD`.
#[test]
fn matrixed_browser_job_passes_layout_and_requires_browser_shard_env() {
    let fixture = TempFixtureDir::create("repo-rules-ci-matrix").unwrap();
    write_minimal_check_all_fixture(fixture.path());

    assert_eq!(
        find_ci_parallel_layout_issues(fixture.path(), SHARDED_PARALLEL_CI),
        Ok(Vec::new())
    );

    let missing_env =
        SHARDED_PARALLEL_CI.replace("          BROWSER_SHARD: ${{ matrix.shard }}\n", "");
    let issues = find_ci_parallel_layout_issues(fixture.path(), &missing_env).unwrap();
    assert!(
        issues.iter().any(|m| m.contains("BROWSER_SHARD")),
        "dropping BROWSER_SHARD from a matrixed browser job must fail audit, got: {issues:?}"
    );
}

/// Verifies the repository's real `.github/workflows/ci.yml` configures a
/// 4-way non-fail-fast `browser` matrix passing `BROWSER_SHARD` while keeping
/// the audited command, Chromium setup, `needs: [site]`, and `package.needs`.
#[test]
fn real_ci_browser_job_declares_four_way_shard_matrix() {
    let root = repo_root();
    let ci_yaml = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect(".github/workflows/ci.yml must be readable");

    let issues = find_ci_parallel_layout_issues(&root, &ci_yaml)
        .expect("CI workflow layout audit must succeed");
    assert!(
        issues.is_empty(),
        "real .github/workflows/ci.yml failed layout audit:\n  {}",
        issues.join("\n  ")
    );

    let wf = parse_ci_workflow(&ci_yaml);
    let browser = wf
        .jobs
        .iter()
        .find(|j| j.id == "browser")
        .expect("browser job");
    assert_eq!(browser.fail_fast, Some(false));
    assert_eq!(browser.matrix_shards, vec!["1", "2", "3", "4"]);
    assert!(browser.env_keys.iter().any(|k| k == "BROWSER_SHARD"));
    assert!(browser.needs.iter().any(|n| n == "site"));
    assert!(browser
        .step_names
        .iter()
        .any(|s| s == CHROMIUM_SETUP_STEP_NAME));
    assert!(browser
        .run_commands
        .iter()
        .any(|c| c == "sh scripts/check-all.sh browser"));

    let pkg = wf
        .jobs
        .iter()
        .find(|j| j.id == "package")
        .expect("package job");
    assert!(pkg.needs.iter().any(|n| n == "browser"));
}
