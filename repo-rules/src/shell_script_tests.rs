use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use super::*;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

const SAMPLE_STAGED_SCRIPT: &str = r#"#!/bin/sh
set -e

BROWSER_TESTS="
site/integration/shadow-parity.test.js
site/integration/browser-bench.test.js
"

run_lint() {
  cargo fmt --all -- --check
  # Nested case inside a function must not confuse the top-level dispatcher
  case "$1" in
    foo) echo ignored ;;
  esac
}

run_budgets() {
  sh scripts/check-realtime-budgets.sh
  sh scripts/check-reference-convergence.sh
}

run_opt() {
  cargo test --workspace
  if [ "${SIMBIGUITY_E2E_SCAFFOLD:-0}" = "1" ]; then
    cargo test -p xtask -- --ignored
  fi
}

case "${1:-all}" in
  all)
    run_lint
    run_opt
    run_budgets
    ;;
  lint|fmt)
    run_lint
    ;;
  budgets)
    run_budgets
    ;;
  *)
    echo "Usage: sh scripts/check-all.sh [lint|budgets]" >&2
    exit 2
    ;;
esac
"#;

/// `extract_stage_commands` expands named stages, alternation arms, and default
/// `"all"` on staged scripts while returning empty for unknown stages and
/// preserving flat-script extraction when no top-level `case` dispatcher exists.
#[test]
fn extract_stage_commands_handles_staged_flat_unknown_and_nested_cases() {
    assert_eq!(
        extract_stage_commands(SAMPLE_STAGED_SCRIPT, Some("lint")),
        vec![
            "cargo fmt --all -- --check",
            "case \"$1\" in",
            "foo) echo ignored ;;",
            "esac"
        ]
    );
    assert_eq!(
        extract_stage_commands(SAMPLE_STAGED_SCRIPT, Some("fmt")),
        extract_stage_commands(SAMPLE_STAGED_SCRIPT, Some("lint"))
    );
    assert_eq!(
        extract_stage_commands(SAMPLE_STAGED_SCRIPT, Some("budgets")),
        vec![
            "sh scripts/check-realtime-budgets.sh",
            "sh scripts/check-reference-convergence.sh",
        ]
    );
    assert!(extract_stage_commands(SAMPLE_STAGED_SCRIPT, Some("unknown-stage")).is_empty());

    let default_cmds = extract_stage_commands(SAMPLE_STAGED_SCRIPT, None);
    assert!(default_cmds.contains(&"cargo fmt --all -- --check".to_string()));
    assert!(default_cmds.contains(&"cargo test --workspace".to_string()));
    assert!(default_cmds.contains(&"sh scripts/check-realtime-budgets.sh".to_string()));
    assert!(
        !default_cmds.iter().any(|c| c.contains("--ignored")),
        "opt-in env-flag blocks must stay skipped inside expanded functions"
    );
    assert_eq!(extract_shell_commands(SAMPLE_STAGED_SCRIPT), default_cmds);

    let flat = "#!/bin/sh\nset -eu\ncargo clippy\n";
    assert_eq!(
        extract_stage_commands(flat, Some("any-stage")),
        vec!["cargo clippy"]
    );
}

/// `extract_stage_commands` bounds mutual function recursion so cyclic helper
/// definitions terminate cleanly instead of overflowing the stack.
#[test]
fn extract_stage_commands_guards_against_recursive_function_cycles() {
    let cyclic = r#"#!/bin/sh
a() {
  b
}
b() {
  a
}
case "${1:-all}" in
  all)
    a
    ;;
esac
"#;
    assert!(extract_stage_commands(cyclic, Some("all")).is_empty());
}

