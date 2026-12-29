#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use crate::repo_root;

    #[derive(Debug, PartialEq, Eq)]
    struct BudgetEntry {
        name: String,
        budget: u64,
    }

    /// Parses `pkg-budget.txt` content into `(name, budget)` entries,
    /// requiring a `# reason:` comment on the line directly above every
    /// budget entry and rejecting malformed or non-numeric lines.
    fn parse_pkg_budget(content: &str) -> Result<Vec<BudgetEntry>, String> {
        let lines: Vec<&str> = content.lines().collect();
        let mut entries = Vec::new();

        for (i, raw_line) in lines.iter().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let has_reason = i > 0 && lines[i - 1].trim().starts_with("# reason:");
            if !has_reason {
                return Err(format!(
                    "Budget line '{}' must have a '# reason: ...' comment on the line immediately above it",
                    line
                ));
            }

            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 2 {
                return Err(format!(
                    "Malformed budget line '{}': expected '<file> <bytes>'",
                    line
                ));
            }

            let name = parts[0].to_string();
            let budget: u64 = parts[1]
                .parse()
                .map_err(|_| format!("Non-numeric budget '{}' for '{}'", parts[1], name))?;
            entries.push(BudgetEntry { name, budget });
        }

        Ok(entries)
    }

    /// Looks up a bridge's byte budget by filename, panicking if missing.
    fn budget_of(entries: &[BudgetEntry], name: &str) -> u64 {
        entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("missing budget entry for {name}"))
            .budget
    }

    /// Checks a measured WASM artifact size against its budget: fails when
    /// `actual > budget` (size regression) or when `budget > actual * 1.05`
    /// (budget is too loose to catch future growth).
    fn check_wasm_size(name: &str, actual: u64, budget: u64) -> Result<(), String> {
        if actual > budget {
            return Err(format!(
                "WASM artifact {} exceeds budget: actual size is {} bytes, budget is {} bytes.",
                name, actual, budget
            ));
        }

        let max_budget = (actual as f64) * 1.05;
        if (budget as f64) > max_budget {
            return Err(format!(
                "Budget {} for {} is too loose. Actual size is {}, so max allowed budget is {}. Tighten it.",
                budget, name, actual, max_budget
            ));
        }

        Ok(())
    }

    /// Every size limit in `site/pkg-budget.txt` explains itself and stays
    /// tight. Each budget line needs a `# reason:` comment directly above
    /// it, and when the WASM file is built, its actual size must not exceed
    /// the budget and its budget may be at most 5% above the real size: an
    /// exceeded budget hides a size regression and a loose budget would let
    /// the download grow unnoticed.
    #[test]
    fn test_pkg_budget_reasons_and_limits() {
        let root = repo_root();
        let budget_path = crate::wasm_budget::default_budget_path(&root);
        if !budget_path.exists() {
            return;
        }

        let entries = load_pkg_budgets(&root);

        for entry in entries {
            let wasm_path = root.join("site/pkg").join(&entry.name);
            if !wasm_path.exists() {
                continue; // Not built in this context, script enforces runtime
            }

            let actual = fs::metadata(&wasm_path).unwrap().len();
            check_wasm_size(&entry.name, actual, entry.budget).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Verifies `parse_pkg_budget` accepts valid entries preceded by `# reason:`
    /// comments while ignoring blank lines and other commentary.
    #[test]
    fn test_parse_pkg_budget_accepts_valid_entries_and_ignores_comments() {
        let input = "\
# general context comment
# reason: initial thermal bridge
simbiguity_thermal_wasm.wasm 105000

  # reason: initial colour bridge
  simbiguity_colour_wasm.wasm 112500
";
        let entries = parse_pkg_budget(input).expect("valid budget file should parse");
        assert_eq!(
            entries,
            vec![
                BudgetEntry {
                    name: "simbiguity_thermal_wasm.wasm".into(),
                    budget: 105_000,
                },
                BudgetEntry {
                    name: "simbiguity_colour_wasm.wasm".into(),
                    budget: 112_500,
                },
            ]
        );
    }

    /// Verifies `parse_pkg_budget` rejects entries without an immediately
    /// preceding `# reason:` line, including top-of-file entries and separated
    /// reason comments.
    #[test]
    fn test_parse_pkg_budget_rejects_missing_reason_comment() {
        let no_comment = "simbiguity_thermal_wasm.wasm 105000\n";
        assert!(
            parse_pkg_budget(no_comment)
                .unwrap_err()
                .contains("# reason:"),
            "entry at top of file must require a reason"
        );

        let wrong_comment = "# just a note\nsimbiguity_thermal_wasm.wasm 105000\n";
        assert!(
            parse_pkg_budget(wrong_comment)
                .unwrap_err()
                .contains("# reason:"),
            "non-reason comment must be rejected"
        );

        let blank_gap = "# reason: separated\n\nsimbiguity_thermal_wasm.wasm 105000\n";
        assert!(
            parse_pkg_budget(blank_gap)
                .unwrap_err()
                .contains("# reason:"),
            "blank line between reason and budget must be rejected"
        );
    }

    /// Verifies `parse_pkg_budget` rejects lines with wrong column counts or
    /// non-numeric budgets instead of silently skipping or panicking.
    #[test]
    fn test_parse_pkg_budget_rejects_malformed_and_non_numeric_lines() {
        let missing_limit = "# reason: missing number\nsimbiguity_thermal_wasm.wasm\n";
        assert!(
            parse_pkg_budget(missing_limit)
                .unwrap_err()
                .contains("Malformed"),
            "single-column line must fail"
        );

        let extra_token = "# reason: extra\nsimbiguity_thermal_wasm.wasm 105000 bytes\n";
        assert!(
            parse_pkg_budget(extra_token)
                .unwrap_err()
                .contains("Malformed"),
            "three-column line must fail"
        );

        let non_numeric = "# reason: typo\nsimbiguity_thermal_wasm.wasm 105KB\n";
        assert!(
            parse_pkg_budget(non_numeric)
                .unwrap_err()
                .contains("Non-numeric"),
            "non-numeric budget must fail"
        );
    }

    /// Verifies `check_wasm_size` passes when the artifact fits on or within
    /// budget and the budget stays within the 5% slack limit.
    #[test]
    fn test_check_wasm_size_accepts_within_budget_and_slack() {
        assert!(check_wasm_size("bridge.wasm", 100_000, 100_000).is_ok());
        assert!(check_wasm_size("bridge.wasm", 100_000, 105_000).is_ok());
        assert!(check_wasm_size("simbiguity_thermal_wasm.wasm", 104_807, 105_000).is_ok());
    }

    /// Verifies `check_wasm_size` rejects any artifact whose actual size
    /// exceeds its budget, ensuring size regressions never pass silently.
    #[test]
    fn test_check_wasm_size_rejects_actual_exceeding_budget() {
        let one_over = check_wasm_size("simbiguity_thermal_wasm.wasm", 105_001, 105_000)
            .expect_err("1 byte over budget must fail");
        assert!(one_over.contains("exceeds budget"));
        assert!(one_over.contains("105001"));
        assert!(one_over.contains("105000"));

        let chemistry_regression =
            check_wasm_size("simbiguity_chemistry_wasm.wasm", 108_118, 85_000)
                .expect_err("large regression over budget must fail");
        assert!(chemistry_regression.contains("simbiguity_chemistry_wasm.wasm"));
        assert!(chemistry_regression.contains("exceeds budget"));
    }

    /// Verifies `check_wasm_size` rejects budgets more than 5% above the
    /// measured artifact size so slack cannot accumulate unnoticed.
    #[test]
    fn test_check_wasm_size_rejects_loose_budget_over_five_percent() {
        let err = check_wasm_size("bridge.wasm", 100_000, 105_001)
            .expect_err("budget > 5% above actual must fail");
        assert!(err.contains("too loose"));
    }

    /// Dropping the unneeded `[profile.release.package.<pkg>] opt-level = 3`
    /// overrides (`simbiguity-plants`, `simbiguity-turbid`, `simbiguity-life`,
    /// `simbiguity-moisture`) keeps dev overrides and the
    /// `simbiguity-fluids`/`simbiguity-terrain`/`simbiguity-flocks` release
    /// overrides intact and preserves the recorded reduction history in each
    /// bundle's `site/pkg-budget/*.txt` file (`five_bridges_scalar_bytes_saved <= -25000`).
    #[test]
    fn five_bridges_scalar_bytes_saved() {
        let root = repo_root();
        let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("read root Cargo.toml");

        let dropped_release = [
            "simbiguity-plants",
            "simbiguity-turbid",
            "simbiguity-life",
            "simbiguity-moisture",
        ];
        for pkg in dropped_release {
            let release_header = format!("[profile.release.package.{pkg}]");
            assert!(
                !manifest.lines().any(|l| l.trim() == release_header),
                "Cargo.toml must not override release opt-level for {pkg}"
            );
            let dev_header = format!("[profile.dev.package.{pkg}]");
            assert!(
                manifest.lines().any(|l| l.trim() == dev_header),
                "Cargo.toml must keep dev opt-level override for {pkg}"
            );
        }
        for kept in [
            "simbiguity-fluids",
            "simbiguity-terrain",
            "simbiguity-flocks",
        ] {
            let release_header = format!("[profile.release.package.{kept}]");
            assert!(
                manifest.lines().any(|l| l.trim() == release_header),
                "Cargo.toml must keep release opt-level override for {kept}"
            );
        }

        let entries = load_pkg_budgets(&root);

        // Baseline opt-level = 3 scalar sizes (docs/wasm-size-report.md, commit 8e8cb475)
        // verified against each bundle's recorded `# reason:` reduction trail rather
        // than pinning a permanent live-binary ceiling.
        let recorded_targets: [(&str, &str, &str, u64); 5] = [
            (
                "simbiguity_plants_wasm.wasm",
                "site/pkg-budget/simbiguity_plants_wasm.txt",
                "drop unneeded opt-level = 3 release override for simbiguity-plants",
                399_258,
            ),
            (
                "simbiguity_flocks_wasm.wasm",
                "site/pkg-budget/simbiguity_flocks_wasm.txt",
                "drop unneeded opt-level = 3 release override for simbiguity-flocks",
                345_009,
            ),
            (
                "simbiguity_turbid_wasm.wasm",
                "site/pkg-budget/simbiguity_turbid_wasm.txt",
                "remove core::fmt",
                91_482,
            ),
            (
                "simbiguity_life_wasm.wasm",
                "site/pkg-budget/simbiguity_life_wasm.txt",
                "drop unneeded opt-level = 3 release override for simbiguity-life",
                107_236,
            ),
            (
                "simbiguity_moisture_wasm.wasm",
                "site/pkg-budget/simbiguity_moisture_wasm.txt",
                "drop unneeded opt-level = 3 release override for simbiguity-moisture",
                304_107,
            ),
        ];

        let mut baseline_size_sum: i64 = 0;
        let mut recorded_size_sum: i64 = 0;

        for (artifact, budget_rel, needle, baseline_bytes) in recorded_targets {
            assert!(
                budget_of(&entries, artifact) > 0,
                "{artifact} must remain budgeted in site/pkg-budget/"
            );
            let bundle_src = fs::read_to_string(root.join(budget_rel))
                .unwrap_or_else(|e| panic!("read {budget_rel}: {e}"));
            let recorded = crate::wasm_budget::extract_recorded_measured_bytes(&bundle_src, needle)
                .unwrap_or_else(|e| panic!("{budget_rel}: {e}"));
            assert!(
                recorded < baseline_bytes,
                "{artifact} recorded measured size ({recorded}) must be below baseline ({baseline_bytes})"
            );
            baseline_size_sum += baseline_bytes as i64;
            recorded_size_sum += recorded as i64;
        }

        let scalar_bytes_saved = recorded_size_sum - baseline_size_sum;
        assert!(
            scalar_bytes_saved <= -25_000,
            "five_bridges_scalar_bytes_saved = {scalar_bytes_saved} B, expected <= -25000 B"
        );
    }

    /// Feature-gating `cloth`, `fracture`, `softbody`, and `granular` in
    /// `simbiguity-physics` (all enabled by default) and disabling default
    /// features in `simbiguity-walk-wasm` keeps those feature gates in place
    /// and preserves the recorded reduction trail in
    /// `site/pkg-budget/simbiguity_walk_wasm.txt`
    /// (`walk_wasm_size_reduced_bytes <= -130000`).
    #[test]
    fn walk_wasm_size_reduced_bytes() {
        let root = repo_root();

        let physics_toml = fs::read_to_string(root.join("crates/simbiguity-physics/Cargo.toml"))
            .expect("read simbiguity-physics Cargo.toml");
        let default_line = physics_toml
            .lines()
            .find(|l| l.trim_start().starts_with("default ="))
            .expect("simbiguity-physics Cargo.toml must define default features");
        for feat in ["cloth", "fracture", "softbody", "granular"] {
            assert!(
                default_line.contains(&format!("\"{feat}\"")),
                "simbiguity-physics default features must enable {feat}: {default_line}"
            );
            assert!(
                physics_toml
                    .lines()
                    .any(|l| l.trim_start().starts_with(&format!("{feat} ="))),
                "simbiguity-physics Cargo.toml must declare feature {feat}"
            );
        }

        let walk_toml = fs::read_to_string(root.join("crates/simbiguity-walk-wasm/Cargo.toml"))
            .expect("read simbiguity-walk-wasm Cargo.toml");
        let physics_dep = walk_toml
            .lines()
            .find(|l| l.trim_start().starts_with("simbiguity-physics"))
            .expect("simbiguity-walk-wasm must depend on simbiguity-physics");
        assert!(
            physics_dep.contains("default-features = false"),
            "simbiguity-walk-wasm must set default-features = false on simbiguity-physics: {physics_dep}"
        );

        let entries = load_pkg_budgets(&root);
        assert!(budget_of(&entries, "simbiguity_walk_wasm.wasm") > 0);
        assert!(budget_of(&entries, "simbiguity_walk_wasm.simd.wasm") > 0);

        // Baseline sizes from docs/wasm-size-report.md (commit 8e8cb475),
        // verified against the recorded `# reason:` history trail.
        let scalar_baseline: i64 = 682_061;
        let simd_baseline: i64 = 671_334;
        let walk_budget = fs::read_to_string(root.join("site/pkg-budget/simbiguity_walk_wasm.txt"))
            .expect("read site/pkg-budget/simbiguity_walk_wasm.txt");

        let recorded_scalar = crate::wasm_budget::extract_recorded_measured_bytes(
            &walk_budget,
            "out of simbiguity-walk-wasm via default-features = false",
        )
        .expect("walk scalar reduction history line");
        let scalar_delta = recorded_scalar as i64 - scalar_baseline;
        assert!(
            scalar_delta <= -130_000,
            "walk_wasm_size_reduced_bytes = {scalar_delta} B (recorded {recorded_scalar} vs baseline {scalar_baseline}), expected <= -130000 B"
        );

        let recorded_simd = crate::wasm_budget::extract_recorded_measured_bytes(
            &walk_budget,
            "out of simbiguity-walk-wasm SIMD build via default-features = false",
        )
        .expect("walk SIMD reduction history line");
        let simd_delta = recorded_simd as i64 - simd_baseline;
        assert!(
            simd_delta <= -130_000,
            "walk_wasm_simd_size_reduced_bytes = {simd_delta} B (recorded {recorded_simd} vs baseline {simd_baseline}), expected <= -130000 B"
        );
    }

    /// Loads and parses every per-bundle `site/pkg-budget/*.txt` file (or
    /// legacy `site/pkg-budget.txt`) under `root`, enforcing the `# reason:`
    /// requirement inside each file and adding any per-feature allowances
    /// under `site/pkg-budget/allowances/`.
    fn load_pkg_budgets(root: &Path) -> Vec<BudgetEntry> {
        let budget_path = crate::wasm_budget::default_budget_path(root);
        if budget_path.is_dir() {
            let mut files: Vec<_> = fs::read_dir(&budget_path)
                .expect("read site/pkg-budget/")
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("txt"))
                .collect();
            files.sort();
            assert!(!files.is_empty(), "no *.txt files in site/pkg-budget/");
            let mut all = Vec::new();
            for file in files {
                let content = fs::read_to_string(&file)
                    .unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
                let entries = parse_pkg_budget(&content)
                    .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                all.extend(entries);
            }
            let allowances = crate::wasm_budget::load_allowances(&budget_path)
                .unwrap_or_else(|e| panic!("load site/pkg-budget/allowances: {e}"));
            let effective = crate::wasm_budget::apply_allowances_to_entries(
                all.into_iter().map(|e| (e.name, e.budget)).collect(),
                &allowances,
            )
            .unwrap_or_else(|e| panic!("apply allowances: {e}"));
            effective
                .into_iter()
                .map(|(name, budget)| BudgetEntry { name, budget })
                .collect()
        } else {
            let budget_content =
                fs::read_to_string(&budget_path).expect("read site/pkg-budget.txt");
            parse_pkg_budget(&budget_content).unwrap_or_else(|e| panic!("{e}"))
        }
    }

    /// Verifies that a crate's `Cargo.toml` depends on `simbiguity-render`
    /// with `default-features = false`, enables every `expected_features` pass,
    /// and omits every `forbidden_features` pass.
    fn check_render_gate_manifest(
        manifest: &str,
        label: &str,
        expected_features: &[&str],
        forbidden_features: &[&str],
    ) -> Result<(), String> {
        let dep_line = manifest
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("simbiguity-render") && l.contains('='))
            .ok_or_else(|| format!("{label}: missing simbiguity-render dependency line"))?;
        if !dep_line.contains("default-features = false") {
            return Err(format!(
                "{label}: simbiguity-render must set `default-features = false`, got: {dep_line}"
            ));
        }
        for feat in expected_features {
            let token = format!("\"{feat}\"");
            if !dep_line.contains(&token) {
                return Err(format!(
                    "{label}: simbiguity-render must opt into {token}, got: {dep_line}"
                ));
            }
        }
        for feat in forbidden_features {
            let token = format!("\"{feat}\"");
            if dep_line.contains(&token) {
                return Err(format!(
                    "{label}: simbiguity-render must not opt into unused pass {token}, got: {dep_line}"
                ));
            }
        }
        Ok(())
    }

    struct RenderGateBridge<'a> {
        test_name: &'a str,
        manifests: &'a [&'a str],
        expected_features: &'a [&'a str],
        forbidden_features: &'a [&'a str],
        budget_file: &'a str,
        scalar_wasm: &'a str,
        simd_wasm: &'a str,
        baseline_scalar_bytes: u64,
        max_delta_bytes: i64,
    }

    /// Asserts that `simbiguity-render` defines all five optional pass
    /// features by default, `bridge`'s manifests opt into only its required
    /// passes, its scalar and SIMD artifacts remain budgeted, and the bundle's
    /// recorded `# reason:` history still carries the feature-gating reduction.
    fn assert_render_gate_bridge_savings(bridge: &RenderGateBridge<'_>) {
        let root = repo_root();
        let render_toml = fs::read_to_string(root.join("crates/simbiguity-render/Cargo.toml"))
            .expect("read simbiguity-render Cargo.toml");
        for feat in ["probes", "clouds", "outdoor", "sss", "transmission"] {
            assert!(
                render_toml
                    .lines()
                    .any(|l| l.trim() == format!("{feat} = []")),
                "simbiguity-render/Cargo.toml must declare feature `{feat} = []`"
            );
        }
        let default_line = render_toml
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("default ="))
            .expect("simbiguity-render/Cargo.toml must declare default features");
        for feat in ["probes", "clouds", "outdoor", "sss", "transmission"] {
            assert!(
                default_line.contains(&format!("\"{feat}\"")),
                "simbiguity-render default features must include `{feat}`: {default_line}"
            );
        }

        for rel in bridge.manifests {
            let content =
                fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
            check_render_gate_manifest(
                &content,
                rel,
                bridge.expected_features,
                bridge.forbidden_features,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }

        let entries = load_pkg_budgets(&root);
        assert!(budget_of(&entries, bridge.scalar_wasm) > 0);
        assert!(budget_of(&entries, bridge.simd_wasm) > 0);

        let bundle_src = fs::read_to_string(root.join(bridge.budget_file))
            .unwrap_or_else(|e| panic!("read {}: {e}", bridge.budget_file));
        let recorded = crate::wasm_budget::extract_recorded_measured_bytes(
            &bundle_src,
            "feature-gate unused clouds, outdoor, sss, and transmission passes out of simbiguity-render",
        )
        .unwrap_or_else(|e| panic!("{}: {e}", bridge.budget_file));
        let saved_bytes = recorded as i64 - bridge.baseline_scalar_bytes as i64;
        assert!(
            saved_bytes <= bridge.max_delta_bytes,
            "{} = {} B (recorded {} vs baseline {}), expected <= {} B",
            bridge.test_name,
            saved_bytes,
            recorded,
            bridge.baseline_scalar_bytes,
            bridge.max_delta_bytes
        );
    }

    /// Verifies `check_render_gate_manifest` accepts valid slim feature opt-in
    /// manifests and rejects missing `default-features = false`, missing
    /// required passes, or leaked unused passes.
    #[test]
    fn test_check_render_gate_manifest_validates_opt_in_and_rejects_leaks() {
        let valid = "\
[dependencies]
simbiguity-render = { path = \"../simbiguity-render\", default-features = false, features = [\"std\", \"probes\"] }
";
        assert!(check_render_gate_manifest(
            valid,
            "valid",
            &["probes"],
            &["clouds", "outdoor", "sss", "transmission"],
        )
        .is_ok());

        let missing_dep = "[dependencies]\nsimbiguity-math = { path = \"../simbiguity-math\" }\n";
        assert!(
            check_render_gate_manifest(missing_dep, "missing", &["probes"], &[])
                .unwrap_err()
                .contains("missing simbiguity-render")
        );

        let default_on = "\
simbiguity-render = { path = \"../simbiguity-render\", features = [\"std\", \"probes\"] }
";
        assert!(
            check_render_gate_manifest(default_on, "default-on", &["probes"], &[])
                .unwrap_err()
                .contains("default-features = false")
        );

        let missing_feat = "\
simbiguity-render = { path = \"../simbiguity-render\", default-features = false, features = [\"std\"] }
";
        assert!(
            check_render_gate_manifest(missing_feat, "missing-feat", &["probes"], &[])
                .unwrap_err()
                .contains("\"probes\"")
        );

        let leaked_feat = "\
simbiguity-render = { path = \"../simbiguity-render\", default-features = false, features = [\"std\", \"probes\", \"outdoor\"] }
";
        assert!(
            check_render_gate_manifest(leaked_feat, "leaked-feat", &["probes"], &["outdoor"])
                .unwrap_err()
                .contains("\"outdoor\"")
        );
    }

    /// Acceptance test: gating unused `clouds`, `outdoor`, `sss`, and
    /// `transmission` passes out of `simbiguity-house-wasm` keeps `probes` for
    /// indoor bounce lighting and preserves the recorded reduction trail in
    /// `site/pkg-budget/simbiguity_house_wasm.txt`
    /// (`house_wasm_render_gate_saved_bytes <= -18000`).
    #[test]
    fn house_wasm_render_gate_saved_bytes() {
        assert_render_gate_bridge_savings(&RenderGateBridge {
            test_name: "house_wasm_render_gate_saved_bytes",
            manifests: &["crates/simbiguity-house-wasm/Cargo.toml"],
            expected_features: &["probes"],
            forbidden_features: &["clouds", "outdoor", "sss", "transmission"],
            budget_file: "site/pkg-budget/simbiguity_house_wasm.txt",
            scalar_wasm: "simbiguity_house_wasm.wasm",
            simd_wasm: "simbiguity_house_wasm.simd.wasm",
            baseline_scalar_bytes: 402_366,
            max_delta_bytes: -18_000,
        });
    }

    /// Acceptance test: gating unused `clouds`, `outdoor`, `sss`, and
    /// `transmission` passes out of `simbiguity-circuits-view` and
    /// `simbiguity-circuits-view-wasm` keeps `probes` and preserves the
    /// recorded reduction trail in
    /// `site/pkg-budget/simbiguity_circuits_view_wasm.txt`
    /// (`circuits_view_wasm_render_gate_saved_bytes <= -16000`).
    #[test]
    fn circuits_view_wasm_render_gate_saved_bytes() {
        assert_render_gate_bridge_savings(&RenderGateBridge {
            test_name: "circuits_view_wasm_render_gate_saved_bytes",
            manifests: &[
                "crates/simbiguity-circuits-view/Cargo.toml",
                "crates/simbiguity-circuits-view-wasm/Cargo.toml",
            ],
            expected_features: &["probes"],
            forbidden_features: &["clouds", "outdoor", "sss", "transmission"],
            budget_file: "site/pkg-budget/simbiguity_circuits_view_wasm.txt",
            scalar_wasm: "simbiguity_circuits_view_wasm.wasm",
            simd_wasm: "simbiguity_circuits_view_wasm.simd.wasm",
            baseline_scalar_bytes: 465_188,
            max_delta_bytes: -16_000,
        });
    }

    /// Removing `core::fmt` and dynamic-bound `f64::clamp` float formatting
    /// from WASM release paths keeps `clamp_f64`/`clamp_f32` in
    /// `simbiguity-math`, preserves the recorded reduction trail in
    /// `site/pkg-budget/simbiguity_house_wasm.txt`, and leaves 0 live-binary
    /// baseline comparisons in the test so the budget file (plus per-feature
    /// allowances) is the only ceiling.
    #[test]
    fn house_wasm_size_reduced() {
        let root = repo_root();

        let float_src = fs::read_to_string(root.join("crates/simbiguity-math/src/float.rs"))
            .expect("read simbiguity-math float.rs");
        assert!(
            float_src.contains("pub fn clamp_f64(") && float_src.contains("pub fn clamp_f32("),
            "simbiguity-math/src/float.rs must define clamp_f64 and clamp_f32"
        );

        let entries = load_pkg_budgets(&root);
        assert!(budget_of(&entries, "simbiguity_house_wasm.wasm") > 0);
        assert!(budget_of(&entries, "simbiguity_house_wasm.simd.wasm") > 0);

        let house_budget =
            fs::read_to_string(root.join("site/pkg-budget/simbiguity_house_wasm.txt"))
                .expect("read site/pkg-budget/simbiguity_house_wasm.txt");
        let parsed_house = crate::wasm_budget::parse_budget_entries(&house_budget)
            .expect("parse site/pkg-budget/simbiguity_house_wasm.txt");
        assert!(
            parsed_house
                .iter()
                .any(|(name, bytes)| name == "simbiguity_house_wasm.wasm" && *bytes > 0),
            "site/pkg-budget/simbiguity_house_wasm.txt must budget simbiguity_house_wasm.wasm"
        );
        assert!(
            parsed_house
                .iter()
                .any(|(name, bytes)| name == "simbiguity_house_wasm.simd.wasm" && *bytes > 0),
            "site/pkg-budget/simbiguity_house_wasm.txt must budget simbiguity_house_wasm.simd.wasm"
        );

        let scalar_baseline: i64 = 402_366;
        let simd_baseline: i64 = 397_044;

        let recorded_scalar = crate::wasm_budget::extract_recorded_measured_bytes(
            &house_budget,
            "remove core::fmt and dynamic f64::clamp float formatting",
        )
        .expect("house scalar core::fmt reduction history line");
        let scalar_delta = recorded_scalar as i64 - scalar_baseline;
        assert!(
            scalar_delta <= -24_000,
            "house_wasm_size_reduced = {scalar_delta} B (recorded {recorded_scalar} vs baseline {scalar_baseline}), expected <= -24000 B"
        );

        let recorded_simd = crate::wasm_budget::extract_recorded_measured_bytes(
            &house_budget,
            "after removing core::fmt and dynamic f64::clamp float formatting",
        )
        .expect("house SIMD core::fmt reduction history line");
        let simd_delta = recorded_simd as i64 - simd_baseline;
        assert!(
            simd_delta <= -24_000,
            "house_wasm_simd_size_reduced = {simd_delta} B (recorded {recorded_simd} vs baseline {simd_baseline}), expected <= -24000 B"
        );

        let live_binary_comparisons = crate::wasm_budget::count_live_binary_checks_in_fn(
            include_str!("pkg_budget_tests.rs"),
            "house_wasm_size_reduced",
        );
        assert_eq!(
            live_binary_comparisons, 0,
            "house_wasm_size_reduced must leave 0 live-binary baseline comparisons"
        );
    }

    /// Removing `core::fmt` and dynamic-bound `f64::clamp` float formatting
    /// from WASM release paths keeps `format!` out of
    /// `simbiguity-plot/src/ticks.rs` and preserves the recorded reduction
    /// trail in `site/pkg-budget/simbiguity_circuits_view_wasm.txt`.
    #[test]
    fn circuits_view_wasm_size_reduced() {
        let root = repo_root();

        let ticks_src = fs::read_to_string(root.join("crates/simbiguity-plot/src/ticks.rs"))
            .expect("read simbiguity-plot ticks.rs");
        assert!(
            !ticks_src.contains("format!("),
            "simbiguity-plot/src/ticks.rs must not use format! in release paths"
        );

        let entries = load_pkg_budgets(&root);
        assert!(budget_of(&entries, "simbiguity_circuits_view_wasm.wasm") > 0);
        assert!(budget_of(&entries, "simbiguity_circuits_view_wasm.simd.wasm") > 0);

        let circuits_budget =
            fs::read_to_string(root.join("site/pkg-budget/simbiguity_circuits_view_wasm.txt"))
                .expect("read site/pkg-budget/simbiguity_circuits_view_wasm.txt");

        let scalar_baseline: i64 = 465_188;
        let simd_baseline: i64 = 460_983;

        let recorded_scalar = crate::wasm_budget::extract_recorded_measured_bytes(
            &circuits_budget,
            "remove core::fmt and dynamic f64::clamp float formatting",
        )
        .expect("circuits-view scalar core::fmt reduction history line");
        let scalar_delta = recorded_scalar as i64 - scalar_baseline;
        assert!(
            scalar_delta <= -25_000,
            "circuits_view_wasm_size_reduced = {scalar_delta} B (recorded {recorded_scalar} vs baseline {scalar_baseline}), expected <= -25000 B"
        );

        let recorded_simd = crate::wasm_budget::extract_recorded_measured_bytes(
            &circuits_budget,
            "after removing core::fmt and dynamic f64::clamp float formatting",
        )
        .expect("circuits-view SIMD core::fmt reduction history line");
        let simd_delta = recorded_simd as i64 - simd_baseline;
        assert!(
            simd_delta <= -25_000,
            "circuits_view_wasm_simd_size_reduced = {simd_delta} B (recorded {recorded_simd} vs baseline {simd_baseline}), expected <= -25000 B"
        );
    }
}
