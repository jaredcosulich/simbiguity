use std::fs;

use super::*;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

const VALID_PARALLEL_CI: &str = r#"name: CI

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
    needs: site
    runs-on: ubuntu-latest
    steps:
      - name: Ensure Chromium for WebGL2 shader parity
        run: |
          echo "CHROME_PATH=/usr/bin/chromium" >> "$GITHUB_ENV"
      - name: Browser suites
        env:
          SHADOW_PARITY_REQUIRED: "1"
          WEBGPU_PARITY_REQUIRED: "1"
        run: sh scripts/check-all.sh browser

  budgets:
    runs-on: ubuntu-latest
    steps:
      - name: Budgets
        run: sh scripts/check-all.sh budgets

  package:
    needs:
      - lint
      - rust-tests
      - site
      - browser
      - budgets
    runs-on: ubuntu-latest
    steps:
      - name: Verify
        run: cargo run -p xtask -- publish --dry-run
"#;

fn write_staged_check_all_fixture(root: &std::path::Path) {
    fs::create_dir_all(root.join("scripts")).unwrap();
    fs::write(
        root.join("scripts/check-all.sh"),
        r#"#!/bin/sh
run_lint() {
  cargo fmt --all -- --check
}
run_site() {
  sh scripts/build-site.sh
}
run_rust_tests() {
  cargo test --workspace
}
run_browser() {
  node --test site/integration/shadow-parity.test.js
}
run_budgets() {
  sh scripts/check-realtime-budgets.sh
  sh scripts/check-reference-convergence.sh
}
case "${1:-all}" in
  all)
    run_lint
    run_site
    run_rust_tests
    run_budgets
    run_browser
    ;;
  lint) run_lint ;;
  site) run_site ;;
  rust-tests) run_rust_tests ;;
  browser) run_browser ;;
  budgets) run_budgets ;;
esac
"#,
    )
    .unwrap();
    fs::write(
        root.join("scripts/build-site.sh"),
        "#!/bin/sh\necho build\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/check-realtime-budgets.sh"),
        "#!/bin/sh\necho rt\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/check-reference-convergence.sh"),
        "#!/bin/sh\necho conv\n",
    )
    .unwrap();
}

/// `extract_ci_run_commands` extracts single-line, quoted, list-prefixed, and
/// block-scalar `run:` commands while skipping comments and unrelated keys.
#[test]
fn extract_ci_run_commands_parses_inline_quoted_and_block_steps() {
    let yaml = r#"
jobs:
  a:
    steps:
      - name: Single
        run: sh scripts/check-all.sh lint
      - run: 'sh scripts/check-all.sh budgets'
      - name: Block
        run: |
          # ignored comment
          test -f rust-toolchain.toml
          echo done
"#;
    assert_eq!(
        extract_ci_run_commands(yaml),
        vec![
            "sh scripts/check-all.sh lint",
            "sh scripts/check-all.sh budgets",
            "test -f rust-toolchain.toml",
            "echo done",
        ]
    );
    assert!(extract_ci_run_commands("").is_empty());
}

/// `parse_ci_workflow` captures top-level `concurrency`, per-job `runs-on`,
/// inline/scalar/multiline `needs`, `env` keys, step names, and `run` commands.
#[test]
fn parse_ci_workflow_extracts_concurrency_jobs_needs_env_and_steps() {
    let wf = parse_ci_workflow(VALID_PARALLEL_CI);
    assert_eq!(
        wf.concurrency,
        Some(CiConcurrency {
            group: Some("ci-${{ github.ref }}".into()),
            cancel_in_progress: true,
        })
    );
    assert_eq!(wf.jobs.len(), 6);

    let browser = wf.jobs.iter().find(|j| j.id == "browser").unwrap();
    assert_eq!(browser.runs_on.as_deref(), Some("ubuntu-latest"));
    assert_eq!(browser.needs, vec!["site"]);
    assert!(browser
        .step_names
        .iter()
        .any(|s| s == CHROMIUM_SETUP_STEP_NAME));
    assert_eq!(
        browser.env_keys,
        vec!["SHADOW_PARITY_REQUIRED", "WEBGPU_PARITY_REQUIRED"]
    );
    assert!(browser
        .run_commands
        .iter()
        .any(|c| c == "sh scripts/check-all.sh browser"));

    let pkg = wf.jobs.iter().find(|j| j.id == "package").unwrap();
    assert_eq!(
        pkg.needs,
        vec!["lint", "rust-tests", "site", "browser", "budgets"]
    );
    assert_eq!(parse_ci_workflow(""), CiWorkflow::default());
}

