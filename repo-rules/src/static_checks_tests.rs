use std::process::Command;

use super::*;
use crate::repo_root;

/// Every executable step in `scripts/check-all.sh` is gated by
/// `.codeyam/editor.json`'s `staticChecks` or `testRunners`, pinning the
/// required acceptance metric `check_all_steps_not_gated == 0`.
#[test]
fn check_all_steps_not_gated() {
    let root = repo_root();
    let uncovered = uncovered_check_all_steps(&root)
        .expect("check-all.sh and .codeyam/editor.json must be readable");
    assert_eq!(
        uncovered.len(),
        0,
        "every step in scripts/check-all.sh must be covered by .codeyam/editor.json; uncovered: {uncovered:?}"
    );
    let editor_json = load_editor_json(&root).expect(".codeyam/editor.json must parse");
    assert_eq!(
        build_site_gate_ready(&editor_json),
        Ok(true),
        "build-site static check must be configured to gate WASM/bench/realism budgets"
    );
}

/// An artifact just 1 byte over its real `site/pkg-budget.txt` limit is
/// refused by the real `scripts/check-budgets.sh` gate wired into the real
/// `scripts/build-site.sh` and `.codeyam/editor.json`'s `build-site` static
/// check, pinning `over_budget_commit_refused == 1`.
#[test]
fn over_budget_commit_refused() {
    let root = repo_root();
    let editor_json = load_editor_json(&root).expect(".codeyam/editor.json must parse");
    assert_eq!(
        build_site_gate_ready(&editor_json),
        Ok(true),
        "build-site static check must be active before asserting refusal"
    );

    let build_site_path = root.join("scripts/build-site.sh");
    let build_site_src =
        fs::read_to_string(&build_site_path).expect("scripts/build-site.sh must be readable");
    assert!(
        build_site_src.lines().any(|l| l.trim() == "set -eu"),
        "scripts/build-site.sh must exit on error with set -eu"
    );
    assert!(
        build_site_src
            .lines()
            .any(|l| l.trim() == "scripts/check-budgets.sh site/pkg-budget site/pkg"),
        "scripts/build-site.sh must invoke scripts/check-budgets.sh site/pkg-budget site/pkg"
    );

    let real_budget_path = crate::wasm_budget::default_budget_path(&root);
    let real_entries = crate::wasm_budget::load_budget_entries(&real_budget_path)
        .expect("site/pkg-budget must be readable");
    let target = "simbiguity_ciphers_wasm.wasm";
    let pkg_dir = TempFixtureDir::create("repo-rules-real-over-budget").unwrap();
    let mut target_budget = None;
    for (artifact, limit) in real_entries {
        let limit = usize::try_from(limit).expect("budget fits usize");
        let size = if artifact == target {
            target_budget = Some(limit);
            limit + 1
        } else {
            1
        };
        fs::write(pkg_dir.path().join(artifact), vec![0u8; size]).unwrap();
    }
    let limit = target_budget.expect("simbiguity_ciphers_wasm.wasm must have a budget entry");

    let output = Command::new("sh")
        .current_dir(pkg_dir.path())
        .arg(root.join("scripts/check-budgets.sh"))
        .arg(&real_budget_path)
        .arg(pkg_dir.path())
        .arg(&build_site_path)
        .output()
        .expect("scripts/check-budgets.sh should execute");
    let real_chain_refused = interpret_budget_output(&output, target)
        .expect("real budget gate should refuse +1 byte over limit cleanly");
    assert_eq!(
        usize::from(real_chain_refused),
        1,
        "real scripts/check-budgets.sh + site/pkg-budget.txt + scripts/build-site.sh must refuse {target} at {} > {limit}",
        limit + 1
    );

    let helper_refused =
        check_over_budget_refusal(&root, "simbiguity-ciphers-wasm", target, limit, limit + 1)
            .expect("over-budget gate helper should run cleanly");
    assert_eq!(
        usize::from(helper_refused),
        1,
        "a WASM artifact 1 byte over budget must be refused before commit"
    );
}

