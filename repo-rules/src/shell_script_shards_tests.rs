//! Unit, repo-rule, and real-script tests for `BROWSER_TESTS` shard parsing,
//! CI matrix parity, and `scripts/check-all.sh browser` `BROWSER_SHARD` routing.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use super::*;
use crate::ci_workflow::parse_ci_workflow;
use crate::repo_root;
use crate::static_checks::TempFixtureDir;

/// `extract_browser_test_shards`, `extract_browser_tests_list`, and
/// `count_browser_test_files_without_shard` handle sharded, unsharded, inline,
/// commented, malformed, and absent `BROWSER_TESTS` declarations.
#[test]
fn extract_browser_test_shards_parses_sharded_unsharded_and_absent_lists() {
    let sharded = r#"#!/bin/sh
BROWSER_TESTS="
# comment line
1 site/integration/a.test.js
2 site/integration/b.test.js
site/integration/unsharded.test.js
"
"#;
    let entries = extract_browser_test_shards(sharded);
    assert_eq!(
        entries,
        vec![
            BrowserTestShardEntry {
                shard: Some("1".into()),
                path: "site/integration/a.test.js".into(),
            },
            BrowserTestShardEntry {
                shard: Some("2".into()),
                path: "site/integration/b.test.js".into(),
            },
            BrowserTestShardEntry {
                shard: None,
                path: "site/integration/unsharded.test.js".into(),
            },
        ]
    );
    assert_eq!(
        extract_browser_tests_list(sharded),
        vec![
            "site/integration/a.test.js",
            "site/integration/b.test.js",
            "site/integration/unsharded.test.js",
        ]
    );
    assert_eq!(count_browser_test_files_without_shard(sharded), 1);

    // Inline unsharded list stays backward-compatible.
    let inline = "BROWSER_TESTS=\"a.test.js b.test.js\"\n";
    assert_eq!(
        extract_browser_tests_list(inline),
        vec!["a.test.js", "b.test.js"]
    );
    assert_eq!(count_browser_test_files_without_shard(inline), 2);

    // Missing or unterminated variable yields empty.
    assert!(extract_browser_test_shards("#!/bin/sh\necho hi\n").is_empty());
    assert!(extract_browser_test_shards("BROWSER_TESTS=\"unterminated\n").is_empty());
}

/// `find_browser_shard_issues` accepts a complete valid shard partition and
/// catches empty matrices, duplicate matrix shards, missing shard numbers,
/// unknown shard numbers, duplicate test paths, and empty matrix shards.
#[test]
fn find_browser_shard_issues_flags_missing_duplicate_unknown_and_empty_shards() {
    let matrix = vec!["1".into(), "2".into()];
    let valid = "BROWSER_TESTS=\"\n1 site/a.test.js\n2 site/b.test.js\n\"\n";
    assert!(find_browser_shard_issues(valid, &matrix).is_empty());

    // Empty matrix fails immediately.
    let empty_matrix = find_browser_shard_issues(valid, &[]);
    assert!(empty_matrix
        .iter()
        .any(|m| m.contains("declares no strategy.matrix.shard")));

    // Duplicate matrix shards are reported.
    let dup_matrix = find_browser_shard_issues(valid, &["1".into(), "1".into(), "2".into()]);
    assert!(dup_matrix.iter().any(|m| m.contains("contains duplicates")));

    // Missing shard, unknown shard, duplicate path, and empty shard are all caught.
    let broken = r#"BROWSER_TESTS="
1 site/a.test.js
1 site/a.test.js
site/no-shard.test.js
9 site/bad-shard.test.js
"
"#;
    let issues = find_browser_shard_issues(broken, &matrix);
    assert!(issues.iter().any(|m| m.contains("more than once")));
    assert!(issues.iter().any(|m| m.contains("missing a shard number")));
    assert!(issues.iter().any(|m| m.contains("not in CI matrix")));
    assert!(issues
        .iter()
        .any(|m| m.contains("shard `2` has no assigned test files")));
}

/// Required acceptance test `browser_test_files_without_shard`: verifies the
/// real `scripts/check-all.sh` assigns every `BROWSER_TESTS` file to exactly
/// one shard matching `.github/workflows/ci.yml`'s 4-way `browser` matrix with
/// zero unsharded files and zero empty shards.
#[test]
fn browser_test_files_without_shard() {
    let root = repo_root();
    let script = fs::read_to_string(root.join("scripts/check-all.sh"))
        .expect("scripts/check-all.sh must be readable");
    let ci_yaml = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect(".github/workflows/ci.yml must be readable");

    assert_eq!(
        count_browser_test_files_without_shard(&script),
        0,
        "every BROWSER_TESTS entry in scripts/check-all.sh must have a shard number"
    );

    let wf = parse_ci_workflow(&ci_yaml);
    let browser = wf
        .jobs
        .iter()
        .find(|j| j.id == "browser")
        .expect("browser job in ci.yml");
    assert_eq!(browser.matrix_shards, vec!["1", "2", "3", "4"]);

    let issues = find_browser_shard_issues(&script, &browser.matrix_shards);
    assert!(
        issues.is_empty(),
        "BROWSER_TESTS vs ci.yml browser matrix shard parity failed:\n  {}",
        issues.join("\n  ")
    );
}

