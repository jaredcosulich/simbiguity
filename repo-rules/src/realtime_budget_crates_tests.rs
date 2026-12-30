use std::fs;
use std::path::Path;

use super::*;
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
/// `#[ignore = "realtime_budget"]` and `#[ignore = "same_run_ratio"]` tests
/// dynamically from the repository tree, returning a sorted, deduplicated list
/// that includes the pinned core subset.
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
        "simbiguity-lava-wasm",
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
