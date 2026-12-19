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
    /// overrides intact (flocks retains `opt-level = 3` under real Fat LTO for
    /// a 1.40x SIMD speedup while still shrinking -114 KB vs v0.2.0) while
    /// tightening those 10 scalar+SIMD limits in `site/pkg-budget.txt` and saving
    /// at least 25 000 bytes across the five scalar WASM bridges
    /// (`five_bridges_scalar_bytes_saved <= -25000`).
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
        let baseline_src = fs::read_to_string(root.join("site/pkg-baseline.txt"))
            .expect("read site/pkg-baseline.txt");
        let release_baseline = crate::wasm_budget::parse_release_baseline(&baseline_src)
            .expect("parse site/pkg-baseline.txt");

        // Baseline opt-level = 3 scalar sizes (docs/wasm-size-report.md, commit 8e8cb475)
        // and pre-change scalar budgets in site/pkg-budget.txt.
        // Note: simbiguity_plants_wasm subsequently absorbed four new engines (falling
        // leaves/samaras, ArchiSimple roots + Richards moisture, growth rings + wood
        // grain baking, and forest gap dynamics); its per-bridge ceiling is governed by
        // the v0.2.0 +10% release baseline cap while it still participates in the
        // Cargo.toml opt-level check and the five-bridge aggregate byte-savings check.
        let scalar_targets: [(&str, u64, u64, bool); 5] = [
            ("simbiguity_plants_wasm.wasm", 399_258, 402_000, false),
            ("simbiguity_flocks_wasm.wasm", 345_009, 346_000, true),
            ("simbiguity_turbid_wasm.wasm", 91_482, 94_000, true),
            ("simbiguity_life_wasm.wasm", 107_236, 109_500, true),
            ("simbiguity_moisture_wasm.wasm", 304_107, 305_000, true),
        ];
        let simd_pre_budgets: [(&str, u64, bool); 5] = [
            ("simbiguity_plants_wasm.simd.wasm", 397_500, false),
            ("simbiguity_flocks_wasm.simd.wasm", 342_500, true),
            ("simbiguity_turbid_wasm.simd.wasm", 92_500, true),
            ("simbiguity_life_wasm.simd.wasm", 109_000, true),
            ("simbiguity_moisture_wasm.simd.wasm", 305_500, true),
        ];

        let mut pre_budget_sum: i64 = 0;
        let mut new_budget_sum: i64 = 0;
        let mut baseline_size_sum: i64 = 0;
        let mut measured_size_sum: i64 = 0;
        let mut all_built = true;

        for (file, baseline_bytes, pre_budget, enforce_per_bridge_drop) in scalar_targets {
            let new_budget = budget_of(&entries, file);
            if enforce_per_bridge_drop {
                if let Some(&approved_cap) = release_baseline.approvals.get(file) {
                    assert!(
                        new_budget <= approved_cap,
                        "{file} budget ({new_budget}) exceeds approved feature cap ({approved_cap})"
                    );
                } else {
                    assert!(
                        new_budget < pre_budget,
                        "{file} budget ({new_budget}) must be tightened below {pre_budget}"
                    );
                }
            }
            pre_budget_sum += pre_budget as i64;
            new_budget_sum += new_budget as i64;
            baseline_size_sum += baseline_bytes as i64;

            let wasm_path = root.join("site/pkg").join(file);
            if wasm_path.exists() {
                let actual = fs::metadata(&wasm_path).unwrap().len();
                check_wasm_size(file, actual, new_budget).unwrap_or_else(|e| panic!("{e}"));
                measured_size_sum += actual as i64;
            } else {
                all_built = false;
            }
        }

        for (file, pre_budget, enforce_per_bridge_drop) in simd_pre_budgets {
            let new_budget = budget_of(&entries, file);
            if enforce_per_bridge_drop {
                if let Some(&approved_cap) = release_baseline.approvals.get(file) {
                    assert!(
                        new_budget <= approved_cap,
                        "{file} budget ({new_budget}) exceeds approved feature cap ({approved_cap})"
                    );
                } else {
                    assert!(
                        new_budget < pre_budget,
                        "{file} budget ({new_budget}) must be tightened below {pre_budget}"
                    );
                }
            }
            let wasm_path = root.join("site/pkg").join(file);
            if wasm_path.exists() {
                let actual = fs::metadata(&wasm_path).unwrap().len();
                check_wasm_size(file, actual, new_budget).unwrap_or_else(|e| panic!("{e}"));
            }
        }

        let budget_delta = new_budget_sum - pre_budget_sum;
        assert!(
            budget_delta <= -25_000,
            "five scalar budgets must drop by at least 25000 B (got {budget_delta} B)"
        );

        if all_built {
            let scalar_bytes_saved = measured_size_sum - baseline_size_sum;
            assert!(
                scalar_bytes_saved <= -25_000,
                "five_bridges_scalar_bytes_saved = {scalar_bytes_saved} B, expected <= -25000 B"
            );
        }
    }

    /// Feature-gating `cloth`, `fracture`, `softbody`, and `granular` in
    /// `simbiguity-physics` (all enabled by default) and disabling default
    /// features in `simbiguity-walk-wasm` must tighten both walk WASM budgets
    /// in `site/pkg-budget.txt` and reduce `simbiguity_walk_wasm.wasm` by at
    /// least 130 000 bytes from its 682 061 B baseline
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

        // Pre-change budgets and baseline sizes from docs/wasm-size-report.md (commit 8e8cb475).
        let scalar_pre_budget: i64 = 689_000;
        let simd_pre_budget: i64 = 678_000;
        let scalar_baseline: i64 = 682_061;
        let simd_baseline: i64 = 671_334;

        let scalar_budget = budget_of(&entries, "simbiguity_walk_wasm.wasm");
        let simd_budget = budget_of(&entries, "simbiguity_walk_wasm.simd.wasm");
        assert!(
            (scalar_budget as i64 - scalar_pre_budget) <= -130_000,
            "simbiguity_walk_wasm.wasm budget ({scalar_budget}) must drop at least 130000 B from {scalar_pre_budget}"
        );
        assert!(
            (simd_budget as i64 - simd_pre_budget) <= -130_000,
            "simbiguity_walk_wasm.simd.wasm budget ({simd_budget}) must drop at least 130000 B from {simd_pre_budget}"
        );

        let scalar_path = root.join("site/pkg/simbiguity_walk_wasm.wasm");
        if scalar_path.exists() {
            let actual = fs::metadata(&scalar_path).unwrap().len();
            check_wasm_size("simbiguity_walk_wasm.wasm", actual, scalar_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - scalar_baseline;
            assert!(
                delta <= -130_000,
                "walk_wasm_size_reduced_bytes = {delta} B (actual {actual} vs baseline {scalar_baseline}), expected <= -130000 B"
            );
        }

        let simd_path = root.join("site/pkg/simbiguity_walk_wasm.simd.wasm");
        if simd_path.exists() {
            let actual = fs::metadata(&simd_path).unwrap().len();
            check_wasm_size("simbiguity_walk_wasm.simd.wasm", actual, simd_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - simd_baseline;
            assert!(
                delta <= -130_000,
                "walk_wasm_simd_size_reduced_bytes = {delta} B (actual {actual} vs baseline {simd_baseline}), expected <= -130000 B"
            );
        }
    }

    /// Loads and parses every per-bundle `site/pkg-budget/*.txt` file (or
    /// legacy `site/pkg-budget.txt`) under `root`, enforcing the `# reason:`
    /// requirement inside each file.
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
            all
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
        scalar_wasm: &'a str,
        simd_wasm: &'a str,
        baseline_scalar_bytes: u64,
        pre_scalar_budget: u64,
        pre_simd_budget: u64,
        max_delta_bytes: i64,
    }

    /// Asserts that `simbiguity-render` defines all five optional pass
    /// features by default, `bridge`'s manifests opt into only its required
    /// passes, its scalar and SIMD budgets tightened by at least
    /// `max_delta_bytes`, and the built WASM artifact meets the byte-savings
    /// acceptance threshold.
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
        let new_scalar_budget = budget_of(&entries, bridge.scalar_wasm);
        let budget_delta = new_scalar_budget as i64 - bridge.pre_scalar_budget as i64;
        assert!(
            budget_delta <= bridge.max_delta_bytes,
            "{}: scalar budget delta {} B ({} -> {}), expected <= {} B",
            bridge.test_name,
            budget_delta,
            bridge.pre_scalar_budget,
            new_scalar_budget,
            bridge.max_delta_bytes
        );

        let new_simd_budget = budget_of(&entries, bridge.simd_wasm);
        assert!(
            new_simd_budget < bridge.pre_simd_budget,
            "{}: SIMD budget ({new_simd_budget}) must be tightened below {}",
            bridge.test_name,
            bridge.pre_simd_budget
        );

        let scalar_path = root.join("site/pkg").join(bridge.scalar_wasm);
        if scalar_path.exists() {
            let actual = fs::metadata(&scalar_path).unwrap().len();
            check_wasm_size(bridge.scalar_wasm, actual, new_scalar_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let saved_bytes = actual as i64 - bridge.baseline_scalar_bytes as i64;
            assert!(
                saved_bytes <= bridge.max_delta_bytes,
                "{} = {} B ({} -> {}), expected <= {} B",
                bridge.test_name,
                saved_bytes,
                bridge.baseline_scalar_bytes,
                actual,
                bridge.max_delta_bytes
            );
        }

        let simd_path = root.join("site/pkg").join(bridge.simd_wasm);
        if simd_path.exists() {
            let actual = fs::metadata(&simd_path).unwrap().len();
            check_wasm_size(bridge.simd_wasm, actual, new_simd_budget)
                .unwrap_or_else(|e| panic!("{e}"));
        }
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
    /// indoor bounce lighting, tightens the scalar and SIMD budgets, and saves
    /// at least 18 000 bytes on `simbiguity_house_wasm.wasm`
    /// (`house_wasm_render_gate_saved_bytes <= -18000`).
    #[test]
    fn house_wasm_render_gate_saved_bytes() {
        assert_render_gate_bridge_savings(&RenderGateBridge {
            test_name: "house_wasm_render_gate_saved_bytes",
            manifests: &["crates/simbiguity-house-wasm/Cargo.toml"],
            expected_features: &["probes"],
            forbidden_features: &["clouds", "outdoor", "sss", "transmission"],
            scalar_wasm: "simbiguity_house_wasm.wasm",
            simd_wasm: "simbiguity_house_wasm.simd.wasm",
            baseline_scalar_bytes: 402_366,
            pre_scalar_budget: 406_000,
            pre_simd_budget: 400_000,
            max_delta_bytes: -18_000,
        });
    }

    /// Acceptance test: gating unused `clouds`, `outdoor`, `sss`, and
    /// `transmission` passes out of `simbiguity-circuits-view` and
    /// `simbiguity-circuits-view-wasm` keeps `probes`, tightens the scalar and
    /// SIMD budgets, and saves at least 16 000 bytes on
    /// `simbiguity_circuits_view_wasm.wasm`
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
            scalar_wasm: "simbiguity_circuits_view_wasm.wasm",
            simd_wasm: "simbiguity_circuits_view_wasm.simd.wasm",
            baseline_scalar_bytes: 465_188,
            pre_scalar_budget: 466_000,
            pre_simd_budget: 462_000,
            max_delta_bytes: -16_000,
        });
    }

    /// Removing `core::fmt` and dynamic-bound `f64::clamp` float formatting
    /// from WASM release paths must expose `clamp_f64`/`clamp_f32` in
    /// `simbiguity-math`, tighten both house WASM budgets in
    /// `site/pkg-budget.txt`, and reduce `simbiguity_house_wasm.wasm` by at
    /// least 24 000 bytes from its 402 366 B baseline
    /// (`house_wasm_size_reduced <= -24000`).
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

        // Pre-change budgets and baseline sizes from docs/wasm-size-report.md (commit 8e8cb475).
        let scalar_pre_budget: i64 = 406_000;
        let simd_pre_budget: i64 = 400_000;
        let scalar_baseline: i64 = 402_366;
        let simd_baseline: i64 = 397_044;

        let scalar_budget = budget_of(&entries, "simbiguity_house_wasm.wasm");
        let simd_budget = budget_of(&entries, "simbiguity_house_wasm.simd.wasm");
        assert!(
            (scalar_budget as i64 - scalar_pre_budget) <= -24_000,
            "simbiguity_house_wasm.wasm budget ({scalar_budget}) must drop at least 24000 B from {scalar_pre_budget}"
        );
        assert!(
            (simd_budget as i64 - simd_pre_budget) <= -23_500,
            "simbiguity_house_wasm.simd.wasm budget ({simd_budget}) must drop at least 23500 B from {simd_pre_budget}"
        );

        let scalar_path = root.join("site/pkg/simbiguity_house_wasm.wasm");
        if scalar_path.exists() {
            let actual = fs::metadata(&scalar_path).unwrap().len();
            check_wasm_size("simbiguity_house_wasm.wasm", actual, scalar_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - scalar_baseline;
            assert!(
                delta <= -24_000,
                "house_wasm_size_reduced = {delta} B (actual {actual} vs baseline {scalar_baseline}), expected <= -24000 B"
            );
        }

        let simd_path = root.join("site/pkg/simbiguity_house_wasm.simd.wasm");
        if simd_path.exists() {
            let actual = fs::metadata(&simd_path).unwrap().len();
            check_wasm_size("simbiguity_house_wasm.simd.wasm", actual, simd_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - simd_baseline;
            assert!(
                delta <= -24_000,
                "house_wasm_simd_size_reduced = {delta} B (actual {actual} vs baseline {simd_baseline}), expected <= -24000 B"
            );
        }
    }

    /// Removing `core::fmt` and dynamic-bound `f64::clamp` float formatting
    /// from WASM release paths must keep `format!` out of
    /// `simbiguity-plot/src/ticks.rs`, tighten both circuits-view WASM budgets
    /// in `site/pkg-budget.txt`, and reduce `simbiguity_circuits_view_wasm.wasm`
    /// by at least 25 000 bytes from its 465 188 B baseline
    /// (`circuits_view_wasm_size_reduced <= -25000`).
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

        // Pre-change budgets and baseline sizes from docs/wasm-size-report.md (commit 8e8cb475).
        let scalar_pre_budget: i64 = 466_000;
        let simd_pre_budget: i64 = 462_000;
        let scalar_baseline: i64 = 465_188;
        let simd_baseline: i64 = 460_983;

        let scalar_budget = budget_of(&entries, "simbiguity_circuits_view_wasm.wasm");
        let simd_budget = budget_of(&entries, "simbiguity_circuits_view_wasm.simd.wasm");
        assert!(
            (scalar_budget as i64 - scalar_pre_budget) <= -20_000,
            "simbiguity_circuits_view_wasm.wasm budget ({scalar_budget}) must drop at least 20000 B from {scalar_pre_budget}"
        );
        assert!(
            (simd_budget as i64 - simd_pre_budget) <= -20_000,
            "simbiguity_circuits_view_wasm.simd.wasm budget ({simd_budget}) must drop at least 20000 B from {simd_pre_budget}"
        );

        let scalar_path = root.join("site/pkg/simbiguity_circuits_view_wasm.wasm");
        if scalar_path.exists() {
            let actual = fs::metadata(&scalar_path).unwrap().len();
            check_wasm_size("simbiguity_circuits_view_wasm.wasm", actual, scalar_budget)
                .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - scalar_baseline;
            assert!(
                delta <= -25_000,
                "circuits_view_wasm_size_reduced = {delta} B (actual {actual} vs baseline {scalar_baseline}), expected <= -25000 B"
            );
        }

        let simd_path = root.join("site/pkg/simbiguity_circuits_view_wasm.simd.wasm");
        if simd_path.exists() {
            let actual = fs::metadata(&simd_path).unwrap().len();
            check_wasm_size(
                "simbiguity_circuits_view_wasm.simd.wasm",
                actual,
                simd_budget,
            )
            .unwrap_or_else(|e| panic!("{e}"));
            let delta = actual as i64 - simd_baseline;
            assert!(
                delta <= -25_000,
                "circuits_view_wasm_simd_size_reduced = {delta} B (actual {actual} vs baseline {simd_baseline}), expected <= -25000 B"
            );
        }
    }
}