/// `strip_exec_prefix`, `invoked_shell_script`, `invoked_repo_script_with_arg`,
/// and `invoked_repo_script` accurately parse repo-local shell invocations with
/// and without stage arguments while rejecting unrelated commands.
#[test]
fn shell_invocation_parsers_split_script_and_optional_stage_arg() {
    assert_eq!(
        strip_exec_prefix("  exec sh scripts/a.sh"),
        "sh scripts/a.sh"
    );
    assert_eq!(strip_exec_prefix("cargo test"), "cargo test");

    assert_eq!(
        invoked_shell_script("sh scripts/check-extra.sh"),
        Some("scripts/check-extra.sh")
    );
    assert_eq!(invoked_shell_script("sh scripts/check-all.sh lint"), None);
    assert_eq!(invoked_shell_script("bash scripts/check-extra.sh"), None);

    assert_eq!(
        invoked_repo_script_with_arg("sh scripts/check-all.sh budgets"),
        Some(("scripts/check-all.sh", Some("budgets")))
    );
    assert_eq!(
        invoked_repo_script_with_arg("bash scripts/run.sh"),
        Some(("scripts/run.sh", None))
    );
    assert_eq!(
        invoked_repo_script_with_arg("sh scripts/check-all.sh lint extra"),
        Some(("scripts/check-all.sh", Some("lint")))
    );
    assert_eq!(
        invoked_repo_script_with_arg("sh scripts/not-shell.txt"),
        None
    );
    assert_eq!(invoked_repo_script_with_arg("cargo test --workspace"), None);

    assert_eq!(
        invoked_repo_script("sh scripts/check-all.sh budgets"),
        Some("scripts/check-all.sh")
    );
    assert_eq!(invoked_repo_script("node --test"), None);
}

/// `command_or_script_matches` matches direct commands, follows staged nested
/// scripts with per-script context, ignores missing files, and stops on cycles.
#[test]
fn command_or_script_matches_follows_stages_and_bounds_cycles() {
    let fixture = TempFixtureDir::create("repo-rules-shell-match").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/staged.sh"),
        r#"#!/bin/sh
run_a() {
  echo alpha
}
run_b() {
  sh scripts/leaf.sh
}
case "${1:-all}" in
  a) run_a ;;
  b) run_b ;;
esac
"#,
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/leaf.sh"),
        "#!/bin/sh\nexec target-cmd --ok\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join("scripts/cycle.sh"),
        "#!/bin/sh\nsh scripts/cycle.sh\n",
    )
    .unwrap();

    let is_target = |line: &str, (): &()| line == "target-cmd --ok";
    assert_eq!(
        command_or_script_matches(
            fixture.path(),
            "exec target-cmd --ok",
            0,
            &(),
            &|_| (),
            &is_target
        ),
        Ok(true)
    );
    assert_eq!(
        command_or_script_matches(
            fixture.path(),
            "sh scripts/staged.sh b",
            0,
            &(),
            &|_| (),
            &is_target
        ),
        Ok(true)
    );
    assert_eq!(
        command_or_script_matches(
            fixture.path(),
            "sh scripts/staged.sh a",
            0,
            &(),
            &|_| (),
            &is_target
        ),
        Ok(false)
    );
    assert_eq!(
        command_or_script_matches(
            fixture.path(),
            "sh scripts/absent.sh",
            0,
            &(),
            &|_| (),
            &is_target
        ),
        Ok(false)
    );
    assert_eq!(
        command_or_script_matches(
            fixture.path(),
            "sh scripts/cycle.sh",
            0,
            &(),
            &|_| (),
            &is_target
        ),
        Ok(false)
    );
}

/// `steps_after_workspace_test` returns only executable commands strictly after
/// `cargo test --workspace` and `None` when the workspace test line is absent.
#[test]
fn steps_after_workspace_test_slices_commands_after_parallel_tests() {
    assert_eq!(
        steps_after_workspace_test(
            "#!/bin/sh\ncargo fmt\ncargo test --workspace\nsh scripts/b.sh\n"
        ),
        Some(vec!["sh scripts/b.sh".to_string()])
    );
    assert_eq!(
        steps_after_workspace_test("#!/bin/sh\ncargo fmt\nsh scripts/b.sh\n"),
        None
    );
    assert_eq!(
        steps_after_workspace_test(SAMPLE_STAGED_SCRIPT),
        Some(vec![
            "sh scripts/check-realtime-budgets.sh".to_string(),
            "sh scripts/check-reference-convergence.sh".to_string(),
        ])
    );
}