/// `extract_shell_commands` strips comments, blank lines, and `set` options
/// while preserving executable commands with quotes and environment prefixes.
#[test]
fn extract_shell_commands_skips_comments_and_set_lines() {
    let script = r#"
#!/bin/sh
# Comment line
set -eu
set
  cargo fmt --all -- --check  
RUSTDOCFLAGS="-D warnings" cargo doc --workspace
node --test "site/**/*.test.js"
"#;
    assert_eq!(
        extract_shell_commands(script),
        vec![
            "cargo fmt --all -- --check",
            "RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace",
            "node --test \"site/**/*.test.js\"",
        ]
    );
    assert!(extract_shell_commands("# only comment\n\nset -e\n").is_empty());

    let with_opt_in = r#"
set -e
cargo test --workspace
if [ "${SIMBIGUITY_E2E_SCAFFOLD:-0}" = "1" ]; then
  cargo test -p xtask new_engine_end_to_end_builds_and_tests -- --ignored
fi
"#;
    assert_eq!(
        extract_shell_commands(with_opt_in),
        vec!["cargo test --workspace"]
    );
}

/// `invoked_shell_script` matches only two-token `sh <path>.sh` invocations so
/// arbitrary shell commands are not mistaken for script paths.
#[test]
fn invoked_shell_script_matches_only_simple_sh_invocations() {
    assert_eq!(
        invoked_shell_script("sh scripts/check-extra.sh"),
        Some("scripts/check-extra.sh")
    );
    assert_eq!(
        invoked_shell_script("sh scripts/check-extra.sh --flag"),
        None
    );
    assert_eq!(invoked_shell_script("bash scripts/check-extra.sh"), None);
    assert_eq!(invoked_shell_script("sh scripts/not-shell.txt"), None);
    assert_eq!(invoked_shell_script("cargo test --workspace"), None);
}

/// `extract_section_commands` trims command strings and ignores blank or
/// non-string entries across both `staticChecks` and `testRunners`.
#[test]
fn extract_section_commands_reads_non_empty_commands() {
    let doc = json::parse(
        r#"{
            "staticChecks": [
                {"name": "fmt", "command": "  cargo fmt --all -- --check  "},
                {"name": "blank", "command": "   "},
                {"name": "missing"}
            ],
            "testRunners": [
                {"name": "cargo", "command": "cargo test --workspace --no-fail-fast"}
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        extract_section_commands(&doc, "staticChecks"),
        vec!["cargo fmt --all -- --check"]
    );
    assert_eq!(
        extract_section_commands(&doc, "testRunners"),
        vec!["cargo test --workspace --no-fail-fast"]
    );
    assert!(extract_section_commands(&doc, "nonexistent").is_empty());
}

/// `expand_script_commands` and `collect_gated_commands` inline commands from
/// repo-local `sh <script>.sh` static checks alongside `testRunners`.
#[test]
fn collect_gated_commands_expands_local_shell_scripts() {
    let fixture = TempFixtureDir::create("repo-rules-collect").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::write(
        fixture.path().join("scripts/extra.sh"),
        "#!/bin/sh\nset -e\ncargo doc --workspace\ncargo run --example demo\n",
    )
    .unwrap();
    let doc = json::parse(
        r#"{
            "staticChecks": [
                {"name": "extra", "command": "sh scripts/extra.sh"},
                {"name": "missing", "command": "sh scripts/absent.sh"}
            ],
            "testRunners": [
                {"name": "cargo", "command": "cargo test --workspace --no-fail-fast"}
            ]
        }"#,
    )
    .unwrap();

    let gated = collect_gated_commands(fixture.path(), &doc).unwrap();
    assert_eq!(
        gated,
        vec![
            "sh scripts/extra.sh",
            "cargo doc --workspace",
            "cargo run --example demo",
            "sh scripts/absent.sh",
            "cargo test --workspace --no-fail-fast",
        ]
    );
    assert!(expand_script_commands(fixture.path(), "cargo clippy")
        .unwrap()
        .is_empty());
}

/// `command_is_covered` matches exact commands, workspace cargo test runners
/// with extra flags, and node test runners with concurrency flags, while
/// rejecting mismatched targets.
#[test]
fn command_is_covered_handles_exact_and_runner_variants() {
    let gated = vec![
        "cargo fmt --all -- --check".to_string(),
        "cargo test --workspace --no-fail-fast".to_string(),
        "node --test --test-concurrency=4 \"site/**/*.test.js\"".to_string(),
    ];
    assert!(command_is_covered("cargo fmt --all -- --check", &gated));
    assert!(command_is_covered("cargo test --workspace", &gated));
    assert!(command_is_covered(
        "node --test \"site/**/*.test.js\"",
        &gated
    ));
    assert!(!command_is_covered(
        "node --test \"other/**/*.test.js\"",
        &gated
    ));
    assert!(!command_is_covered(
        "cargo test -p simbiguity --all-features",
        &gated
    ));
}