/// `is_free_github_runner` allows only standard free GitHub-hosted runners and
/// rejects paid larger runners and self-hosted runners.
#[test]
fn is_free_github_runner_accepts_standard_and_rejects_paid_or_self_hosted() {
    for free in [
        "ubuntu-latest",
        "ubuntu-24.04",
        "macos-latest",
        "macos-15",
        "windows-latest",
    ] {
        assert!(is_free_github_runner(free), "{free} should be free");
    }
    for non_free in [
        "self-hosted",
        "ubuntu-latest-8-cores",
        "ubuntu-24.04-16core",
        "macos-xlarge",
        "",
    ] {
        assert!(
            !is_free_github_runner(non_free),
            "{non_free} must be rejected"
        );
    }
}

/// `count_ci_script_invocations` expands staged `scripts/check-all.sh <stage>`
/// invocations accurately so single-run checks return 1 and duplicated checks
/// return 2.
#[test]
fn count_ci_script_invocations_distinguishes_once_from_duplicate_runs() {
    let fixture = TempFixtureDir::create("repo-rules-ci-count").unwrap();
    write_staged_check_all_fixture(fixture.path());

    assert_eq!(
        count_ci_script_invocations(
            fixture.path(),
            VALID_PARALLEL_CI,
            "scripts/check-realtime-budgets.sh"
        ),
        Ok(1)
    );
    assert_eq!(
        count_ci_script_invocations(fixture.path(), VALID_PARALLEL_CI, "scripts/build-site.sh"),
        Ok(1)
    );

    let duplicated = r#"
jobs:
  rust:
    steps:
      - run: sh scripts/check-all.sh
      - run: sh scripts/check-realtime-budgets.sh
"#;
    assert_eq!(
        count_ci_script_invocations(
            fixture.path(),
            duplicated,
            "scripts/check-realtime-budgets.sh"
        ),
        Ok(2)
    );
    assert_eq!(
        count_ci_script_invocations(fixture.path(), "", "scripts/build-site.sh"),
        Ok(0)
    );
}