/// `extract_browser_tests_list` parses multiline and inline `BROWSER_TESTS`
/// assignments while skipping comments and blank lines, and returns empty when
/// the variable is absent.
#[test]
fn extract_browser_tests_list_parses_multiline_inline_and_absent_lists() {
    assert_eq!(
        extract_browser_tests_list(SAMPLE_STAGED_SCRIPT),
        vec![
            "site/integration/shadow-parity.test.js",
            "site/integration/browser-bench.test.js",
        ]
    );
    assert_eq!(
        extract_browser_tests_list("BROWSER_TESTS=\"a.test.js b.test.js\"\n"),
        vec!["a.test.js", "b.test.js"]
    );
    assert!(extract_browser_tests_list("#!/bin/sh\necho hi\n").is_empty());
}

fn collect_site_test_js(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("node_modules") {
                continue;
            }
            collect_site_test_js(root, &path, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".test.js"))
        {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
}

/// Verifies the real `scripts/check-all.sh` stage contracts: unknown stage
/// exits 2, each named stage isolates its checks without duplicating
/// `build-site.sh` or budget/convergence scripts, and `BROWSER_TESTS` is a
/// valid, duplicate-free, complete partition of every browser-launching test
/// under `site/`.
#[test]
fn check_all_stages_and_browser_tests_partition_site_tests() {
    let root = repo_root();
    let script_path = root.join("scripts/check-all.sh");
    let script = fs::read_to_string(&script_path).expect("scripts/check-all.sh must be readable");

    let bad_stage = Command::new("sh")
        .current_dir(&root)
        .arg(&script_path)
        .arg("not-a-real-stage")
        .output()
        .expect("sh scripts/check-all.sh not-a-real-stage should run");
    assert_eq!(
        bad_stage.status.code(),
        Some(2),
        "unknown stage must exit with code 2, stderr: {}",
        String::from_utf8_lossy(&bad_stage.stderr)
    );
    assert!(
        String::from_utf8_lossy(&bad_stage.stderr).contains("Usage:"),
        "unknown stage must print usage guidance to stderr"
    );

    for stage in ["all", "lint", "rust-tests", "site", "browser", "budgets"] {
        let cmds = extract_stage_commands(&script, Some(stage));
        assert!(
            !cmds.is_empty(),
            "stage `{stage}` in scripts/check-all.sh must expand to at least one command"
        );
    }

    let budgets_cmds = extract_stage_commands(&script, Some("budgets"));
    assert!(budgets_cmds
        .iter()
        .any(|c| c == "sh scripts/check-realtime-budgets.sh"));
    assert!(budgets_cmds
        .iter()
        .any(|c| c == "sh scripts/check-reference-convergence.sh"));

    let site_cmds = extract_stage_commands(&script, Some("site"));
    assert!(site_cmds.iter().any(|c| c == "sh scripts/build-site.sh"));

    for non_budget in ["lint", "rust-tests", "site", "browser"] {
        let cmds = extract_stage_commands(&script, Some(non_budget));
        assert!(
            !cmds.iter().any(|c| c.contains("check-realtime-budgets.sh")
                || c.contains("check-reference-convergence.sh")),
            "stage `{non_budget}` must not duplicate budget/convergence scripts: {cmds:?}"
        );
    }
    for non_site in ["lint", "rust-tests", "browser", "budgets"] {
        let cmds = extract_stage_commands(&script, Some(non_site));
        assert!(
            !cmds.iter().any(|c| c.contains("build-site.sh")),
            "stage `{non_site}` must not duplicate build-site.sh: {cmds:?}"
        );
    }

    let browser_tests = extract_browser_tests_list(&script);
    assert!(
        !browser_tests.is_empty(),
        "scripts/check-all.sh must declare BROWSER_TESTS"
    );
    let browser_set: BTreeSet<&str> = browser_tests.iter().map(String::as_str).collect();
    assert_eq!(
        browser_set.len(),
        browser_tests.len(),
        "BROWSER_TESTS must not contain duplicates"
    );

    let mut all_site_tests = Vec::new();
    collect_site_test_js(&root, &root.join("site"), &mut all_site_tests);
    all_site_tests.sort();
    let all_set: BTreeSet<&str> = all_site_tests.iter().map(String::as_str).collect();

    for entry in &browser_tests {
        assert!(
            root.join(entry).is_file(),
            "BROWSER_TESTS entry does not exist on disk: {entry}"
        );
        assert!(
            all_set.contains(entry.as_str()),
            "BROWSER_TESTS entry must be a site/**/*.test.js file: {entry}"
        );
    }

    // Every site test that launches Chromium/Playwright/WebGL2/WebGPU must live in BROWSER_TESTS.
    const BROWSER_LAUNCH_MARKERS: &[&str] = &[
        "runInWebGL2Browser",
        "evaluateWithCdp",
        "SHADOW_PARITY_REQUIRED",
        "WEBGPU_PARITY_REQUIRED",
        "scripts/browser-bench/runner.js",
        "scripts/realism/restir-gi-verify.js",
        "scripts/shader-parity/webgl2-harness.js",
    ];
    for rel in &all_site_tests {
        let text = fs::read_to_string(root.join(rel)).unwrap();
        let launches_browser = BROWSER_LAUNCH_MARKERS.iter().any(|m| text.contains(m));
        if launches_browser {
            assert!(
                browser_set.contains(rel.as_str()),
                "browser-launching test {rel} is missing from BROWSER_TESTS in scripts/check-all.sh"
            );
        }
    }

    let site_only: Vec<&str> = all_site_tests
        .iter()
        .map(String::as_str)
        .filter(|p| !browser_set.contains(p))
        .collect();
    assert_eq!(
        site_only.len() + browser_set.len(),
        all_site_tests.len(),
        "site + browser stages must form a disjoint union of all site/**/*.test.js files"
    );
}