/// `uncovered_check_all_steps` flags any command added to `scripts/check-all.sh`
/// that neither `staticChecks` nor `testRunners` covers, and errors on missing
/// config files.
#[test]
fn uncovered_check_all_steps_reports_missing_step_and_errors_on_absent_files() {
    let fixture = TempFixtureDir::create("repo-rules-uncovered").unwrap();
    fs::create_dir_all(fixture.path().join("scripts")).unwrap();
    fs::create_dir_all(fixture.path().join(".codeyam")).unwrap();
    fs::write(
        fixture.path().join("scripts/check-all.sh"),
        "#!/bin/sh\nset -e\ncargo fmt --all -- --check\nsh scripts/untracked-gate.sh\n",
    )
    .unwrap();
    fs::write(
        fixture.path().join(".codeyam/editor.json"),
        r#"{"staticChecks":[{"name":"cargo-fmt","command":"cargo fmt --all -- --check"}],"testRunners":[]}"#,
    )
    .unwrap();

    let uncovered = uncovered_check_all_steps(fixture.path()).unwrap();
    assert_eq!(uncovered, vec!["sh scripts/untracked-gate.sh"]);

    let empty = TempFixtureDir::create("repo-rules-empty").unwrap();
    assert!(uncovered_check_all_steps(empty.path()).is_err());
    assert!(load_editor_json(empty.path()).is_err());
}

/// `load_editor_json` returns a parse error when `.codeyam/editor.json`
/// contains malformed JSON so config corruption is never silently ignored.
#[test]
fn load_editor_json_rejects_malformed_json() {
    let fixture = TempFixtureDir::create("repo-rules-bad-json").unwrap();
    fs::create_dir_all(fixture.path().join(".codeyam")).unwrap();
    fs::write(fixture.path().join(".codeyam/editor.json"), "{not-json").unwrap();
    assert!(load_editor_json(fixture.path()).is_err());
}

