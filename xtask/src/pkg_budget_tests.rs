#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    #[derive(Debug, PartialEq, Eq)]
    struct BudgetEntry {
        name: String,
        budget: u64,
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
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
        let budget_file = root.join("site/pkg-budget.txt");
        if !budget_file.exists() {
            return;
        }

        let content = fs::read_to_string(&budget_file).unwrap();
        let entries = parse_pkg_budget(&content).unwrap_or_else(|e| panic!("{e}"));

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
}