/// `find_ci_parallel_layout_issues` accepts a valid parallel free-runner
/// workflow and flags missing concurrency, paid runners, bare `check-all.sh`,
/// duplicate budget steps, non-isolated `budgets`, and missing `package` needs.
#[test]
fn find_ci_parallel_layout_issues_accepts_valid_and_flags_regressions() {
    let fixture = TempFixtureDir::create("repo-rules-ci-layout").unwrap();
    write_staged_check_all_fixture(fixture.path());

    assert_eq!(
        find_ci_parallel_layout_issues(fixture.path(), VALID_PARALLEL_CI),
        Ok(Vec::new())
    );

    let monolith = r#"name: CI
jobs:
  rust:
    runs-on: self-hosted
    steps:
      - name: Ensure Chromium for WebGL2 shader parity
        run: echo ok
      - run: sh scripts/check-all.sh
      - run: sh scripts/check-realtime-budgets.sh
      - run: sh scripts/check-reference-convergence.sh
  package:
    needs: [rust]
    runs-on: ubuntu-latest-8-cores
    steps:
      - run: cargo run -p xtask -- publish --dry-run
"#;
    let issues = find_ci_parallel_layout_issues(fixture.path(), monolith).unwrap();
    assert!(issues.iter().any(|m| m.contains("concurrency")));
    assert!(issues.iter().any(|m| m.contains("self-hosted")));
    assert!(issues.iter().any(|m| m.contains("ubuntu-latest-8-cores")));
    assert!(issues.iter().any(|m| m.contains("un-staged")));
    assert!(issues
        .iter()
        .any(|m| m.contains("outside the dedicated `browser` job")));
    assert!(issues
        .iter()
        .any(|m| m.contains("scripts/check-realtime-budgets.sh") && m.contains("found 2")));
    assert!(issues
        .iter()
        .any(|m| m.contains("scripts/check-reference-convergence.sh") && m.contains("found 2")));
    assert!(issues
        .iter()
        .any(|m| m.contains("job `package` missing `budgets`")));

    let dependent_budgets = VALID_PARALLEL_CI.replace(
        "  budgets:\n    runs-on: ubuntu-latest",
        "  budgets:\n    needs: [site]\n    runs-on: ubuntu-latest",
    );
    let dep_issues = find_ci_parallel_layout_issues(fixture.path(), &dependent_budgets).unwrap();
    assert!(dep_issues
        .iter()
        .any(|m| m.contains("job `budgets` should run independently")));

    let with_gpu_gallery = format!(
        "{VALID_PARALLEL_CI}\n  gpu-gallery:\n    needs: [site]\n    runs-on: macos-latest\n    steps:\n      - name: Install Playwright for the real-GPU gallery\n        run: npm --prefix \"$RUNNER_TEMP/playwright-deps\" install --no-save playwright\n      - name: Real-GPU health sweep and flagship walk\n        run: node scripts/browser-bench-runner.js --health-gallery gallery --gpu-mode hardware\n"
    );
    assert_eq!(
        find_ci_parallel_layout_issues(fixture.path(), &with_gpu_gallery),
        Ok(Vec::new())
    );

    let bad_gpu_gallery = format!(
        "{with_gpu_gallery}      - name: Rebuild site\n        run: sh scripts/build-site.sh\n"
    );
    let bad_gpu_issues = find_ci_parallel_layout_issues(fixture.path(), &bad_gpu_gallery).unwrap();
    assert!(bad_gpu_issues
        .iter()
        .any(|m| m.contains("scripts/build-site.sh") && m.contains("found 2")));
}

/// Required acceptance test `gpu_gallery_job_passes_ci_layout_rules`: verifies
/// the real `.github/workflows/ci.yml` with the `gpu-gallery` job passes
/// `find_ci_parallel_layout_issues` with zero issues and stays advisory.
#[test]
fn gpu_gallery_job_passes_ci_layout_rules() {
    let root = repo_root();
    let ci_yaml = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect(".github/workflows/ci.yml must be readable");

    let issues = find_ci_parallel_layout_issues(&root, &ci_yaml)
        .expect("CI workflow layout audit must succeed");
    assert_eq!(
        issues.len(),
        0,
        "real .github/workflows/ci.yml violated CI layout rules:\n  {}",
        issues.join("\n  ")
    );

    let wf = parse_ci_workflow(&ci_yaml);
    let gpu_gallery = wf
        .jobs
        .iter()
        .find(|j| j.id == "gpu-gallery")
        .expect("gpu-gallery job must exist in .github/workflows/ci.yml");
    assert_eq!(gpu_gallery.runs_on.as_deref(), Some("macos-latest"));
    assert!(gpu_gallery.needs.iter().any(|n| n == "site"));
    assert!(!gpu_gallery
        .step_names
        .iter()
        .any(|s| s == CHROMIUM_SETUP_STEP_NAME));
    let pkg = wf
        .jobs
        .iter()
        .find(|j| j.id == "package")
        .expect("package job");
    assert!(
        !pkg.needs.iter().any(|n| n == "gpu-gallery"),
        "gpu-gallery must remain advisory and not gate package"
    );
}