fn setup_stubbed_check_all_sandbox(root: &Path, sandbox: &Path) -> std::path::PathBuf {
    fs::create_dir_all(sandbox.join("scripts")).unwrap();
    fs::create_dir_all(sandbox.join("bin")).unwrap();

    let script = fs::read_to_string(root.join("scripts/check-all.sh")).unwrap();
    fs::write(sandbox.join("scripts/check-all.sh"), &script).unwrap();

    for path in extract_browser_tests_list(&script) {
        let full = sandbox.join(&path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, "// stub\n").unwrap();
    }

    let xtask_stub = sandbox.join("scripts/check-xtask-browser.sh");
    fs::write(&xtask_stub, "#!/bin/sh\necho \"XTASK_BROWSER_RAN\"\n").unwrap();

    let node_stub = sandbox.join("bin/node");
    fs::write(&node_stub, "#!/bin/sh\necho \"NODE_CALL: $*\"\n").unwrap();
    fs::set_permissions(&node_stub, fs::Permissions::from_mode(0o755)).unwrap();

    sandbox.join("bin")
}

/// Real-script end-to-end test of `scripts/check-all.sh browser`: invalid
/// `BROWSER_SHARD` exits 2 with `Usage:`, each shard `1..4` runs only its
/// assigned files and prints its shard banner, `browser-bench.test.js` runs
/// last inside shard 3, `check-xtask-browser.sh` runs only in shard 4 (and
/// unsharded), and unset `BROWSER_SHARD` runs all 15 files plus xtask.
#[test]
fn check_all_browser_shard_env_validation_and_routing() {
    let root = repo_root();
    let real_script = root.join("scripts/check-all.sh");

    for invalid in ["0", "5", "7", "abc"] {
        let out = Command::new("sh")
            .current_dir(&root)
            .env("BROWSER_SHARD", invalid)
            .arg(&real_script)
            .arg("browser")
            .output()
            .expect("sh scripts/check-all.sh browser should run");
        assert_eq!(
            out.status.code(),
            Some(2),
            "BROWSER_SHARD={invalid} must exit 2"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("Usage:"),
            "BROWSER_SHARD={invalid} must print Usage: to stderr"
        );
    }

    let fixture = TempFixtureDir::create("repo-rules-browser-shards").unwrap();
    let stub_bin = setup_stubbed_check_all_sandbox(&root, fixture.path());
    let path_env = format!(
        "{}:{}",
        stub_bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let expected_all: BTreeSet<String> =
        extract_browser_tests_list(&fs::read_to_string(root.join("scripts/check-all.sh")).unwrap())
            .into_iter()
            .collect();
    let mut seen_across_shards: BTreeSet<String> = BTreeSet::new();

    for shard in ["1", "2", "3", "4"] {
        let out = Command::new("sh")
            .current_dir(fixture.path())
            .env("PATH", &path_env)
            .env("BROWSER_SHARD", shard)
            .arg("scripts/check-all.sh")
            .arg("browser")
            .output()
            .expect("stubbed shard run");
        assert!(
            out.status.success(),
            "shard {shard} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let banner = format!("check-all.sh: browser shard {shard}/4:");
        assert!(
            stdout.contains(&banner),
            "shard {shard} missing banner `{banner}` in:\n{stdout}"
        );

        let node_lines: Vec<&str> = stdout
            .lines()
            .filter(|l| l.starts_with("NODE_CALL:"))
            .collect();
        let ran_xtask = stdout.lines().any(|l| l == "XTASK_BROWSER_RAN");
        assert_eq!(
            ran_xtask,
            shard == "4",
            "check-xtask-browser.sh must run only in shard 4 (shard={shard})"
        );
        if shard == "3" {
            assert_eq!(
                node_lines.len(),
                2,
                "shard 3 must run sibling suites first, then browser-bench.test.js separately"
            );
            assert!(!node_lines[0].contains("browser-bench.test.js"));
            assert_eq!(
                node_lines[1],
                "NODE_CALL: --test site/integration/browser-bench.test.js"
            );
        } else {
            assert_eq!(node_lines.len(), 1);
            assert!(!node_lines[0].contains("browser-bench.test.js"));
        }

        for line in node_lines {
            for tok in line.split_whitespace().filter(|t| t.ends_with(".test.js")) {
                assert!(
                    seen_across_shards.insert(tok.to_string()),
                    "test {tok} ran in more than one shard"
                );
            }
        }
    }
    assert_eq!(
        seen_across_shards, expected_all,
        "shards 1..4 must form an exact disjoint union of BROWSER_TESTS"
    );

    // Unsharded invocation runs every browser test plus check-xtask-browser.sh without a shard banner.
    let unsharded = Command::new("sh")
        .current_dir(fixture.path())
        .env("PATH", &path_env)
        .env_remove("BROWSER_SHARD")
        .arg("scripts/check-all.sh")
        .arg("browser")
        .output()
        .expect("stubbed unsharded run");
    assert!(unsharded.status.success());
    let stdout = String::from_utf8_lossy(&unsharded.stdout);
    assert!(!stdout.contains("check-all.sh: browser shard"));
    assert!(stdout.lines().any(|l| l == "XTASK_BROWSER_RAN"));
    let unsharded_tests: BTreeSet<String> = stdout
        .lines()
        .filter(|l| l.starts_with("NODE_CALL:"))
        .flat_map(|l| l.split_whitespace())
        .filter(|t| t.ends_with(".test.js"))
        .map(String::from)
        .collect();
    assert_eq!(unsharded_tests, expected_all);
}