/// `find_grep_q_pipe_lines` catches `| grep -q` regardless of whitespace around
/// the pipe while ignoring comments, direct file `grep -q`, logical-OR `||`,
/// and whole-stream consumers (`grep -c`, `awk`).
#[test]
fn find_grep_q_pipe_lines_flags_pipes_and_ignores_comments_and_safe_consumers() {
    let sample = "\
#!/bin/sh
# comment | grep -q ignored
if grep -q 'pat' file; then echo ok; fi
cmd || grep -q 'pat' file
llvm-objdump -d f.wasm | grep -c 'memory\\.atomic\\.' || true
llvm-objdump -d f.wasm | grep -q 'memory\\.atomic\\.'
foo|grep   -q bar
";
    assert_eq!(find_grep_q_pipe_lines(sample), vec![6, 7]);
    assert!(find_grep_q_pipe_lines("").is_empty());
}

/// Build scripts must not pipe a producer into `grep -q`: grep exits on the
/// first match and closes the pipe, so a large producer such as
/// `llvm-objdump -d` dies with "LLVM ERROR: IO failure on output stream:
/// Broken pipe", which buries real failures in CI logs. Read the whole stream
/// instead (`grep -c … || true`, or `awk '… END { exit !found }'`).
#[test]
fn build_scripts_never_pipe_into_grep_q() {
    let root = repo_root();
    let mut offenders = Vec::new();
    for entry in fs::read_dir(root.join("scripts")).expect("scripts/ is readable") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sh") {
            continue;
        }
        let text = fs::read_to_string(&path).expect("script is readable");
        for line_no in find_grep_q_pipe_lines(&text) {
            offenders.push(format!("{}:{}", path.display(), line_no));
        }
    }
    assert!(
        offenders.is_empty(),
        "pipe into `grep -q` closes the producer early (SIGPIPE noise); use `grep -c … || true` or `awk '… END {{ exit !found }}'`: {offenders:?}"
    );
}
