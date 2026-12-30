//! Unit, integration, idempotency, rollback, and end-to-end tests for
//! `cargo xtask new-engine`.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    use repo_rules::{
        bridge_exports, bridge_headers, capabilities, changelog, layers, public_api, publish,
        readme_crates, readme_demos, timing_inventory, wasm_budget,
    };
    use simbiguity_core::Rng;
    use simbiguity_math::float;

    use crate::new_engine::{parse_args, preflight, run, validate_name, EngineSpec};
    use crate::new_engine_edits::{
        append_browser_api_section, insert_architecture_md, insert_layer_row, pascal_case,
    };
    use crate::new_engine_plan::{apply, format_dry_run, plan, PlannedEdit};
    use crate::new_engine_templates::{engine_error_rs, engine_lib_rs, render};
    use crate::new_engine_templates_bridge::{
        bridge_cargo_toml, bridge_determinism_rs, bridge_determinism_toml, bridge_export_names,
        bridge_lib_rs, bridge_tests_rs, STARTER_GOLDEN_FINGERPRINT,
    };
    use crate::new_engine_templates_demo::{site_demo_index_html, site_demo_js, site_demo_toml};
    use crate::new_engine_templates_meta::{
        engine_capability_toml, engine_cargo_toml, engine_quickstart_rs, engine_tests_rs,
        engine_timing_inventory_toml,
    };
    use crate::new_engine_templates_web::{
        changelog_fragment, pkg_budget_txt, site_engine_js, site_engine_test_js,
        site_integration_test_js,
    };
    use crate::new_engine_umbrella::{
        insert_umbrella_lib, insert_umbrella_manifest, insert_umbrella_prelude_file,
    };
    use crate::paths::repo_root;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn scratch_dir(label: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "simbiguity-new-engine-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp scratch dir");
        dir
    }

    struct TempTree(PathBuf);

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn copy_tracked_repo_subset(label: &str) -> TempTree {
        let src_root = repo_root();
        let dst_root = scratch_dir(label);
        let output = Command::new("git")
            .current_dir(&src_root)
            .args(["ls-files"])
            .output()
            .expect("git ls-files runs");
        assert!(
            output.status.success(),
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let list = String::from_utf8_lossy(&output.stdout);
        for rel in list.lines() {
            if rel.is_empty()
                || rel.starts_with(".codeyam/")
                || rel.starts_with("site/pkg/")
                || rel.ends_with(".png")
            {
                continue;
            }
            let src = src_root.join(rel);
            if !src.is_file() {
                continue;
            }
            let dst = dst_root.join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::copy(&src, &dst).unwrap_or_else(|e| panic!("copy {rel}: {e}"));
        }
        TempTree(dst_root)
    }

    fn fnv1a_bytes(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    fn snapshot_tree_hashes(root: &Path) -> BTreeMap<PathBuf, (u64, u64)> {
        let mut out = BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = fs::read_dir(&dir).expect("read dir");
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.is_file() {
                    let bytes = fs::read(&path).expect("read file");
                    let rel = path.strip_prefix(root).expect("strip prefix").to_path_buf();
                    out.insert(rel, (bytes.len() as u64, fnv1a_bytes(&bytes)));
                }
            }
        }
        out
    }

    /// `validate_name` accepts a valid lowercase identifier (`aurora`) and rejects
    /// all 5 invalid/reserved/existing inputs (`Aurora`, `aurora-x`, `aurora_x`,
    /// `core`, `glaciers`) as well as overly short/long names.
    #[test]
    fn validate_name_rejects_bad_and_existing_names() {
        let dir = TempTree(scratch_dir("validate-name"));
        fs::create_dir_all(dir.0.join("crates/simbiguity-glaciers")).expect("create glaciers dir");

        assert!(
            validate_name(&dir.0, "aurora").is_ok(),
            "valid unused lowercase identifier must be accepted"
        );

        let rejected: Vec<&str> = ["Aurora", "aurora-x", "aurora_x", "core", "glaciers"]
            .into_iter()
            .filter(|name| validate_name(&dir.0, name).is_err())
            .collect();
        assert_eq!(rejected.len(), 5, "all 5 bad/existing names must fail");

        assert!(validate_name(&dir.0, "a").is_err());
        assert!(validate_name(&dir.0, "a123456789012345678901234").is_err());
        assert!(validate_name(&dir.0, "9abc").is_err());
    }

    /// `parse_args` parses positional names, `--title`, `--blurb`, and `--dry-run`,
    /// defaults title via `pascal_case`, and rejects missing or unknown flags.
    #[test]
    fn parse_args_handles_flags_defaults_and_errors() {
        let s = |v: &str| v.to_string();
        let spec = parse_args(&[s("tides2"), s("--dry-run")]).expect("valid args");
        assert_eq!(spec.name, "tides2");
        assert_eq!(spec.title, "Tides2");
        assert!(spec.dry_run);
        assert_eq!(pascal_case("tides2"), "Tides2");
        assert_eq!(pascal_case(""), "");

        let custom = parse_args(&[
            s("tides2"),
            s("--title"),
            s("Tide pools"),
            s("--blurb"),
            s("intertidal water levels"),
        ])
        .expect("custom flags");
        assert_eq!(custom.title, "Tide pools");
        assert_eq!(custom.blurb, "intertidal water levels");
        assert!(!custom.dry_run);

        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&[s("a"), s("--unknown")]).is_err());
        assert!(parse_args(&[s("a"), s("--title")]).is_err());
        assert!(parse_args(&[s("a"), s("--blurb"), s("   ")]).is_err());
        assert!(parse_args(&[s("a"), s("b")]).is_err());
    }

    /// `insert_layer_row` inserts a new `Layer::Engine` row in strictly sorted
    /// order, leaves every other row untouched, and refuses duplicates.
    #[test]
    fn insert_layer_row_keeps_engine_rows_sorted() {
        let fixture = r#"pub const LAYER_TABLE: &[(&str, Layer)] = &[
    ("simbiguity", Layer::Umbrella),
    ("simbiguity-aeolian", Layer::Engine),
    ("simbiguity-aurora", Layer::Engine),
    ("simbiguity-avalanche", Layer::Engine),
    ("simbiguity-anim", Layer::Presentation),
];
"#;
        let updated = insert_layer_row(fixture, "aurorademo").expect("insert aurorademo");
        let entries = layers::parse_layer_table_source(&updated).expect("parse updated table");
        let unsorted = layers::unsorted_layer_rows(&entries);
        assert_eq!(
            unsorted.len(),
            0,
            "expected 0 out-of-order rows: {unsorted:?}"
        );
        assert!(updated.contains("    (\"simbiguity-aurorademo\", Layer::Engine),"));
        assert!(updated.contains("    (\"simbiguity-anim\", Layer::Presentation),"));

        let dup = insert_layer_row(&updated, "aurorademo");
        assert!(dup.is_err(), "duplicate LAYER_TABLE insert must be refused");
    }

    /// `insert_architecture_md` inserts the engine into the diagram comma list, the
    /// `| 3 Engines |` cell, and the `| 6 Bridges |` cell in sorted order while
    /// refusing duplicate insertions.
    #[test]
    fn insert_architecture_md_updates_diagram_and_tables_in_sorted_order() {
        let fixture = r#"  3  Engines                           4  Presentation
     aeolian, aurora, avalanche,          render, reference, anim, plot, props, texture
     wind                                 (may use 1, 2 and each other)
                                          never an engine
     (may use 1 and 2 only;
      never each other)

| 3 Engines | `simbiguity-aeolian`, `simbiguity-aurora`, `simbiguity-avalanche`, `simbiguity-wind` | foundation, runtime |
| 6 Bridges | `simbiguity-aeolian-wasm`, `simbiguity-aurora-wasm`, `simbiguity-avalanche-wasm`, `simbiguity-wind-wasm` | layers 1–5 |
"#;
        let updated = insert_architecture_md(fixture, "aurorademo").expect("update arch");
        assert!(updated.contains("aeolian, aurora, aurorademo,"));
        assert!(updated.contains(
            "| 3 Engines | `simbiguity-aeolian`, `simbiguity-aurora`, `simbiguity-aurorademo`, `simbiguity-avalanche`, `simbiguity-wind` |"
        ));
        assert!(updated.contains(
            "| 6 Bridges | `simbiguity-aeolian-wasm`, `simbiguity-aurora-wasm`, `simbiguity-aurorademo-wasm`, `simbiguity-avalanche-wasm`, `simbiguity-wind-wasm` |"
        ));
        assert!(insert_architecture_md(&updated, "aurorademo").is_err());
    }

    /// `insert_umbrella_manifest` inserts feature, `std` passthrough, and optional
    /// dependency in strictly sorted order and refuses duplicate features.
    #[test]
    fn insert_umbrella_manifest_inserts_sorted_and_rejects_duplicates() {
        let fixture = r#"[features]
default = ["std"]
aeolian = ["dep:simbiguity-aeolian", "core"]
aurora = ["dep:simbiguity-aurora", "core"]
wind = ["dep:simbiguity-wind", "core"]
std = [
    "simbiguity-aeolian?/std",
    "simbiguity-aurora?/std",
    "simbiguity-wind?/std",
]

[dependencies]
simbiguity-aeolian = { path = "../simbiguity-aeolian", version = "0.3.0", optional = true }
simbiguity-aurora = { path = "../simbiguity-aurora", version = "0.3.0", optional = true }
simbiguity-wind = { path = "../simbiguity-wind", version = "0.3.0", optional = true }
"#;
        let updated =
            insert_umbrella_manifest(fixture, "aurorademo", "0.3.0").expect("insert manifest");
        let violations = layers::unsorted_umbrella_manifest_entries(&updated);
        assert_eq!(
            violations.len(),
            0,
            "manifest must stay sorted: {violations:?}"
        );
        assert!(updated.contains("aurorademo = [\"dep:simbiguity-aurorademo\", \"core\"]"));
        assert!(updated.contains("\"simbiguity-aurorademo?/std\","));
        assert!(updated.contains(
            "simbiguity-aurorademo = { path = \"../simbiguity-aurorademo\", version = \"0.3.0\", optional = true }"
        ));
        assert!(insert_umbrella_manifest(&updated, "aurorademo", "0.3.0").is_err());
    }

    /// `insert_umbrella_lib` inserts the feature-gated re-export and sorted prelude
    /// entry and refuses duplicates.
    #[test]
    fn insert_umbrella_lib_inserts_reexport_and_sorted_prelude() {
        let fixture = r#"/// Aurora.
#[cfg(feature = "aurora")]
pub use simbiguity_aurora as aurora;

/// Circuits view.
#[cfg(feature = "circuits-view")]
pub use simbiguity_circuits_view as circuits_view;

pub mod prelude {
    #[cfg(feature = "aeolian")]
    pub use simbiguity_aeolian::AeolianSim;
    #[cfg(feature = "wind")]
    pub use simbiguity_wind::WindSim;

    #[cfg(feature = "anim")]
    pub use simbiguity_anim::Clock;
}
"#;
        let updated = insert_umbrella_lib(fixture, "aurorademo", "Aurora demo", "starter particle")
            .expect("insert lib");
        let reexport_pos = updated
            .find("pub use simbiguity_aurorademo as aurorademo;")
            .expect("reexport inserted");
        let view_pos = updated
            .find("#[cfg(feature = \"circuits-view\")]")
            .expect("view anchor present");
        assert!(reexport_pos < view_pos);

        let aeolian_pos = updated
            .find("#[cfg(feature = \"aeolian\")]")
            .expect("aeolian prelude");
        let new_prelude_pos = updated[aeolian_pos..]
            .find("#[cfg(feature = \"aurorademo\")]")
            .expect("aurorademo prelude")
            + aeolian_pos;
        let wind_pos = updated
            .find("#[cfg(feature = \"wind\")]")
            .expect("wind prelude");
        assert!(aeolian_pos < new_prelude_pos && new_prelude_pos < wind_pos);

        assert!(insert_umbrella_lib(&updated, "aurorademo", "Aurora demo", "blurb").is_err());
    }

    /// `insert_umbrella_lib` supports an out-of-line `pub mod prelude;`
    /// declaration and `insert_umbrella_prelude_file` inserts sorted entries
    /// into standalone `crates/simbiguity/src/prelude.rs` while rejecting duplicates.
    #[test]
    fn insert_umbrella_prelude_file_inserts_sorted_and_rejects_duplicates() {
        let lib_src = r#"/// Aurora.
#[cfg(feature = "aurora")]
pub use simbiguity_aurora as aurora;

pub mod prelude;
"#;
        let updated_lib =
            insert_umbrella_lib(lib_src, "aurorademo", "Aurora demo", "starter particle")
                .expect("insert out-of-line lib");
        assert!(updated_lib.contains("pub use simbiguity_aurorademo as aurorademo;"));
        assert!(updated_lib.contains("pub mod prelude;"));

        let prelude_src = r#"#[cfg(feature = "aeolian")]
pub use simbiguity_aeolian::AeolianSim;
#[cfg(feature = "wind")]
pub use simbiguity_wind::WindSim;

#[cfg(feature = "anim")]
pub use simbiguity_anim::Clock;
"#;
        let updated_prelude =
            insert_umbrella_prelude_file(prelude_src, "aurorademo").expect("insert prelude");
        let aeolian_pos = updated_prelude.find("simbiguity_aeolian").expect("aeolian");
        let demo_pos = updated_prelude
            .find("simbiguity_aurorademo")
            .expect("aurorademo");
        let wind_pos = updated_prelude.find("simbiguity_wind").expect("wind");
        assert!(aeolian_pos < demo_pos && demo_pos < wind_pos);
        assert!(insert_umbrella_prelude_file(&updated_prelude, "aurorademo").is_err());
    }

    /// `append_browser_api_section` groups exports into `status` and `simulation`
    /// rows, rejects empty export lists, and refuses duplicate sections.
    #[test]
    fn append_browser_api_section_groups_exports_and_rejects_duplicates() {
        let base = "## Bridges\n\n### existing: `a.wasm`\n";
        let exports = bridge_export_names("aurorademo");
        let updated =
            append_browser_api_section(base, "aurorademo", &exports).expect("append section");
        assert!(updated.contains(
            "### aurorademo: `simbiguity_aurorademo_wasm.wasm`, `engines/aurorademo.js`"
        ));
        assert!(updated.contains(
            "| status | `aurorademo_abi_version`, `aurorademo_last_error_len`, `aurorademo_last_error_ptr` |"
        ));
        assert!(updated.contains("`aurorademo_fingerprint`"));
        assert!(append_browser_api_section(&updated, "aurorademo", &exports).is_err());
        assert!(append_browser_api_section(base, "empty", &[]).is_err());
    }

    /// Template renderers substitute every placeholder cleanly across engine,
    /// metadata, bridge, web, and demo template modules.
    #[test]
    fn templates_render_without_unresolved_placeholders() {
        let spec = EngineSpec {
            name: "aurorademo".to_string(),
            title: "Aurora demo".to_string(),
            blurb: "starter particle model".to_string(),
            dry_run: false,
        };
        let rendered = [
            render("{{name}}:{{Name}}:{{version}}", &spec, "0.3.0"),
            engine_lib_rs(&spec, "0.3.0"),
            engine_error_rs(&spec, "0.3.0"),
            engine_cargo_toml(&spec, "0.3.0"),
            engine_tests_rs(&spec, "0.3.0"),
            engine_capability_toml(&spec, "0.3.0"),
            engine_timing_inventory_toml(&spec, "0.3.0"),
            engine_quickstart_rs(&spec, "0.3.0"),
            bridge_cargo_toml(&spec, "0.3.0"),
            bridge_lib_rs(&spec, "0.3.0"),
            bridge_determinism_rs(&spec, "0.3.0"),
            bridge_determinism_toml(&spec, "0.3.0"),
            bridge_tests_rs(&spec, "0.3.0"),
            site_engine_js(&spec),
            site_engine_test_js(&spec),
            site_integration_test_js(&spec),
            changelog_fragment(&spec),
            pkg_budget_txt(&spec),
            site_demo_index_html(&spec),
            site_demo_js(&spec),
            site_demo_toml(&spec, 400, 400),
        ];
        for text in &rendered {
            for placeholder in [
                "{{name}}",
                "{{Name}}",
                "{{title}}",
                "{{blurb}}",
                "{{version}}",
                "{{keywords}}",
                "{{order}}",
                "{{manifest_order}}",
                "{{starter_golden}}",
            ] {
                assert!(
                    !text.contains(placeholder),
                    "unresolved template placeholder `{placeholder}` remained in:\n{text}"
                );
            }
        }
    }

    /// Verifies the starter drift-plus-jitter constant-speed kinematics
    /// (`x₀ = 0 m`, `v = 2 m/s`, `dt = 0.5 s`, 10 steps, `σ = 0` -> bit-exact
    /// `10.0 m`) and checks that the rendered starter test template asserts the
    /// same bit-exact target.
    #[test]
    fn starter_moves_at_constant_speed() {
        let mut x = 0.0_f64;
        let v = 2.0_f64;
        let dt = 0.5_f64;
        for _ in 0..10 {
            x += v * dt;
        }
        assert_eq!(x.to_bits(), 10.0_f64.to_bits());

        let spec = EngineSpec {
            name: "aurorademo".to_string(),
            title: "Aurora demo".to_string(),
            blurb: "starter".to_string(),
            dry_run: false,
        };
        let tests_src = engine_tests_rs(&spec, "0.3.0");
        assert!(tests_src.contains("fn starter_moves_at_constant_speed()"));
        assert!(tests_src.contains("10.0_f64.to_bits()"));
    }

    /// Verifies the starter model's seeded snapshot/restore replay over 50 noisy
    /// steps (`σ = 0.3`, seed `42`, `dt = 0.1 s`) yields zero fingerprint
    /// difference (`first ^ second == 0`) and confirms the rendered starter test
    /// template asserts the same invariant.
    #[test]
    fn starter_snapshot_replays_bit_identically() {
        let run_50 = |mut rng: Rng| -> u64 {
            let mut x = 0.0_f64;
            let mut t = 0.0_f64;
            let dt = 0.1_f64;
            for _ in 0..50 {
                x += 1.5 * dt + 0.3 * float::sqrt(dt) * rng.normal();
                t += dt;
            }
            let mut bytes = [0u8; 16];
            bytes[..8].copy_from_slice(&x.to_bits().to_le_bytes());
            bytes[8..].copy_from_slice(&t.to_bits().to_le_bytes());
            fnv1a_bytes(&bytes)
        };
        let rng = Rng::new(42);
        let snap = rng.clone();
        let first = run_50(rng);
        let second = run_50(snap);
        assert_eq!(first ^ second, 0);

        let spec = EngineSpec {
            name: "aurorademo".to_string(),
            title: "Aurora demo".to_string(),
            blurb: "starter".to_string(),
            dry_run: false,
        };
        let tests_src = engine_tests_rs(&spec, "0.3.0");
        assert!(tests_src.contains("fn starter_snapshot_replays_bit_identically()"));
        assert!(tests_src.contains("assert_eq!(first ^ second, 0);"));
    }

    /// Verifies that `STARTER_GOLDEN_FINGERPRINT` matches the canonical FNV-1a 64
    /// fingerprint of the starter 1D drift-plus-jitter particle (`seed = 42`,
    /// `steps = 20`, `dt = 0.05 s`, `v = 2.0`, `σ = 0.3`).
    #[test]
    fn starter_determinism_golden_constant_matches() {
        let mut x = 0.0_f64;
        let mut t = 0.0_f64;
        let mut steps = 0_u64;
        let v = 2.0_f64;
        let sigma = 0.3_f64;
        let dt = 0.05_f64;
        let mut rng = Rng::new(42);
        for _ in 0..20 {
            x += v * dt + sigma * float::sqrt(dt) * rng.normal();
            t += dt;
            steps += 1;
        }
        let mut inner = simbiguity_core::Fingerprint::new();
        inner.f64(x).f64(t).u64(steps).f64(v).f64(sigma);
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.f64(x).f64(t).u64(steps).u64(inner.finish());
        assert_eq!(STARTER_GOLDEN_FINGERPRINT, fp.finish().to_string());
    }

    /// `apply` rolls back previously created and updated files cleanly when a later
    /// edit fails to write, and `format_dry_run` summarizes additions and diffs.
    #[test]
    fn apply_rolls_back_on_failure_and_dry_run_formats_edits() {
        let dir = TempTree(scratch_dir("rollback"));
        fs::write(dir.0.join("existing.txt"), "original\n").expect("write original");
        // Create a directory where the 3rd edit tries to write a file so `fs::write` fails.
        fs::create_dir_all(dir.0.join("blocker")).expect("create blocker dir");

        let edits = vec![
            PlannedEdit {
                path: PathBuf::from("new_dir/created.txt"),
                before: None,
                after: "fresh\n".to_string(),
            },
            PlannedEdit {
                path: PathBuf::from("existing.txt"),
                before: Some("original\n".to_string()),
                after: "original\nadded\n".to_string(),
            },
            PlannedEdit {
                path: PathBuf::from("blocker"),
                before: None,
                after: "cannot overwrite directory\n".to_string(),
            },
        ];

        let summary = format_dry_run(&edits);
        assert!(summary.contains("  A  new_dir/created.txt"));
        assert!(summary.contains("  M  existing.txt"));
        assert!(summary.contains("+ added"));

        let err = apply(&dir.0, &edits).expect_err("write to dir must fail");
        assert!(err.contains("writing blocker"));
        assert_eq!(
            fs::read_to_string(dir.0.join("existing.txt")).expect("read rolled-back file"),
            "original\n"
        );
        assert!(!dir.0.join("new_dir/created.txt").exists());
        assert!(!dir.0.join("new_dir").exists());
    }

    /// `preflight` reports every existing target path and central registry conflict
    /// in one pass and refuses workspaces whose root `Cargo.toml` dropped the
    /// `"crates/*"` glob.
    #[test]
    fn preflight_reports_all_conflicts_and_checks_workspace_glob() {
        let dir = TempTree(scratch_dir("preflight"));
        fs::write(dir.0.join("Cargo.toml"), "[workspace]\nmembers = []\n").expect("write");
        assert!(preflight(&dir.0, "tides2").is_err());

        fs::write(
            dir.0.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .expect("write");
        fs::create_dir_all(dir.0.join("site/demos/tides2")).expect("mkdir demo");
        fs::create_dir_all(dir.0.join("changelog.d")).expect("mkdir changelog");
        fs::write(dir.0.join("changelog.d/tides2.md"), "x").expect("write fragment");

        let err = preflight(&dir.0, "tides2").expect_err("conflicts must fail");
        assert!(err.contains("site/demos/tides2"));
        assert!(err.contains("changelog.d/tides2.md"));
    }

    /// Scaffolding `aurorademo` into an isolated temp copy of the repository passes
    /// every root-parameterized `repo-rules` check with zero failures.
    #[test]
    fn new_engine_scaffold_passes_repo_rules_in_temp_tree() {
        let tmp = copy_tracked_repo_subset("repo-rules");
        let args = vec![
            "aurorademo".to_string(),
            "--title".to_string(),
            "Aurora demo".to_string(),
        ];

        // Verify `plan` succeeds without mutating the tree first.
        let spec = parse_args(&args).expect("parse args");
        let planned = plan(&tmp.0, &spec).expect("plan succeeds");
        assert!(planned.len() >= 20);

        run(&tmp.0, &args).expect("scaffold aurorademo");

        let mut failures: Vec<String> = Vec::new();
        if let Err(e) = bridge_exports::check_all(&tmp.0) {
            failures.push(format!("bridge_exports: {e}"));
        }
        if let Err(e) = bridge_headers::check_all(&tmp.0) {
            failures.push(format!("bridge_headers: {e}"));
        }
        if let Err(e) = readme_demos::check_readme(&tmp.0) {
            failures.push(format!("readme_demos::check_readme: {e}"));
        }
        if let Err(e) = readme_crates::check_readme(&tmp.0) {
            failures.push(format!("readme_crates::check_readme: {e}"));
        }
        match readme_crates::crate_table_mismatches(&tmp.0) {
            Ok((missing, extra)) if missing.is_empty() && extra.is_empty() => {}
            Ok((missing, extra)) => failures.push(format!(
                "readme_crates::crate_table_mismatches: missing={missing:?} extra={extra:?}"
            )),
            Err(e) => failures.push(format!("readme_crates::crate_table_mismatches error: {e}")),
        }
        let readme_md = fs::read_to_string(tmp.0.join("README.md")).expect("README.md");
        if !readme_md.contains("[`simbiguity-aurorademo`](crates/simbiguity-aurorademo)") {
            failures.push("README.md missing scaffolded crate `simbiguity-aurorademo`".to_string());
        }
        if let Err(e) = readme_demos::check_manifest(&tmp.0) {
            failures.push(format!("readme_demos::check_manifest: {e}"));
        }
        if let Err(e) = changelog::check_unreleased(&tmp.0) {
            failures.push(format!("changelog::check_unreleased: {e}"));
        }
        if let Err(e) = changelog::load_fragments(&tmp.0) {
            failures.push(format!("changelog::load_fragments: {e}"));
        }

        let cap_path = tmp
            .0
            .join("crates/simbiguity-aurorademo/capabilities/aurorademo-starter-model.toml");
        let cap_src = fs::read_to_string(&cap_path).expect("read new capability");
        match capabilities::parse(&cap_src) {
            Ok(caps) => {
                if caps.is_empty() {
                    failures.push("capabilities: empty starter model card".to_string());
                }
                let gaps = capabilities::model_card_gaps("simbiguity-aurorademo", &caps);
                if !gaps.is_empty() {
                    failures.push(format!("model_card_gaps: {gaps:?}"));
                }
            }
            Err(e) => failures.push(format!("capabilities::parse: {e:?}")),
        }

        if let Err(e) = timing_inventory::load_workspace_timing_inventory(&tmp.0) {
            failures.push(format!("timing_inventory: {e}"));
        }
        match wasm_budget::load_budget_entries(&tmp.0.join("site/pkg-budget")) {
            Ok(entries) => {
                for artifact in [
                    "simbiguity_aurorademo_wasm.wasm",
                    "simbiguity_aurorademo_wasm.simd.wasm",
                ] {
                    if !entries.iter().any(|(name, _)| name == artifact) {
                        failures.push(format!("wasm_budget missing {artifact}"));
                    }
                }
            }
            Err(e) => failures.push(format!("wasm_budget: {e}")),
        }

        match public_api::differences(&tmp.0) {
            Ok(diffs) if diffs.is_empty() => {}
            Ok(diffs) => failures.push(format!("public_api::differences: {diffs:?}")),
            Err(e) => failures.push(format!("public_api::differences error: {e}")),
        }
        match publish::crate_readme_diffs(&tmp.0) {
            Ok(diffs) if diffs.is_empty() => {}
            Ok(diffs) => failures.push(format!("crate_readme_diffs: {diffs:?}")),
            Err(e) => failures.push(format!("crate_readme_diffs error: {e}")),
        }

        let layers_src =
            fs::read_to_string(tmp.0.join("repo-rules/src/layers.rs")).expect("layers.rs");
        match layers::parse_layer_table_source(&layers_src) {
            Ok(entries) => {
                let unsorted = layers::unsorted_layer_rows(&entries);
                if !unsorted.is_empty() {
                    failures.push(format!("LAYER_TABLE unsorted: {unsorted:?}"));
                }
            }
            Err(e) => failures.push(format!("parse_layer_table_source: {e}")),
        }
        let umbrella_toml = fs::read_to_string(tmp.0.join("crates/simbiguity/Cargo.toml"))
            .expect("umbrella Cargo.toml");
        let umbrella_unsorted = layers::unsorted_umbrella_manifest_entries(&umbrella_toml);
        if !umbrella_unsorted.is_empty() {
            failures.push(format!(
                "umbrella Cargo.toml unsorted: {umbrella_unsorted:?}"
            ));
        }
        let arch_md = fs::read_to_string(tmp.0.join("ARCHITECTURE.md")).expect("ARCHITECTURE.md");
        for expected in ["`simbiguity-aurorademo`", "`simbiguity-aurorademo-wasm`"] {
            if !arch_md.contains(expected) {
                failures.push(format!("ARCHITECTURE.md missing {expected}"));
            }
        }

        assert_eq!(
            failures.len(),
            0,
            "temp-tree repo-rules checks failed:\n  {}",
            failures.join("\n  ")
        );
    }

    /// Running `new_engine::run` a second time for an already-scaffolded engine
    /// returns an `Err` naming the existing paths and leaves 0 bytes changed across
    /// the entire tree.
    #[test]
    fn new_engine_refuses_when_any_target_exists() {
        let tmp = copy_tracked_repo_subset("idempotency");
        let args = vec![
            "aurorademo".to_string(),
            "--title".to_string(),
            "Aurora demo".to_string(),
        ];
        run(&tmp.0, &args).expect("first scaffold succeeds");

        let before = snapshot_tree_hashes(&tmp.0);
        let err = run(&tmp.0, &args).expect_err("second scaffold must fail");
        let after = snapshot_tree_hashes(&tmp.0);

        assert!(
            err.contains("already exists"),
            "expected 'already exists' error, got: {err}"
        );
        assert!(
            err.contains("crates/simbiguity-aurorademo")
                && err.contains("site/demos/aurorademo")
                && err.contains("changelog.d/aurorademo.md"),
            "expected every conflicting path in error, got: {err}"
        );

        let changed_bytes: u64 = before
            .keys()
            .chain(after.keys())
            .filter(|k| before.get(*k) != after.get(*k))
            .map(|k| {
                after
                    .get(k)
                    .or_else(|| before.get(k))
                    .map_or(1, |(len, _)| *len)
            })
            .sum();
        assert_eq!(
            changed_bytes, 0,
            "second run must change 0 bytes in the tree"
        );
    }

    /// Full end-to-end verification in a temp copy of the repo: scaffolds
    /// `aurorademo`, then runs `cargo test -p repo-rules -p simbiguity-aurorademo
    /// -p simbiguity-aurorademo-wasm` and builds the `wasm32-unknown-unknown`
    /// release bridge.
    #[test]
    #[ignore = "slow_e2e"]
    fn new_engine_end_to_end_builds_and_tests() {
        let tmp = copy_tracked_repo_subset("slow-e2e");
        let args = vec![
            "aurorademo".to_string(),
            "--title".to_string(),
            "Aurora demo".to_string(),
        ];
        run(&tmp.0, &args).expect("scaffold aurorademo");

        let target_dir = tmp.0.join("target");
        let test_status = Command::new("cargo")
            .current_dir(&tmp.0)
            .env("CARGO_TARGET_DIR", &target_dir)
            .args([
                "test",
                "-p",
                "repo-rules",
                "-p",
                "simbiguity-aurorademo",
                "-p",
                "simbiguity-aurorademo-wasm",
            ])
            .status()
            .expect("run cargo test in temp tree");
        let wasm_status = Command::new("cargo")
            .current_dir(&tmp.0)
            .env("CARGO_TARGET_DIR", &target_dir)
            .args([
                "build",
                "-p",
                "simbiguity-aurorademo-wasm",
                "--target",
                "wasm32-unknown-unknown",
                "--release",
            ])
            .status()
            .expect("run wasm32 cargo build in temp tree");

        let non_zero = usize::from(!test_status.success()) + usize::from(!wasm_status.success());
        assert_eq!(
            non_zero, 0,
            "expected 0 non-zero exits (test={test_status}, wasm={wasm_status})"
        );
    }
}
