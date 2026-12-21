use super::*;
use crate::json;
use crate::repo_root;

/// The `docs/wasm-budget-gate-9a1011fd.md` root-cause note exists, names the
/// Fast Commit `push` TOCTOU root cause, quotes the exact run records and
/// rules, and matches the pinned `rust-toolchain.toml` version, pinning the
/// required acceptance metric `cause_identified_with_evidence == 1`.
#[test]
fn cause_identified_with_evidence() {
    let root = repo_root();
    let note_path = root.join(INVESTIGATION_NOTE_PATH);
    let note = fs::read_to_string(&note_path)
        .expect("docs/wasm-budget-gate-9a1011fd.md must exist and be readable");

    let note_valid = match validate_investigation_note(&note) {
        Ok(()) => true,
        Err(missing) => panic!(
            "{} is missing required evidence markers: {missing:?}",
            note_path.display()
        ),
    };

    let toolchain = fs::read_to_string(root.join("rust-toolchain.toml"))
        .expect("rust-toolchain.toml must exist and pin the Rust toolchain");
    assert!(
        toolchain.contains("channel = \"1.99.0\""),
        "rust-toolchain.toml must stay pinned to 1.99.0 across local, VM, and CI builds"
    );

    assert_eq!(usize::from(note_valid), 1);
}

/// A `crates/simbiguity-render/` edit matches `.codeyam/editor.json`'s
/// `build-site` static check, reaches every render-dependent `*-wasm` test
/// partition (including `simbiguity-waves-wasm`), and pushing any of the three
/// `9a1011fd`-regressed WASM binaries over its real `site/pkg-budget.txt`
/// limit is refused by `scripts/check-budgets.sh`, pinning the required
/// acceptance metric `render_change_over_budget_refused == 1`.
#[test]
fn render_change_over_budget_refused() {
    let root = repo_root();
    let editor_json =
        static_checks::load_editor_json(&root).expect(".codeyam/editor.json must parse");

    let build_site_matches_render =
        build_site_matches_path(&editor_json, "crates/simbiguity-render/src/pbr.rs")
            .expect("build-site static check must be inspectable");
    assert!(
        build_site_matches_render,
        "build-site static check must match crates/simbiguity-render/ edits in both inputs and filePatterns"
    );

    let missing_deps = missing_render_partition_deps(&root, &editor_json)
        .expect("render-dependent wasm partitions must be inspectable");
    assert!(
        missing_deps.is_empty(),
        "every *-wasm crate depending on simbiguity-render must list simbiguity-render in testPartitions dependsOn; missing: {missing_deps:?}"
    );

    let mut all_refused = true;
    for &(artifact, over_bytes) in REGRESSED_RENDER_WASM_ARTIFACTS {
        let refused_exact = check_real_budget_refuses_artifact(&root, artifact, over_bytes)
            .expect("real budget gate must evaluate regressed artifact delta cleanly");
        assert!(
            refused_exact,
            "real scripts/check-budgets.sh must refuse {artifact} at +{over_bytes} bytes over site/pkg-budget.txt"
        );
        let refused_one_byte = check_real_budget_refuses_artifact(&root, artifact, 1)
            .expect("real budget gate must evaluate +1 byte over limit cleanly");
        assert!(
            refused_one_byte,
            "real scripts/check-budgets.sh must refuse {artifact} at +1 byte over site/pkg-budget.txt"
        );
        all_refused &= refused_exact && refused_one_byte;
    }

    assert_eq!(usize::from(all_refused), 1);
}

/// `validate_investigation_note` accepts a note containing every required
/// evidence token and reports the exact missing tokens when any are absent.
#[test]
fn validate_investigation_note_reports_missing_markers() {
    let full = REQUIRED_EVIDENCE_MARKERS.join(" ");
    assert_eq!(validate_investigation_note(&full), Ok(()));

    let empty_err = validate_investigation_note("").unwrap_err();
    assert_eq!(empty_err.len(), REQUIRED_EVIDENCE_MARKERS.len());

    let without_fast_mode = full.replace("FAST_MODE", "");
    assert_eq!(
        validate_investigation_note(&without_fast_mode),
        Err(vec!["FAST_MODE"])
    );
}