/// `build_site_gate_ready` rejects missing `staticChecks`, missing `build-site`,
/// wrong command, mismatched `inputs`/`filePatterns`, and missing required
/// budget/floor inputs.
#[test]
fn build_site_gate_ready_validates_command_and_inputs() {
    let no_checks = json::parse("{}").unwrap();
    assert!(build_site_gate_ready(&no_checks).is_err());

    let missing_build_site = json::parse(r#"{"staticChecks":[]}"#).unwrap();
    assert_eq!(build_site_gate_ready(&missing_build_site), Ok(false));

    let wrong_cmd = json::parse(
        r#"{"staticChecks":[{"name":"build-site","command":"echo nope","inputs":[],"filePatterns":[]}]}"#,
    )
    .unwrap();
    assert_eq!(build_site_gate_ready(&wrong_cmd), Ok(false));

    let required_json: Vec<String> = REQUIRED_BUILD_SITE_INPUTS
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect();
    let all_inputs = required_json.join(",");

    let valid = json::parse(&format!(
        r#"{{"staticChecks":[{{"name":"build-site","command":"sh scripts/build-site.sh","inputs":[{all_inputs}],"filePatterns":[{all_inputs}]}}]}}"#
    ))
    .unwrap();
    assert_eq!(build_site_gate_ready(&valid), Ok(true));

    let mismatched = json::parse(&format!(
        r#"{{"staticChecks":[{{"name":"build-site","command":"sh scripts/build-site.sh","inputs":[{all_inputs}],"filePatterns":[]}}]}}"#
    ))
    .unwrap();
    assert_eq!(build_site_gate_ready(&mismatched), Ok(false));

    let missing_floor = required_json[..required_json.len() - 1].join(",");
    let incomplete = json::parse(&format!(
        r#"{{"staticChecks":[{{"name":"build-site","command":"sh scripts/build-site.sh","inputs":[{missing_floor}],"filePatterns":[{missing_floor}]}}]}}"#
    ))
    .unwrap();
    assert_eq!(build_site_gate_ready(&incomplete), Ok(false));
}

/// `check_over_budget_refusal` allows artifacts at or below budget without
/// running workspace bench/realism tools, refuses +1 byte over budget, and
/// returns an error when `scripts/check-budgets.sh` is missing.
#[test]
fn check_over_budget_refusal_allows_under_and_exact_budget_and_errors_without_script() {
    let root = repo_root();
    assert_eq!(
        check_over_budget_refusal(
            &root,
            "simbiguity-ciphers-wasm",
            "simbiguity_ciphers_wasm.wasm",
            25_000,
            24_999,
        ),
        Ok(false)
    );
    assert_eq!(
        check_over_budget_refusal(
            &root,
            "simbiguity-ciphers-wasm",
            "simbiguity_ciphers_wasm.wasm",
            25_000,
            25_000,
        ),
        Ok(false)
    );

    let missing_root = TempFixtureDir::create("repo-rules-no-script").unwrap();
    assert!(check_over_budget_refusal(
        missing_root.path(),
        "simbiguity-ciphers-wasm",
        "simbiguity_ciphers_wasm.wasm",
        25_000,
        25_001,
    )
    .is_err());
}

/// `TempFixtureDir` removes its temporary directory on drop so neither passing
/// nor failing budget checks leave fixture files behind on disk.
#[test]
fn temp_fixture_dir_cleans_up_on_drop() {
    let dir_path = {
        let fixture = TempFixtureDir::create("repo-rules-drop-check").unwrap();
        let p = fixture.path().to_path_buf();
        assert!(p.is_dir());
        p
    };
    assert!(
        !dir_path.exists(),
        "TempFixtureDir must delete its directory when dropped"
    );
}

/// `interpret_budget_output` returns `Err` when the budget script fails for a
/// reason unrelated to exceeding the named artifact's budget.
#[test]
fn interpret_budget_output_rejects_unrelated_failures() {
    let output = Command::new("sh")
        .arg("-c")
        .arg("echo 'ERROR: syntax failure' >&2; exit 2")
        .output()
        .unwrap();
    let err = interpret_budget_output(&output, "simbiguity_ciphers_wasm.wasm").unwrap_err();
    assert!(err.contains("failed unexpectedly"));
}

/// `find_static_check` locates a named entry in `staticChecks`, returns `None`
/// when absent, and errors when `staticChecks` is missing from the config.
#[test]
fn find_static_check_resolves_named_entries_and_errors_when_missing() {
    let missing_section = json::parse("{}").unwrap();
    assert!(find_static_check(&missing_section, "build-site").is_err());

    let doc = json::parse(
        r#"{"staticChecks":[{"name":"cargo-fmt","command":"cargo fmt"},{"name":"build-site","command":"sh scripts/build-site.sh"}]}"#,
    )
    .unwrap();
    let found = find_static_check(&doc, "build-site")
        .unwrap()
        .expect("build-site entry should be found");
    assert_eq!(
        found.get("command").and_then(Json::as_str),
        Some("sh scripts/build-site.sh")
    );
    assert!(find_static_check(&doc, "absent-check").unwrap().is_none());
}

/// `glob_matches` handles exact paths, `prefix/**/suffix`, `**/*.ext`,
/// `prefix/**`, and `**/filename` patterns without matching sibling prefixes
/// or partial filenames.
#[test]
fn glob_matches_supports_editor_runner_and_static_check_patterns() {
    assert!(glob_matches(
        "scripts/check-realtime-budgets.sh",
        "scripts/check-realtime-budgets.sh"
    ));
    assert!(glob_matches(
        "crates/simbiguity-render/**/*.rs",
        "crates/simbiguity-render/src/trace/tests.rs"
    ));
    assert!(glob_matches(
        "crates/simbiguity-render/**/*.rs",
        "crates/simbiguity-render/lib.rs"
    ));
    assert!(!glob_matches(
        "crates/simbiguity-render/**/*.rs",
        "crates/simbiguity-render-wasm/src/flagship.rs"
    ));
    assert!(!glob_matches(
        "crates/simbiguity-render/**/*.rs",
        "crates/simbiguity-render/Cargo.toml"
    ));
    assert!(glob_matches(
        "crates/simbiguity-render/**/*",
        "crates/simbiguity-render/Cargo.toml"
    ));
    assert!(glob_matches(
        "crates/simbiguity-render/**/tests.rs",
        "crates/simbiguity-render/src/trace/tests.rs"
    ));
    assert!(!glob_matches(
        "crates/simbiguity-render/**/tests.rs",
        "crates/simbiguity-render/src/trace/my_tests.rs"
    ));
    assert!(glob_matches("**/*.rs", "crates/a/src/lib.rs"));
    assert!(glob_matches("**/Cargo.toml", "Cargo.toml"));
    assert!(glob_matches("**/Cargo.toml", "crates/a/Cargo.toml"));
    assert!(!glob_matches("**/Cargo.toml", "crates/a/MyCargo.toml"));
    assert!(glob_matches("crates/a/data/**", "crates/a/data/x.bin"));
    assert!(!glob_matches("crates/a/data/**", "crates/a/data2/x.bin"));
    assert!(glob_matches("**/tests/**", "tests/integration.rs"));
    assert!(glob_matches("**/tests/**", "crates/a/tests/unit.rs"));
    assert!(!glob_matches("**/tests/**", "crates/a/src/tests.rs"));
    assert!(!glob_matches("**/tests/**", "crates/a/my_tests/unit.rs"));
    assert!(glob_matches("**/examples/**", "crates/a/examples/demo.rs"));
    assert!(glob_matches("**/benches/**", "crates/a/benches/perf.rs"));
}

/// `editor_runner_matches` returns `true` only when a `testRunners` entry
/// satisfies the command predicate and matches `sample_file` in both
/// `sourceFilePatterns` and `testFilePatterns`.
#[test]
fn editor_runner_matches_checks_command_and_both_glob_lists() {
    let doc = json::parse(
        r#"{
            "testRunners": [
                {"name": "no-cmd", "sourceFilePatterns": ["**/*.rs"], "testFilePatterns": ["**/*.rs"]},
                {
                    "name": "target",
                    "command": "sh scripts/target.sh",
                    "sourceFilePatterns": ["crates/demo/**/*.rs"],
                    "testFilePatterns": ["crates/demo/**/*.rs"]
                }
            ]
        }"#,
    )
    .unwrap();

    assert_eq!(
        editor_runner_matches(&doc, "crates/demo/src/lib.rs", |cmd| Ok(
            cmd == "sh scripts/target.sh"
        )),
        Ok(true)
    );
    assert_eq!(
        editor_runner_matches(&doc, "crates/demo/src/lib.rs", |_| Ok(false)),
        Ok(false)
    );
    assert_eq!(
        editor_runner_matches(&doc, "crates/other/src/lib.rs", |cmd| Ok(
            cmd == "sh scripts/target.sh"
        )),
        Ok(false)
    );
    assert!(editor_runner_matches(&doc, "crates/demo/src/lib.rs", |_| Err("boom".into())).is_err());
}

