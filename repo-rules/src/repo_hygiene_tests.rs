#[cfg(test)]
mod tests {
    use std::process::Command;

    use crate::repo_root;

    /// No leftovers are committed: git tracks no merge debris (`.orig`,
    /// `.rej`), stray patches, `scratch*` files, or loose `.rs` files at the
    /// repo root. Those come from interrupted edits and confuse anyone who
    /// clones the project to learn from it.
    #[test]
    fn test_no_junk_files_in_tree() {
        let root = repo_root();
        let output = Command::new("git")
            .current_dir(&root)
            .args(["ls-files"])
            .output()
            .unwrap();

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if line.ends_with(".orig")
                || line.ends_with(".rej")
                || line.ends_with(".patch")
                || line == "patch.diff"
                || line.starts_with("scratch")
            {
                panic!("Junk file found in tree: {}", line);
            }
            if line.ends_with(".rs") && !line.contains("/") {
                panic!("Root-level Rust file found in tree: {}", line);
            }
        }
    }

    /// `scripts/check-extra.sh` is valid POSIX sh and runs only the checks no
    /// other editor static check or test partition covers (umbrella
    /// `--all-features` clippy/tests, workspace rustdoc, and the worked
    /// example), never re-running the full workspace or node test suites.
    #[test]
    fn test_check_extra_script_is_valid_and_slim() {
        let root = repo_root();
        let script = root.join("scripts/check-extra.sh");
        let text = std::fs::read_to_string(&script)
            .expect("scripts/check-extra.sh must exist and be readable");

        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .expect("sh -n should execute");
        assert!(
            syntax.status.success(),
            "scripts/check-extra.sh failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );

        let commands: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();

        assert!(
            commands.contains(&"set -e"),
            "scripts/check-extra.sh must enable set -e"
        );
        for required in [
            "cargo clippy -p simbiguity --all-features --all-targets -- -D warnings",
            "cargo test -p simbiguity --all-features",
            "RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps --all-features",
            "cargo run -q -p simbiguity --all-features --example room_with_a_falling_book",
        ] {
            assert!(
                commands.contains(&required),
                "scripts/check-extra.sh missing required check: {required}"
            );
        }
        for forbidden in [
            "cargo fmt",
            "cargo clippy --workspace",
            "cargo test --workspace",
            "build-site.sh",
            "node --test",
        ] {
            assert!(
                !commands.iter().any(|cmd| cmd.contains(forbidden)),
                "scripts/check-extra.sh must not duplicate {forbidden}"
            );
        }
    }

    fn editor_static_checks() -> Vec<crate::json::Json> {
        let root = repo_root();
        let text = std::fs::read_to_string(root.join(".codeyam/editor.json"))
            .expect(".codeyam/editor.json must be readable");
        let parsed = crate::json::parse(&text).expect(".codeyam/editor.json must be valid JSON");
        parsed
            .get("staticChecks")
            .expect("staticChecks key must exist")
            .items()
            .to_vec()
    }

    fn string_array_field<'a>(
        entry: &'a crate::json::Json,
        check_name: &str,
        key: &str,
    ) -> Vec<&'a str> {
        entry
            .get(key)
            .unwrap_or_else(|| panic!("static check '{check_name}' must declare '{key}'"))
            .items()
            .iter()
            .map(|item| {
                item.as_str().unwrap_or_else(|| {
                    panic!("static check '{check_name}' field '{key}' must contain only strings")
                })
            })
            .collect()
    }

    /// `.codeyam/editor.json` points the editor's static check at
    /// `scripts/check-extra.sh` under the name `check-extra` rather than
    /// `check-all`, while keeping `cargo-fmt`, `cargo-clippy`, and `build-site`.
    #[test]
    fn test_editor_static_checks_uses_check_extra() {
        let checks = editor_static_checks();

        let entries: Vec<(&str, &str)> = checks
            .iter()
            .map(|entry| {
                (
                    entry.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    entry.get("command").and_then(|v| v.as_str()).unwrap_or(""),
                )
            })
            .collect();

        assert!(
            entries.contains(&("check-extra", "sh scripts/check-extra.sh")),
            "staticChecks must contain check-extra -> sh scripts/check-extra.sh, got {entries:?}"
        );
        assert!(
            !entries
                .iter()
                .any(|(name, cmd)| *name == "check-all" || cmd.contains("check-all.sh")),
            "staticChecks must no longer run check-all.sh, got {entries:?}"
        );
        for (kept_name, kept_cmd) in [
            ("cargo-fmt", "cargo fmt --all -- --check"),
            (
                "cargo-clippy",
                "cargo clippy --workspace --all-targets -- -D warnings",
            ),
            ("build-site", "sh scripts/build-site.sh"),
        ] {
            assert!(
                entries.contains(&(kept_name, kept_cmd)),
                "staticChecks must keep {kept_name} -> {kept_cmd}, got {entries:?}"
            );
        }
    }

    /// Every static check in `.codeyam/editor.json` declares non-empty,
    /// matching `inputs` and `filePatterns` arrays containing the core Rust
    /// toolchain globs and excluding JavaScript paths, so `verify-build` skips
    /// Rust checks on JS-only changes without advisory warnings.
    #[test]
    fn test_editor_static_checks_declare_matching_inputs_and_file_patterns() {
        const RUST_CORE_GLOBS: &[&str] = &[
            "**/*.rs",
            "**/Cargo.toml",
            "**/Cargo.lock",
            "**/rust-toolchain.toml",
            "**/rust-toolchain",
            "**/.cargo/config.toml",
            "**/rustfmt.toml",
            "**/.rustfmt.toml",
            "**/clippy.toml",
        ];

        let checks = editor_static_checks();
        assert!(!checks.is_empty(), "staticChecks must not be empty");

        for entry in &checks {
            let name = entry
                .get("name")
                .and_then(|v| v.as_str())
                .expect("every staticChecks entry must have a string name");
            let inputs = string_array_field(entry, name, "inputs");
            let file_patterns = string_array_field(entry, name, "filePatterns");

            assert!(
                !inputs.is_empty(),
                "static check '{name}' must declare non-empty inputs"
            );
            assert_eq!(
                inputs, file_patterns,
                "static check '{name}' must keep inputs and filePatterns identical so verify-build both skips non-matching files and suppresses advisories"
            );

            for required in RUST_CORE_GLOBS {
                assert!(
                    inputs.contains(required),
                    "static check '{name}' is missing required Rust glob '{required}'"
                );
            }

            for glob in &inputs {
                assert!(
                    *glob != "**/*"
                        && *glob != "*"
                        && *glob != "site/**"
                        && !glob.contains("site/js")
                        && !glob.ends_with(".js"),
                    "static check '{name}' must not match JavaScript files via glob '{glob}'"
                );
            }
        }
    }

    /// Each Rust static check over-covers the non-Rust files it reads (shell
    /// scripts, budget files, and compile-time `include_str!`/`include_bytes!`
    /// assets) while keeping script/budget globs scoped to the check that reads
    /// them.
    #[test]
    fn test_editor_static_checks_cover_scripts_budgets_and_embedded_data() {
        let checks = editor_static_checks();
        let find_inputs = |target_name: &str| -> Vec<&str> {
            let entry = checks
                .iter()
                .find(|e| e.get("name").and_then(|v| v.as_str()) == Some(target_name))
                .unwrap_or_else(|| panic!("missing static check '{target_name}'"));
            string_array_field(entry, target_name, "inputs")
        };

        let expected: &[(&str, &[&str])] = &[
            (
                "cargo-clippy",
                &[
                    "crates/simbiguity-sky/data/**",
                    "crates/simbiguity-circuits-puzzle/levels/**",
                    "site/models/*.sbmesh",
                ],
            ),
            (
                "check-extra",
                &[
                    "crates/simbiguity-sky/data/**",
                    "crates/simbiguity-circuits-puzzle/levels/**",
                    "site/models/*.sbmesh",
                    "scripts/check-extra.sh",
                    "scripts/check-examples.sh",
                ],
            ),
            (
                "build-site",
                &[
                    "crates/simbiguity-sky/data/**",
                    "crates/simbiguity-circuits-puzzle/levels/**",
                    "scripts/build-site.sh",
                    "scripts/check-budgets.sh",
                    "site/pkg-budget/**",
                    "site/bench-budget.txt",
                    "site/realism-floor.txt",
                ],
            ),
        ];

        for (check_name, required_globs) in expected {
            let inputs = find_inputs(check_name);
            for glob in *required_globs {
                assert!(
                    inputs.contains(glob),
                    "static check '{check_name}' must include '{glob}', got {inputs:?}"
                );
            }
        }

        for non_budget_check in ["cargo-fmt", "cargo-clippy", "check-extra"] {
            let inputs = find_inputs(non_budget_check);
            for build_only in [
                "scripts/build-site.sh",
                "scripts/check-budgets.sh",
                "site/pkg-budget/**",
                "site/bench-budget.txt",
                "site/realism-floor.txt",
            ] {
                assert!(
                    !inputs.contains(&build_only),
                    "static check '{non_budget_check}' should not trigger on build-site-only input '{build_only}'"
                );
            }
        }

        for non_extra_check in ["cargo-fmt", "cargo-clippy", "build-site"] {
            let inputs = find_inputs(non_extra_check);
            assert!(
                !inputs.contains(&"scripts/check-extra.sh"),
                "static check '{non_extra_check}' should not trigger on scripts/check-extra.sh"
            );
            assert!(
                !inputs.contains(&"scripts/check-examples.sh"),
                "static check '{non_extra_check}' should not trigger on scripts/check-examples.sh"
            );
        }
    }

    /// `scripts/check-examples.sh` is valid POSIX sh, builds every workspace
    /// example and runs every `crates/*/examples/*.rs` (asserting the falling-
    /// book example exists), and is invoked by both `scripts/check-extra.sh`
    /// and `scripts/check-all.sh`.
    #[test]
    fn test_check_examples_script_is_valid_and_wired() {
        let root = repo_root();
        let script = root.join("scripts/check-examples.sh");
        let text = std::fs::read_to_string(&script)
            .expect("scripts/check-examples.sh must exist and be readable");

        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .expect("sh -n should execute");
        assert!(
            syntax.status.success(),
            "scripts/check-examples.sh failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );
        assert!(
            text.lines().any(|line| line.trim() == "set -eu"),
            "scripts/check-examples.sh must enable set -eu"
        );
        assert!(
            text.contains("room_with_a_falling_book.rs"),
            "scripts/check-examples.sh must guard room_with_a_falling_book.rs"
        );
        assert!(
            text.lines()
                .any(|line| line.trim() == "cargo build --workspace --examples"),
            "scripts/check-examples.sh must build --workspace --examples"
        );
        assert!(
            text.contains("crates/*/examples/*.rs"),
            "scripts/check-examples.sh must iterate crates/*/examples/*.rs"
        );

        for caller in ["scripts/check-extra.sh", "scripts/check-all.sh"] {
            let caller_text = std::fs::read_to_string(root.join(caller))
                .unwrap_or_else(|e| panic!("{caller} must be readable: {e}"));
            assert!(
                caller_text
                    .lines()
                    .any(|line| line.trim() == "sh scripts/check-examples.sh"),
                "{caller} must invoke `sh scripts/check-examples.sh`"
            );
        }
    }

    /// `scripts/check-all.sh` stays intact as the human and CI full-check entry
    /// point while noting that the editor runs `scripts/check-extra.sh` instead.
    #[test]
    fn test_check_all_script_stays_full_entry_point() {
        let root = repo_root();
        let script = root.join("scripts/check-all.sh");
        let text = std::fs::read_to_string(&script)
            .expect("scripts/check-all.sh must exist and be readable");

        let syntax = Command::new("sh")
            .arg("-n")
            .arg(&script)
            .output()
            .expect("sh -n should execute");
        assert!(
            syntax.status.success(),
            "scripts/check-all.sh failed sh -n: {}",
            String::from_utf8_lossy(&syntax.stderr)
        );

        assert!(
            text.lines()
                .take(4)
                .any(|line| line.starts_with('#') && line.contains("scripts/check-extra.sh")),
            "scripts/check-all.sh should note scripts/check-extra.sh in its top comment"
        );
        for expected in [
            "cargo fmt --all -- --check",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "cargo test --workspace",
            "cargo clippy -p simbiguity --all-features --all-targets -- -D warnings",
            "cargo test -p simbiguity --all-features",
            "RUSTDOCFLAGS=\"-D warnings\" cargo doc --workspace --no-deps --all-features",
            "cargo run -q -p simbiguity --all-features --example room_with_a_falling_book",
            "sh scripts/build-site.sh",
            "node --test \"site/**/*.test.js\"",
        ] {
            assert!(
                text.lines().any(|line| line.trim() == expected),
                "scripts/check-all.sh must keep command: {expected}"
            );
        }
    }

    /// Regenerated machine benchmark timings are never tracked in git and their
    /// output path (`site/status/bench.json`) is gitignored so budget runs do
    /// not leave dirty tracked files behind.
    #[test]
    fn test_bench_timings_are_untracked_and_gitignored() {
        let root = repo_root();
        let tracked = Command::new("git")
            .current_dir(&root)
            .args([
                "ls-files",
                "--",
                "site/bench.json",
                "site/status/bench.json",
            ])
            .output()
            .expect("git ls-files should execute");
        assert!(
            tracked.status.success(),
            "git ls-files failed: {}",
            String::from_utf8_lossy(&tracked.stderr)
        );
        let tracked_files = String::from_utf8_lossy(&tracked.stdout);
        assert!(
            tracked_files.trim().is_empty(),
            "benchmark timing outputs must not be tracked in git, found: {tracked_files}"
        );
        assert!(
            !root.join("site/bench.json").exists(),
            "legacy tracked site/bench.json must remain deleted"
        );

        let ignored = Command::new("git")
            .current_dir(&root)
            .args(["check-ignore", "site/status/bench.json"])
            .output()
            .expect("git check-ignore should execute");
        assert!(
            ignored.status.success(),
            "site/status/bench.json must be gitignored: {}",
            String::from_utf8_lossy(&ignored.stderr)
        );
    }

    /// Compile-time `include_str!`/`include_bytes!` targets that intentionally
    /// read files outside the including crate's directory. Every entry here
    /// must also be declared in that crate's `sourceFilePatterns` in
    /// `.codeyam/editor.json`.
    const OUT_OF_CRATE_INCLUDES: &[(&str, &str, &str)] = &[(
        "simbiguity-render-wasm",
        "site/models/*.sbmesh",
        "tests load the real demo assets",
    )];

    /// Every `include_str!` and `include_bytes!` inside `crates/*/src/**/*.rs`
    /// points to a file inside its own crate directory unless explicitly
    /// allowlisted in `OUT_OF_CRATE_INCLUDES` and declared on the crate's test
    /// partition, so edits to embedded data always trigger the tests that read
    /// them.
    #[test]
    fn include_targets_stay_inside_their_crate() {
        let violations =
            crate::test_ownership::find_out_of_crate_includes(&repo_root(), OUT_OF_CRATE_INCLUDES);
        assert_eq!(
            violations.len(),
            0,
            "unallowlisted out-of-crate include_str!/include_bytes! targets found:\n{}",
            violations.join("\n")
        );
    }

    /// Every plain Node test under `site/**/*.test.js` outside
    /// `site/integration/` reads only files inside `site/` and never
    /// `site/pkg/`, so plain JS unit tests stay isolated from Rust/WASM builds
    /// while WASM integration tests live together in `site/integration/`.
    #[test]
    fn node_tests_read_only_site_sources() {
        let violations = crate::test_ownership::find_disallowed_node_test_reads(&repo_root());
        assert_eq!(
            violations.len(),
            0,
            "plain node tests must not read site/pkg/ or files outside site/:\n{}",
            violations.join("\n")
        );
    }

    /// The `repo-rules` and `xtask` test partitions in `.codeyam/editor.json`
    /// stay decoupled: `repo-rules` owns the repo-wide rule inputs with no
    /// engine dependencies, and `xtask` owns only `xtask/**/*` and root
    /// manifests so editing a crate's `Cargo.toml` or `ARCHITECTURE.md` never
    /// triggers the realism and import tooling tests.
    #[test]
    fn test_repo_rules_and_xtask_partitions_are_decoupled() {
        let root = repo_root();
        let text = std::fs::read_to_string(root.join(".codeyam/editor.json"))
            .expect(".codeyam/editor.json must be readable");
        let parsed = crate::json::parse(&text).expect(".codeyam/editor.json must be valid JSON");
        let partitions = parsed
            .get("testPartitions")
            .expect("testPartitions key must exist")
            .items();

        let find_partition = |target_name: &str| {
            partitions
                .iter()
                .find(|p| p.get("name").and_then(|v| v.as_str()) == Some(target_name))
                .unwrap_or_else(|| panic!("missing test partition '{target_name}'"))
        };

        let rules = find_partition("repo-rules");
        assert_eq!(
            string_array_field(rules, "repo-rules", "runnerArgs"),
            vec!["-p", "repo-rules"]
        );
        assert!(
            string_array_field(rules, "repo-rules", "dependsOn").is_empty(),
            "repo-rules partition must have empty dependsOn"
        );
        let rules_inputs = string_array_field(rules, "repo-rules", "sourceFilePatterns");
        for required in [
            "repo-rules/**/*",
            "ARCHITECTURE.md",
            "CHANGELOG.md",
            "README.md",
            "api/**/*",
            "changelog.d/**/*",
            "crates/*/Cargo.toml",
            "site/demos/*/demo.toml",
            "site/docs/browser-api.md",
        ] {
            assert!(
                rules_inputs.contains(&required),
                "repo-rules partition missing '{required}': {rules_inputs:?}"
            );
        }

        let xtask = find_partition("xtask");
        assert_eq!(
            string_array_field(xtask, "xtask", "runnerArgs"),
            vec!["-p", "xtask"]
        );
        assert!(
            string_array_field(xtask, "xtask", "dependsOn").is_empty(),
            "xtask partition must have empty dependsOn"
        );
        let xtask_inputs = string_array_field(xtask, "xtask", "sourceFilePatterns");
        assert!(
            xtask_inputs.contains(&"xtask/**/*"),
            "xtask partition missing 'xtask/**/*': {xtask_inputs:?}"
        );
        for stripped in [
            "ARCHITECTURE.md",
            "CHANGELOG.md",
            "api/**/*",
            "crates/*/Cargo.toml",
            "site/docs/browser-api.md",
            "scripts/check-budgets.sh",
            "site/pkg-budget/**",
        ] {
            assert!(
                !xtask_inputs.contains(&stripped),
                "xtask partition must not retain repo-wide input '{stripped}': {xtask_inputs:?}"
            );
        }
    }

    /// The `<!-- demos:start -->` .. `<!-- demos:end -->` region of `README.md`
    /// matches `site/demos/*/demo.toml`, failing with
    /// `cargo run -p xtask -- readme` if any demo manifest changed without
    /// regenerating the list.
    #[test]
    fn readme_demos_region_matches_demo_manifests() {
        crate::readme_demos::check_readme(&repo_root())
            .expect("README.md Demos region must match site/demos/*/demo.toml");
    }

    /// Required acceptance test: `README.md`'s Crates tables list every
    /// importable workspace crate (Foundation, Runtime, Engine, Presentation)
    /// with 0 missing and 0 extra rows (excluding `-wasm` bridges, `-view`
    /// crates, and the `simbiguity` umbrella), drop the obsolete "(planned)"
    /// heading and non-existent crate names, and include shipped engines such
    /// as `simbiguity-ciphers`, `simbiguity-glaciers`, and `simbiguity-sky`.
    #[test]
    fn readme_crate_table_lists_every_importable_crate() {
        let root = repo_root();
        let (missing, extra) = crate::readme_crates::crate_table_mismatches(&root)
            .expect("crate_table_mismatches must parse workspace and README.md");
        assert_eq!(
            missing.len() + extra.len(),
            0,
            "README.md Crates table drift — missing: {missing:?}, extra: {extra:?}"
        );

        let readme = std::fs::read_to_string(root.join("README.md")).expect("README.md readable");
        assert!(
            !readme.contains("## Crates (planned)"),
            "README.md must not retain obsolete `## Crates (planned)` heading"
        );
        for heading in [
            "### Foundation",
            "### Runtime",
            "### Engine",
            "### Presentation",
        ] {
            assert!(
                readme.contains(heading),
                "README.md Crates region missing layer heading `{heading}`"
            );
        }
        let listed = crate::readme_crates::listed_crates_in_readme(&readme)
            .expect("listed_crates_in_readme");
        for shipped in [
            "simbiguity-ciphers",
            "simbiguity-glaciers",
            "simbiguity-sky",
        ] {
            assert!(
                listed.iter().any(|name| name == shipped),
                "README.md Crates table missing shipped crate `{shipped}`"
            );
        }
        for bogus in ["simbiguity-markets", "simbiguity-plot3d"] {
            assert!(
                !listed.iter().any(|name| name == bogus),
                "README.md Crates table must not list non-existent crate `{bogus}`"
            );
        }
    }

    /// Required acceptance test: the `<!-- crates:start -->` ..
    /// `<!-- crates:end -->` region of `README.md` has 0 stale-region diffs
    /// against each crate's `Cargo.toml` `description` and `LAYER_TABLE` layer.
    #[test]
    fn readme_crate_table_is_current() {
        let res = crate::readme_crates::check_readme(&repo_root());
        let stale_diffs = usize::from(res.is_err());
        assert_eq!(
            stale_diffs,
            0,
            "README.md Crates region must have 0 stale-region diffs: {:?}",
            res.err()
        );
    }

    /// `site/demos/manifest.json` matches `site/demos/*/demo.toml`, failing with
    /// `cargo run -p xtask -- manifest` if any demo manifest changed without
    /// regenerating the gallery index.
    #[test]
    fn demos_manifest_matches_demo_toml() {
        crate::readme_demos::check_manifest(&repo_root())
            .expect("site/demos/manifest.json must match site/demos/*/demo.toml");
    }

    /// Every demo listed in `site/demos/manifest.json` has a non-empty thumbnail
    /// image on disk under `site/demos/` so no gallery card renders a broken image.
    #[test]
    fn every_manifest_thumbnail_is_present_on_disk() {
        crate::readme_demos::check_manifest_thumbnails(&repo_root())
            .expect("every manifest thumbnail must exist on disk");
    }

    /// Every `site/demos/<slug>/` directory containing an `index.html` must
    /// also carry a `demo.toml` manifest so no demo vanishes silently from
    /// `README.md` or `site/demos/manifest.json`.
    #[test]
    fn every_demo_directory_has_demo_toml() {
        crate::readme_demos::check_all_demos_have_toml(&repo_root())
            .expect("every site/demos/<slug>/ with index.html must have demo.toml");
    }

    /// `CHANGELOG.md`'s `## [Unreleased]` section matches `changelog.d/*.md`,
    /// failing with `cargo run -p xtask -- changelog` if a fragment was added
    /// or edited without regenerating the Unreleased section.
    #[test]
    fn changelog_unreleased_matches_fragments() {
        crate::changelog::check_unreleased(&repo_root())
            .expect("CHANGELOG.md Unreleased section must match changelog.d/*.md");
    }

    /// `[features]`, `std = [...]`, and `[dependencies]` in
    /// `crates/simbiguity/Cargo.toml` remain strictly sorted alphabetically so
    /// concurrent engine branches merge without tail-append conflicts, and the
    /// checker rejects unsorted fixtures in each section.
    #[test]
    fn umbrella_feature_lists_are_sorted() {
        let manifest = std::fs::read_to_string(repo_root().join("crates/simbiguity/Cargo.toml"))
            .expect("crates/simbiguity/Cargo.toml is readable");
        let violations = crate::layers::unsorted_umbrella_manifest_entries(&manifest);
        assert_eq!(
            violations.len(),
            0,
            "crates/simbiguity/Cargo.toml lists must be sorted:\n  {}",
            violations.join("\n  ")
        );

        let unsorted = r#"
[features]
default = ["std"]
zeta = ["dep:simbiguity-zeta", "core"]
alpha = ["dep:simbiguity-alpha", "core"]
std = [
    "simbiguity-zeta?/std",
    "simbiguity-alpha?/std",
]

[dependencies]
simbiguity-zeta = { path = "../simbiguity-zeta", optional = true }
simbiguity-alpha = { path = "../simbiguity-alpha", optional = true }
"#;
        let fixture_violations = crate::layers::unsorted_umbrella_manifest_entries(unsorted);
        assert_eq!(fixture_violations.len(), 3, "{fixture_violations:?}");
    }

    /// The `node` test runner and its three partitions (`node-browser`, `node`,
    /// `node-wasm`) in `.codeyam/editor.json` stay split and targeted: the
    /// runner omits a hardcoded whole-suite glob from `command`, provides
    /// `changedCommand` and `targetedCommand`, orders `node-browser` before
    /// `node`, gives each partition non-empty `runnerArgs`, scopes
    /// `site/js/shaders/**` strictly to `node-browser`, and keeps `crates/*-wasm`
    /// globs out of `node-wasm.sourceFilePatterns`.
    #[test]
    fn test_node_test_partitions_are_split_and_targeted() {
        let root = repo_root();
        let text = std::fs::read_to_string(root.join(".codeyam/editor.json"))
            .expect(".codeyam/editor.json must be readable");
        let parsed = crate::json::parse(&text).expect(".codeyam/editor.json must be valid JSON");

        let runners = parsed
            .get("testRunners")
            .expect("testRunners key must exist")
            .items();
        let node_runner = runners
            .iter()
            .find(|r| r.get("name").and_then(|v| v.as_str()) == Some("node"))
            .expect("missing node test runner");
        let base_cmd = node_runner
            .get("command")
            .and_then(|v| v.as_str())
            .expect("node runner must have command");
        assert!(
            base_cmd.starts_with("node --test ") && !base_cmd.contains("site/**/*.test.js"),
            "node runner base command must not append whole-suite glob before partition runnerArgs: {base_cmd}"
        );
        for key in ["changedCommand", "targetedCommand"] {
            let val = node_runner
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            assert!(
                !val.is_empty(),
                "node runner must configure {key} for narrowed test runs"
            );
        }

        let partitions = parsed
            .get("testPartitions")
            .expect("testPartitions key must exist")
            .items();
        let idx_of = |name: &str| {
            partitions
                .iter()
                .position(|p| p.get("name").and_then(|v| v.as_str()) == Some(name))
                .unwrap_or_else(|| panic!("missing test partition '{name}'"))
        };
        let browser_idx = idx_of("node-browser");
        let node_idx = idx_of("node");
        let wasm_idx = idx_of("node-wasm");
        assert!(
            browser_idx < node_idx,
            "node-browser must precede node in testPartitions so edit-reach routes shader tests to node-browser"
        );

        let browser = &partitions[browser_idx];
        let node = &partitions[node_idx];
        let wasm = &partitions[wasm_idx];
        for (name, part) in [
            ("node-browser", browser),
            ("node", node),
            ("node-wasm", wasm),
        ] {
            assert!(
                !string_array_field(part, name, "runnerArgs").is_empty(),
                "{name} partition must declare non-empty runnerArgs"
            );
        }

        assert!(
            string_array_field(browser, "node-browser", "testInputs")
                .contains(&"site/js/shaders/**"),
            "node-browser must declare site/js/shaders/** as a testInput"
        );
        let node_inputs = string_array_field(node, "node", "testInputs");
        assert!(
            !node_inputs.contains(&"site/js/shaders/**")
                && !node_inputs.contains(&"site/js/shaders/*"),
            "node partition must not declare shader globs in testInputs: {node_inputs:?}"
        );
        let wasm_sources = string_array_field(wasm, "node-wasm", "sourceFilePatterns");
        assert!(
            !wasm_sources.iter().any(|p| p.starts_with("crates/")),
            "node-wasm must not own crates/*-wasm globs in sourceFilePatterns: {wasm_sources:?}"
        );
        assert!(
            !string_array_field(wasm, "node-wasm", "dependsOn").is_empty(),
            "node-wasm must retain dependsOn for WASM crate invalidation"
        );

        let ignored = string_array_field(&parsed, "editor.json", "testCacheIgnorePatterns");
        assert!(
            !ignored.contains(&"site/js/shaders/**"),
            "testCacheIgnorePatterns must not ignore site/js/shaders/**"
        );
    }

    /// Every demo page under `site/demos/*/index.html` (all 79 demos), the home
    /// page `site/index.html`, and the `new-engine` demo HTML template register
    /// `sw-register.js` so repeat visits and offline demos work everywhere.
    #[test]
    fn every_demo_page_registers_service_worker() {
        let root = repo_root();
        let demos_dir = root.join("site/demos");
        let mut demo_pages = Vec::new();
        for entry in std::fs::read_dir(&demos_dir).expect("read site/demos") {
            let entry = entry.expect("demo entry");
            let index = entry.path().join("index.html");
            if index.is_file() {
                demo_pages.push(index);
            }
        }
        demo_pages.sort();
        assert_eq!(
            demo_pages.len(),
            79,
            "expected 79 demo pages under site/demos/*/index.html, found {}",
            demo_pages.len()
        );

        let mut missing = Vec::new();
        for page in &demo_pages {
            let html = std::fs::read_to_string(page).expect("read demo index.html");
            if !html.contains("sw-register.js") {
                missing.push(
                    page.strip_prefix(&root)
                        .unwrap_or(page)
                        .display()
                        .to_string(),
                );
            }
        }
        assert!(
            missing.is_empty(),
            "demo pages missing sw-register.js: {missing:?}"
        );

        let home_html =
            std::fs::read_to_string(root.join("site/index.html")).expect("read site/index.html");
        assert!(
            home_html.contains("sw-register.js"),
            "site/index.html must register sw-register.js"
        );

        let template_rs =
            std::fs::read_to_string(root.join("xtask/src/new_engine_templates_demo.rs"))
                .expect("read new_engine_templates_demo.rs");
        assert!(
            template_rs.contains("sw-register.js"),
            "new_engine_templates_demo.rs must include sw-register.js for future demos"
        );
    }
}