/// `render_dependent_wasm_crates` finds every `crates/*-wasm` crate depending
/// on `simbiguity-render`, skips non-wasm or independent crates, and errors on
/// a missing workspace root.
#[test]
fn render_dependent_wasm_crates_filters_workspace_manifests() {
    let fixture = TempFixtureDir::create("repo-rules-render-crates").unwrap();
    for (dir, manifest) in [
        (
            "crates/simbiguity-alpha-wasm",
            "[package]\nname = \"simbiguity-alpha-wasm\"\n[dependencies]\nsimbiguity-render = { path = \"../simbiguity-render\" }\n",
        ),
        (
            "crates/simbiguity-beta-wasm",
            "[package]\nname = \"simbiguity-beta-wasm\"\n[dependencies]\nsimbiguity-core = { path = \"../simbiguity-core\" }\n",
        ),
        (
            "crates/simbiguity-not-bridge",
            "[package]\nname = \"simbiguity-not-bridge\"\n[dependencies]\nsimbiguity-render = { path = \"../simbiguity-render\" }\n",
        ),
    ] {
        let p = fixture.path().join(dir);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("Cargo.toml"), manifest).unwrap();
    }

    let found = render_dependent_wasm_crates(fixture.path()).unwrap();
    assert_eq!(found, vec!["simbiguity-alpha-wasm"]);

    let real_bridges = render_dependent_wasm_crates(&repo_root()).unwrap();
    assert!(real_bridges.contains(&"simbiguity-waves-wasm".to_string()));
    assert!(real_bridges.contains(&"simbiguity-plants-wasm".to_string()));
    assert!(real_bridges.contains(&"simbiguity-render-wasm".to_string()));

    assert!(render_dependent_wasm_crates(Path::new("/nonexistent-render-budget-root")).is_err());
}

/// `partition_depends_on` matches exact partition and dependency names while
/// returning `false` when the partition or dependency is absent.
#[test]
fn partition_depends_on_checks_partition_name_and_dep() {
    let doc = json::parse(
        r#"[
            {"name": "simbiguity-waves-wasm", "dependsOn": ["simbiguity-core", "simbiguity-render"]},
            {"name": "simbiguity-plants-wasm", "dependsOn": ["simbiguity-core"]},
            {"name": "simbiguity-no-deps"}
        ]"#,
    )
    .unwrap();
    let partitions = doc.items();

    assert!(partition_depends_on(
        partitions,
        "simbiguity-waves-wasm",
        "simbiguity-render"
    ));
    assert!(!partition_depends_on(
        partitions,
        "simbiguity-plants-wasm",
        "simbiguity-render"
    ));
    assert!(!partition_depends_on(
        partitions,
        "simbiguity-no-deps",
        "simbiguity-render"
    ));
    assert!(!partition_depends_on(
        partitions,
        "simbiguity-missing-wasm",
        "simbiguity-render"
    ));
}