/// Verifies the repository's real `.github/workflows/ci.yml` runs the five
/// `scripts/check-all.sh` stage jobs in parallel on free standard runners,
/// cancels superseded runs, runs build-site/budgets/convergence once each,
/// shares built `site/pkg` artifacts from `site` to `rust-tests` and `browser`,
/// and gates `package` on all five stages.
#[test]
fn ci_workflow_runs_parallel_free_jobs_once_each() {
    let root = repo_root();
    let ci_yaml = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect(".github/workflows/ci.yml must be readable");

    let issues = find_ci_parallel_layout_issues(&root, &ci_yaml)
        .expect("CI workflow layout audit must succeed");
    assert!(
        issues.is_empty(),
        "real .github/workflows/ci.yml violated parallel free-runner contract:\n  {}",
        issues.join("\n  ")
    );

    let wf = parse_ci_workflow(&ci_yaml);
    let rust_tests = wf
        .jobs
        .iter()
        .find(|j| j.id == "rust-tests")
        .expect("rust-tests job");
    let browser = wf
        .jobs
        .iter()
        .find(|j| j.id == "browser")
        .expect("browser job");
    assert!(
        rust_tests.needs.iter().any(|n| n == "site"),
        "rust-tests must depend on site so it downloads site-pkg instead of rebuilding WASM"
    );
    assert!(
        browser.needs.iter().any(|n| n == "site"),
        "browser must depend on site so it downloads site-pkg instead of rebuilding WASM"
    );
    assert!(
        wf.jobs.iter().any(|j| j.id == "timing-ratio-arm64"),
        "timing-ratio-arm64 job must remain present"
    );
}

fn verify_codeyam_protection_commands(yaml: &str) -> usize {
    let cmds = extract_ci_run_commands(yaml);
    let has_no_deferred = cmds
        .iter()
        .any(|c| c.contains("verify-no-deferred-finalize"));
    let has_full = cmds.iter().any(|c| c.contains("verify-full-finalize"));
    assert_eq!(
        usize::from(has_no_deferred) + usize::from(has_full),
        count_codeyam_finalize_gates(yaml)
    );
    count_codeyam_finalize_gates(yaml)
}

/// Required acceptance test `codeyam_protection_runs_both_finalize_gates`:
/// verifies `.github/workflows/codeyam-protection.yml` triggers on both
/// `pull_request` and `push` to `main` and runs both `verify-no-deferred-finalize`
/// and `verify-full-finalize`, and that dropping either gate or trigger is caught.
#[test]
fn codeyam_protection_runs_both_finalize_gates() {
    let root = repo_root();
    let yaml = fs::read_to_string(root.join(".github/workflows/codeyam-protection.yml"))
        .expect(".github/workflows/codeyam-protection.yml must be readable");

    assert_eq!(
        verify_codeyam_protection_commands(&yaml),
        2,
        "codeyam-protection.yml must invoke both verify-no-deferred-finalize and verify-full-finalize"
    );
    let issues = find_codeyam_protection_issues(&yaml);
    assert!(
        issues.is_empty(),
        "real codeyam-protection.yml violated protection gate contract:\n  {}",
        issues.join("\n  ")
    );

    let without_full = yaml.replace("verify-full-finalize", "echo skipped");
    assert_eq!(verify_codeyam_protection_commands(&without_full), 1);
    assert!(find_codeyam_protection_issues(&without_full)
        .iter()
        .any(|m| m.contains("verify-full-finalize")));

    let without_push = yaml.replace("  push:\n    branches: [main]\n", "");
    assert!(find_codeyam_protection_issues(&without_push)
        .iter()
        .any(|m| m.contains("`push` targeting `main`")));

    let multiline = "on:\n  pull_request:\n    branches:\n      - main\n  push:\n    branches:\n      - main\njobs:\n  gate:\n    steps:\n      - run: codeyam-editor editor verify-no-deferred-finalize\n      - run: codeyam-editor editor verify-full-finalize\n";
    assert_eq!(verify_codeyam_protection_commands(multiline), 2);
    assert!(find_codeyam_protection_issues(multiline).is_empty());
    assert!(extract_ci_on_branch_triggers("").is_empty());
}