/// `expand_partitioned_node_runners` credits a partitioned `node --test` runner
/// for its `testFilePatterns` globs only when at least one `testPartitions`
/// entry backs that runner with non-empty `runnerArgs`, while leaving
/// unpartitioned or mismatched globs uncovered.
#[test]
fn expand_partitioned_node_runners_requires_partition_runner_args() {
    let partitioned = json::parse(
        r#"{
            "staticChecks": [],
            "testRunners": [
                {
                    "name": "node",
                    "command": "node --test --test-reporter=spec",
                    "testFilePatterns": ["site/**/*.test.js"]
                }
            ],
            "testPartitions": [
                {"name": "node", "runner": "node", "runnerArgs": ["site/boot.test.js"]}
            ]
        }"#,
    )
    .unwrap();
    let fixture = TempFixtureDir::create("repo-rules-node-partitioned").unwrap();
    let gated = collect_gated_commands(fixture.path(), &partitioned).unwrap();
    assert!(command_is_covered(
        "node --test \"site/**/*.test.js\"",
        &gated
    ));
    assert!(!command_is_covered(
        "node --test \"other/**/*.test.js\"",
        &gated
    ));

    let empty_args = json::parse(
        r#"{
            "staticChecks": [],
            "testRunners": [
                {
                    "name": "node",
                    "command": "node --test --test-reporter=spec",
                    "testFilePatterns": ["site/**/*.test.js"]
                }
            ],
            "testPartitions": [
                {"name": "node", "runner": "node", "runnerArgs": []}
            ]
        }"#,
    )
    .unwrap();
    let gated_empty = collect_gated_commands(fixture.path(), &empty_args).unwrap();
    assert!(!command_is_covered(
        "node --test \"site/**/*.test.js\"",
        &gated_empty
    ));
}