/// `missing_render_partition_deps` flags any render-dependent `*-wasm` bridge
/// missing from `testPartitions` or omitting `"simbiguity-render"` from
/// `dependsOn`, and errors if `testPartitions` is absent.
#[test]
fn missing_render_partition_deps_detects_omitted_render_dependency() {
    let fixture = TempFixtureDir::create("repo-rules-missing-deps").unwrap();
    for name in ["simbiguity-covered-wasm", "simbiguity-uncovered-wasm"] {
        let dir = fixture.path().join("crates").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n[dependencies]\nsimbiguity-render = {{ path = \"../simbiguity-render\" }}\n"),
        )
        .unwrap();
    }

    let partial = json::parse(
        r#"{
            "testPartitions": [
                {"name": "simbiguity-covered-wasm", "dependsOn": ["simbiguity-render"]},
                {"name": "simbiguity-uncovered-wasm", "dependsOn": ["simbiguity-core"]}
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(
        missing_render_partition_deps(fixture.path(), &partial),
        Ok(vec!["simbiguity-uncovered-wasm".to_string()])
    );

    let no_partitions = json::parse("{}").unwrap();
    assert!(missing_render_partition_deps(fixture.path(), &no_partitions).is_err());
}

/// `static_check_glob_matches` handles exact paths, `**/*.ext` suffixes,
/// `prefix/**` subtrees, and `**/filename` globs without over-matching sibling
/// prefixes or unrelated extensions.
#[test]
fn static_check_glob_matches_handles_supported_glob_forms() {
    assert!(static_check_glob_matches(
        "scripts/build-site.sh",
        "scripts/build-site.sh"
    ));
    assert!(static_check_glob_matches(
        "**/*.rs",
        "crates/simbiguity-render/src/pbr.rs"
    ));
    assert!(!static_check_glob_matches("**/*.rs", "site/js/main.js"));
    assert!(static_check_glob_matches(
        "crates/simbiguity-sky/data/**",
        "crates/simbiguity-sky/data/stars.bin"
    ));
    assert!(!static_check_glob_matches(
        "crates/simbiguity-sky/data/**",
        "crates/simbiguity-sky/data_extra/stars.bin"
    ));
    assert!(static_check_glob_matches("**/Cargo.toml", "Cargo.toml"));
    assert!(static_check_glob_matches(
        "**/Cargo.toml",
        "crates/simbiguity-render/Cargo.toml"
    ));
    assert!(!static_check_glob_matches(
        "**/Cargo.toml",
        "crates/simbiguity-render/MyCargo.toml"
    ));
}

/// `build_site_matches_path` returns `true` only when `build-site` is ready
/// and both `inputs` and `filePatterns` match the path, returning `false` on
/// unmatched paths or unready configs and `Err` when `staticChecks` is missing.
#[test]
fn build_site_matches_path_checks_readiness_and_patterns() {
    let missing_checks = json::parse("{}").unwrap();
    assert!(
        build_site_matches_path(&missing_checks, "crates/simbiguity-render/src/lib.rs").is_err()
    );

    let unready = json::parse(r#"{"staticChecks":[]}"#).unwrap();
    assert_eq!(
        build_site_matches_path(&unready, "crates/simbiguity-render/src/lib.rs"),
        Ok(false)
    );

    let editor_json = static_checks::load_editor_json(&repo_root()).unwrap();
    assert_eq!(
        build_site_matches_path(&editor_json, "crates/simbiguity-render/src/lib.rs"),
        Ok(true)
    );
    assert_eq!(
        build_site_matches_path(&editor_json, "site/js/app.js"),
        Ok(false)
    );
    assert_eq!(
        build_site_matches_path(&editor_json, "xtask/src/main.rs"),
        Ok(false)
    );
    assert_eq!(
        build_site_matches_path(&editor_json, "crates/simbiguity-render/tests/unit.rs"),
        Ok(false)
    );
}

/// `write_real_budget_fixture` writes every budgeted artifact at its exact
/// budget except the target at `budget + over_bytes`, and returns an error when
/// the target artifact is absent from the budget list.
#[test]
fn write_real_budget_fixture_sizes_target_and_rejects_unknown_artifact() {
    let fixture = TempFixtureDir::create("repo-rules-fixture-writer").unwrap();
    let entries = vec![
        ("alpha.wasm".to_string(), 100),
        ("beta.wasm".to_string(), 250),
    ];

    write_real_budget_fixture(fixture.path(), &entries, "beta.wasm", 17).unwrap();
    assert_eq!(
        fs::metadata(fixture.path().join("alpha.wasm"))
            .unwrap()
            .len(),
        100
    );
    assert_eq!(
        fs::metadata(fixture.path().join("beta.wasm"))
            .unwrap()
            .len(),
        267
    );

    let err = write_real_budget_fixture(fixture.path(), &entries, "missing.wasm", 1).unwrap_err();
    assert!(err.contains("missing.wasm"));
}

/// `check_real_budget_refuses_artifact` allows an artifact exactly at its real
/// `site/pkg-budget.txt` limit (`over_bytes == 0`), refuses when over budget,
/// and errors on unknown artifacts or missing repository files.
#[test]
fn check_real_budget_refuses_artifact_handles_exact_budget_and_errors() {
    let root = repo_root();
    assert_eq!(
        check_real_budget_refuses_artifact(&root, "simbiguity_waves_wasm.simd.wasm", 0),
        Ok(false)
    );
    assert!(
        check_real_budget_refuses_artifact(&root, "simbiguity_nonexistent_wasm.wasm", 1).is_err()
    );
    let empty_root = TempFixtureDir::create("repo-rules-missing-budget").unwrap();
    assert!(check_real_budget_refuses_artifact(
        empty_root.path(),
        "simbiguity_waves_wasm.simd.wasm",
        1
    )
    .is_err());
}
