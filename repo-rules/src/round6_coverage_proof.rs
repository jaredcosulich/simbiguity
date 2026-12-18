//! Parser and verifier for the Round 6 coverage re-measurement report
//! (`docs/coverage-report.md`), checking exact per-crate and overall line
//! coverage totals, before-and-after baselines, all twelve Round 6 target
//! files, and the unloosened `90.0%` global coverage floor.

use crate::lcov::line_percent;
pub use crate::round6_coverage_proof_parse::{
    parse_coverage_report, ParsedCoverageReport, ParsedCrateRow,
};

/// Repo-relative path to the recorded Round 6 coverage re-measurement report.
pub const COVERAGE_REPORT_PATH: &str = "docs/coverage-report.md";

/// Unloosened global line-coverage floor from `.codeyam/editor.json`.
pub const GLOBAL_MIN_LINE_PERCENT: f64 = 90.0;

/// Recorded Round 5 global line coverage baseline from commit `44081cb`.
pub const ROUND5_BEFORE_PERCENT: f64 = 85.59;

/// Recorded Round 6 source-plan reproduction test baseline (`coverage-check`).
pub const ROUND6_REPRO_BEFORE_PERCENT: f64 = 86.4;

/// Earliest git-preserved per-crate LLVM line coverage baseline from PR #1
/// squash-merge commit `8ce14c69` (`2026-12-05T22:08:48Z`, 16 workspace crates,
/// 13,554 / 14,935 = 90.75%). Earlier commits (`44081cb` at 85.59%, Round 6
/// reproduction at 86.4%) were squash-merged into `8ce14c69` without separate
/// per-crate LCOV files.
pub const BASELINE_8CE14C69_CRATES: &[(&str, usize, usize)] = &[
    ("simbiguity", 11, 11),
    ("simbiguity-anim", 565, 565),
    ("simbiguity-circuits", 2083, 2261),
    ("simbiguity-circuits-puzzle", 1052, 1232),
    ("simbiguity-circuits-view", 1315, 1417),
    ("simbiguity-circuits-wasm", 658, 746),
    ("simbiguity-core", 415, 417),
    ("simbiguity-math", 1410, 1417),
    ("simbiguity-physics", 1304, 1355),
    ("simbiguity-physics-view", 207, 211),
    ("simbiguity-physics-wasm", 966, 1044),
    ("simbiguity-plot", 385, 402),
    ("simbiguity-puzzle", 51, 63),
    ("simbiguity-render", 1370, 1370),
    ("simbiguity-render-wasm", 733, 1109),
    ("xtask", 1029, 1315),
];

/// Exact overall hit and total line counts across [`BASELINE_8CE14C69_CRATES`].
pub const BASELINE_8CE14C69_TOTALS: (usize, usize) = (13_554, 14_935);

/// Looks up the `8ce14c69` baseline `(hit_lines, total_lines)` for a crate.
pub fn baseline_8ce14c69_for_crate(crate_name: &str) -> Option<(usize, usize)> {
    BASELINE_8CE14C69_CRATES
        .iter()
        .find(|&&(name, _, _)| name == crate_name)
        .map(|&(_, hit, total)| (hit, total))
}

/// The twelve workspace files enumerated by the Round 6 coverage plan
/// (`puzzle.rs` and `sandbox.rs` moved from `simbiguity-render-wasm` into
/// `simbiguity-circuits-view-wasm` in commit `af7adc7e`).
pub const ROUND6_TARGET_FILES: &[&str] = &[
    "crates/simbiguity-circuits-view-wasm/src/puzzle.rs",
    "crates/simbiguity-circuits-view/src/board_layout.rs",
    "crates/simbiguity-circuits-view-wasm/src/sandbox.rs",
    "crates/simbiguity-circuits/src/mna.rs",
    "crates/simbiguity-circuits-puzzle/src/share.rs",
    "crates/simbiguity-render-wasm/src/lib.rs",
    "crates/simbiguity-circuits-puzzle/src/lib.rs",
    "crates/simbiguity-circuits-view/src/board.rs",
    "crates/simbiguity-physics-wasm/src/lib.rs",
    "crates/simbiguity-circuits-wasm/src/lib.rs",
    "crates/simbiguity-physics/src/world.rs",
    "crates/simbiguity-circuits-view/src/lib.rs",
];

fn verify_baselines(parsed: &ParsedCoverageReport) -> Result<(), String> {
    if (parsed.before_round5_pct - ROUND5_BEFORE_PERCENT).abs() > 1e-9 {
        return Err(format!(
            "Round 5 baseline must be {ROUND5_BEFORE_PERCENT:.2}%, found {:.2}%",
            parsed.before_round5_pct
        ));
    }
    if (parsed.before_repro_pct - ROUND6_REPRO_BEFORE_PERCENT).abs() > 1e-9 {
        return Err(format!(
            "Round 6 reproduction baseline must be {ROUND6_REPRO_BEFORE_PERCENT:.1}%, found {:.2}%",
            parsed.before_repro_pct
        ));
    }
    if (parsed.before_baseline_hit, parsed.before_baseline_total) != BASELINE_8CE14C69_TOTALS {
        return Err(format!(
            "8ce14c69 baseline counts must be {}/{}, found {}/{}",
            BASELINE_8CE14C69_TOTALS.0,
            BASELINE_8CE14C69_TOTALS.1,
            parsed.before_baseline_hit,
            parsed.before_baseline_total
        ));
    }
    let baseline_pct = line_percent(parsed.before_baseline_hit, parsed.before_baseline_total);
    if (baseline_pct - parsed.before_baseline_pct).abs() > 0.01 {
        return Err(format!(
            "8ce14c69 baseline percentage mismatch: reported {:.2}%, computed {baseline_pct:.2}%",
            parsed.before_baseline_pct
        ));
    }
    if parsed.overall_total == 0 || parsed.overall_hit > parsed.overall_total {
        return Err(format!(
            "invalid overall counts: hit={}, total={}",
            parsed.overall_hit, parsed.overall_total
        ));
    }
    Ok(())
}

fn verify_crate_totals(parsed: &ParsedCoverageReport) -> Result<(), String> {
    if parsed.crates.is_empty() {
        return Err("per-crate coverage table is empty".to_string());
    }
    let mut sum_hit = 0usize;
    let mut sum_total = 0usize;
    let mut sum_before_hit = 0usize;
    let mut sum_before_total = 0usize;
    let mut baseline_crates_seen = 0usize;
    for row in &parsed.crates {
        let krate = &row.after;
        let computed = line_percent(krate.hit_lines, krate.total_lines);
        if (computed - row.after_pct).abs() > 0.01 {
            return Err(format!(
                "crate '{}' percentage mismatch: reported {:.2}%, computed {computed:.2}%",
                krate.crate_name, row.after_pct
            ));
        }
        if let Some((exp_bh, exp_bt)) = baseline_8ce14c69_for_crate(&krate.crate_name) {
            let Some((bh, bt, bp)) = row.before else {
                return Err(format!(
                    "crate '{}' is missing its 8ce14c69 before baseline ({exp_bh}/{exp_bt})",
                    krate.crate_name
                ));
            };
            if (bh, bt) != (exp_bh, exp_bt) {
                return Err(format!(
                    "crate '{}' before baseline mismatch: reported {bh}/{bt}, expected {exp_bh}/{exp_bt}",
                    krate.crate_name
                ));
            }
            let computed_bp = line_percent(bh, bt);
            if (computed_bp - bp).abs() > 0.01 {
                return Err(format!(
                    "crate '{}' before percentage mismatch: reported {bp:.2}%, computed {computed_bp:.2}%",
                    krate.crate_name
                ));
            }
            let Some(delta) = row.delta_pp else {
                return Err(format!(
                    "crate '{}' is missing its delta pp column",
                    krate.crate_name
                ));
            };
            let expected_delta = computed - computed_bp;
            if (expected_delta - delta).abs() > 0.02 {
                return Err(format!(
                    "crate '{}' delta mismatch: reported {delta:+.2} pp, computed {expected_delta:+.2} pp",
                    krate.crate_name
                ));
            }
            sum_before_hit += bh;
            sum_before_total += bt;
            baseline_crates_seen += 1;
        }
        sum_hit += krate.hit_lines;
        sum_total += krate.total_lines;
    }
    if baseline_crates_seen > 0
        && (sum_before_hit != parsed.before_baseline_hit
            || sum_before_total != parsed.before_baseline_total)
    {
        return Err(format!(
            "per-crate 8ce14c69 baseline sum ({sum_before_hit}/{sum_before_total}) does not match overall baseline ({}/{})",
            parsed.before_baseline_hit, parsed.before_baseline_total
        ));
    }
    if sum_hit != parsed.overall_hit || sum_total != parsed.overall_total {
        return Err(format!(
            "per-crate sum ({sum_hit}/{sum_total}) does not match overall ({}/{})",
            parsed.overall_hit, parsed.overall_total
        ));
    }
    Ok(())
}

fn verify_coverage_check_reconciliation(
    parsed: &ParsedCoverageReport,
    min_line_percent: f64,
) -> Result<(), String> {
    if !parsed.coverage_check_passed {
        return Err(
            "report must record a passing `codeyam-editor editor coverage-check` verdict"
                .to_string(),
        );
    }
    if parsed.coverage_check_total == 0 || parsed.coverage_check_hit > parsed.coverage_check_total {
        return Err(format!(
            "invalid coverage-check counts: hit={}, total={}",
            parsed.coverage_check_hit, parsed.coverage_check_total
        ));
    }
    let cc_computed = line_percent(parsed.coverage_check_hit, parsed.coverage_check_total);
    if (cc_computed - parsed.coverage_check_pct).abs() > 0.01 {
        return Err(format!(
            "coverage-check percentage mismatch: reported {:.2}%, computed {cc_computed:.2}%",
            parsed.coverage_check_pct
        ));
    }
    if cc_computed < min_line_percent {
        return Err(format!(
            "coverage-check percentage {cc_computed:.2}% is below required floor {min_line_percent:.2}%"
        ));
    }
    if parsed.coverage_check_total < parsed.overall_total {
        return Err(format!(
            "coverage-check total lines ({}) cannot be smaller than source-only total ({})",
            parsed.coverage_check_total, parsed.overall_total
        ));
    }
    let Some(verdict_pct) = parsed.verdict_pct else {
        return Err("missing parsed percentage in coverage-check verdict line".to_string());
    };
    let Some(verdict_lines) = parsed.verdict_lines else {
        return Err("missing parsed line count in coverage-check verdict line".to_string());
    };
    if (cc_computed - verdict_pct).abs() > 0.1 {
        return Err(format!(
            "coverage-check verdict percentage ({verdict_pct:.1}%) disagrees with table ({cc_computed:.2}%)"
        ));
    }
    if verdict_lines != parsed.coverage_check_total {
        return Err(format!(
            "coverage-check verdict line count ({verdict_lines}) disagrees with table ({})",
            parsed.coverage_check_total
        ));
    }
    if !parsed.has_ledger_section {
        return Err("report is missing `## Ledger and Acceptance Rules` section".to_string());
    }
    Ok(())
}

fn verify_target_files(parsed: &ParsedCoverageReport) -> Result<(), String> {
    for &required_file in ROUND6_TARGET_FILES {
        let Some((file, reported_pct)) = parsed
            .target_files
            .iter()
            .find(|(f, _)| f.path == required_file)
        else {
            return Err(format!(
                "missing Round 6 target file in report: {required_file}"
            ));
        };
        if file.total_lines == 0 {
            return Err(format!(
                "Round 6 target file has zero instrumented lines: {required_file}"
            ));
        }
        let computed = line_percent(file.hit_lines, file.total_lines);
        if (computed - *reported_pct).abs() > 0.01 {
            return Err(format!(
                "target file '{required_file}' percentage mismatch: reported {reported_pct:.2}%, computed {computed:.2}%"
            ));
        }
    }
    Ok(())
}

/// Parses and strictly validates `docs/coverage-report.md` against
/// `min_line_percent`, exact per-crate arithmetic sums, 2-decimal percentage
/// rounding (`<= 0.01` percentage-point tolerance), Round 6 baselines, all
/// twelve Round 6 target files, and a recorded `coverage-check: PASS` verdict.
pub fn verify_coverage_report(
    report: &str,
    min_line_percent: f64,
) -> Result<ParsedCoverageReport, String> {
    let parsed = parse_coverage_report(report)?;
    verify_baselines(&parsed)?;
    verify_crate_totals(&parsed)?;

    let overall_computed = line_percent(parsed.overall_hit, parsed.overall_total);
    if (overall_computed - parsed.overall_pct).abs() > 0.01 {
        return Err(format!(
            "overall percentage mismatch: reported {:.2}%, computed {overall_computed:.2}%",
            parsed.overall_pct
        ));
    }
    if overall_computed < min_line_percent {
        return Err(format!(
            "overall coverage {overall_computed:.2}% is below required floor {min_line_percent:.2}%"
        ));
    }

    verify_target_files(&parsed)?;
    verify_coverage_check_reconciliation(&parsed, min_line_percent)?;

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_passing_report() -> String {
        let mut s = String::from(
            "# Round 6 Coverage Re-Measurement Report\n\n\
             ## Overall Before vs. After\n\n\
             | Stage | Hit Lines | Total Lines | Line Coverage | Delta vs. Floor (90.00%) |\n\
             |---|---:|---:|---:|---:|\n\
             | Before (Round 5, commit `44081cb`) | — | — | 85.59% | -4.41 pp |\n\
             | Before (Round 6 reproduction test) | — | — | 86.4% | -3.60 pp |\n\
             | Before (PR #1 squash-merge `8ce14c69`, 16 crates) | 13,554 | 14,935 | 90.75% | +0.75 pp |\n\
             | After (workspace source-only re-measurement) | 1,140 | 1,200 | 95.00% | +5.00 pp |\n\
             | After (`codeyam-editor editor coverage-check`, full LCOV) | 1,235 | 1,300 | 95.00% | +5.00 pp |\n\n\
             ## Per-Crate Line Coverage\n\n\
             | Crate | Before (`8ce14c69`) | Before % | Files | Hit | Total | Uncovered | After % | Delta |\n\
             |---|---:|---:|---:|---:|---:|---:|---:|---:|\n\
             | `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 30 | 95.00% | — |\n\
             | `simbiguity-new-b` | — (new) | — | 6 | 570 | 600 | 30 | 95.00% | — |\n\n\
             ## Round 6 Target Files\n\n\
             | File | Hit | Total | Uncovered | Line % |\n\
             |---|---:|---:|---:|---:|\n",
        );
        for &path in ROUND6_TARGET_FILES {
            s.push_str(&format!("| `{path}` | 95 | 100 | 5 | 95.00% |\n"));
        }
        s.push_str(
            "\n## Verification\n\n\
             - `codeyam-editor editor coverage-check`: `coverage-check: PASS — 95.0% global across 1 runners (1300 lines)`\n\n\
             ## Ledger and Acceptance Rules\n\n\
             - Closes deferred deliverable `plan-4-re-measure-2`.\n",
        );
        s
    }

    /// `parse_coverage_report` parses comma-formatted counts and all report
    /// sections, and rejects missing rows, malformed tables, bad percentages,
    /// and inconsistent uncovered counts.
    #[test]
    fn parse_coverage_report_parses_tables_and_rejects_malformed_rows() {
        let ok = sample_passing_report();
        let parsed = parse_coverage_report(&ok).expect("valid report");
        assert_eq!(parsed.before_baseline_hit, 13_554);
        assert_eq!(parsed.before_baseline_total, 14_935);
        assert_eq!(parsed.overall_hit, 1140);
        assert_eq!(parsed.overall_total, 1200);
        assert_eq!(parsed.coverage_check_hit, 1235);
        assert_eq!(parsed.coverage_check_total, 1300);
        assert_eq!(parsed.verdict_pct, Some(95.0));
        assert_eq!(parsed.verdict_lines, Some(1300));
        assert!(parsed.has_ledger_section);
        assert_eq!(parsed.crates.len(), 2);
        assert_eq!(parsed.target_files.len(), ROUND6_TARGET_FILES.len());
        assert!(parsed.coverage_check_passed);

        let no_r5 = ok.replace("Round 5, commit `44081cb`", "Other baseline");
        assert!(parse_coverage_report(&no_r5)
            .unwrap_err()
            .contains("Round 5"));

        let no_repro = ok.replace("Round 6 reproduction", "Other repro");
        assert!(parse_coverage_report(&no_repro)
            .unwrap_err()
            .contains("reproduction"));

        let bad_uncovered = ok.replace(
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 30 | 95.00% | — |",
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 29 | 95.00% | — |",
        );
        assert!(parse_coverage_report(&bad_uncovered)
            .unwrap_err()
            .contains("inconsistent uncovered count"));

        let bad_pct = ok.replace("95.00%", "105.00%");
        assert!(parse_coverage_report(&bad_pct)
            .unwrap_err()
            .contains("out of [0, 100]"));

        let short_crate_row = ok.replace(
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 30 | 95.00% | — |",
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 |",
        );
        assert!(parse_coverage_report(&short_crate_row)
            .unwrap_err()
            .contains("malformed crate row"));

        let short_file_row = ok.replace(
            "| `crates/simbiguity-circuits/src/mna.rs` | 95 | 100 | 5 | 95.00% |",
            "| `crates/simbiguity-circuits/src/mna.rs` | 95 | 100 |",
        );
        assert!(parse_coverage_report(&short_file_row)
            .unwrap_err()
            .contains("malformed target file row"));
    }

    /// `verify_coverage_report` enforces baselines, exact crate-to-overall
    /// integer sums, 0.01 pp rounding, the 90.0% floor, all 12 Round 6 target
    /// files, exact `coverage-check` reconciliation, and the ledger section.
    #[test]
    fn verify_coverage_report_enforces_arithmetic_floor_targets_and_verdict() {
        let ok = sample_passing_report();
        assert!(verify_coverage_report(&ok, GLOBAL_MIN_LINE_PERCENT).is_ok());

        let (sum_bh, sum_bt) = BASELINE_8CE14C69_CRATES
            .iter()
            .fold((0usize, 0usize), |(h, t), &(_, bh, bt)| (h + bh, t + bt));
        assert_eq!((sum_bh, sum_bt), BASELINE_8CE14C69_TOTALS);
        assert_eq!(baseline_8ce14c69_for_crate("xtask"), Some((1029, 1315)));
        assert_eq!(baseline_8ce14c69_for_crate("unknown-crate"), None);

        let wrong_r5 = ok.replace("85.59%", "86.00%");
        assert!(verify_coverage_report(&wrong_r5, GLOBAL_MIN_LINE_PERCENT)
            .unwrap_err()
            .contains("Round 5 baseline"));

        let wrong_repro = ok.replace("86.4%", "87.0%");
        assert!(
            verify_coverage_report(&wrong_repro, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("reproduction baseline")
        );

        let sum_mismatch = ok.replace("1,140 | 1,200 | 95.00%", "1,139 | 1,200 | 94.92%");
        assert!(
            verify_coverage_report(&sum_mismatch, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("per-crate sum")
        );

        let bad_crate_pct = ok.replace(
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 30 | 95.00% | — |",
            "| `simbiguity-new-a` | — (new) | — | 6 | 570 | 600 | 30 | 95.05% | — |",
        );
        assert!(
            verify_coverage_report(&bad_crate_pct, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("percentage mismatch")
        );

        let below_floor = ok
            .replace("1,140 | 1,200 | 95.00%", "1,020 | 1,200 | 85.00%")
            .replace("570 | 600 | 30 | 95.00%", "510 | 600 | 90 | 85.00%");
        assert!(
            verify_coverage_report(&below_floor, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("below required floor")
        );

        let missing_target = ok.replace(
            "| `crates/simbiguity-physics/src/world.rs` | 95 | 100 | 5 | 95.00% |\n",
            "",
        );
        assert!(
            verify_coverage_report(&missing_target, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("missing Round 6 target file")
        );

        let zero_target = ok.replace(
            "| `crates/simbiguity-physics/src/world.rs` | 95 | 100 | 5 | 95.00% |",
            "| `crates/simbiguity-physics/src/world.rs` | 0 | 0 | 0 | 0.00% |",
        );
        assert!(
            verify_coverage_report(&zero_target, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("zero instrumented lines")
        );

        let no_pass = ok.replace("coverage-check: PASS", "coverage-check: FAIL");
        assert!(verify_coverage_report(&no_pass, GLOBAL_MIN_LINE_PERCENT)
            .unwrap_err()
            .contains("coverage-check"));

        let verdict_mismatch = ok.replace("(1300 lines)", "(1299 lines)");
        assert!(
            verify_coverage_report(&verdict_mismatch, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("verdict line count")
        );

        let no_ledger = ok.replace("## Ledger and Acceptance Rules", "## Notes");
        assert!(verify_coverage_report(&no_ledger, GLOBAL_MIN_LINE_PERCENT)
            .unwrap_err()
            .contains("Ledger and Acceptance Rules"));
    }

    /// Required Round 6 re-measurement proof: verifies `docs/coverage-report.md`
    /// exists, passes strict per-crate (before `8ce14c69` and after) and overall
    /// arithmetic verification, reconciles with `coverage-check`, includes all
    /// 12 Round 6 target files, preserves the unloosened `90.0%` floor in
    /// `.codeyam/editor.json`, and meets `>= 90.0%` globally.
    #[test]
    fn round6_coverage_report_meets_global_floor_and_arithmetic_checks() {
        let root = crate::repo_root();
        let report_path = root.join(COVERAGE_REPORT_PATH);
        let report = std::fs::read_to_string(&report_path)
            .expect("docs/coverage-report.md must exist and be readable");
        let parsed = verify_coverage_report(&report, GLOBAL_MIN_LINE_PERCENT)
            .expect("docs/coverage-report.md must satisfy strict coverage proof checks");
        assert!(
            parsed.overall_pct >= GLOBAL_MIN_LINE_PERCENT,
            "workspace line coverage {:.2}% must meet unloosened {:.2}% floor",
            parsed.overall_pct,
            GLOBAL_MIN_LINE_PERCENT
        );
        assert!(
            parsed.coverage_check_pct >= GLOBAL_MIN_LINE_PERCENT,
            "coverage-check percentage {:.2}% must meet unloosened {:.2}% floor",
            parsed.coverage_check_pct,
            GLOBAL_MIN_LINE_PERCENT
        );
        let baseline_rows = parsed.crates.iter().filter(|r| r.before.is_some()).count();
        assert_eq!(
            baseline_rows,
            BASELINE_8CE14C69_CRATES.len(),
            "all {} historical 8ce14c69 crates must carry before/after rows",
            BASELINE_8CE14C69_CRATES.len()
        );
        assert!(
            parsed.crates.len() >= 100,
            "workspace coverage report must measure every workspace crate, found {}",
            parsed.crates.len()
        );

        let editor_cfg = std::fs::read_to_string(root.join(".codeyam/editor.json"))
            .expect(".codeyam/editor.json must be readable");
        let parsed_cfg = crate::json::parse(&editor_cfg).expect("editor.json valid JSON");
        let min_pct = parsed_cfg
            .get("coverageThresholds")
            .and_then(|v| v.get("global"))
            .and_then(|v| v.get("minLinePercent"))
            .and_then(crate::json::Json::as_f64)
            .expect("coverageThresholds.global.minLinePercent must exist");
        assert!(
            min_pct >= GLOBAL_MIN_LINE_PERCENT,
            "coverageThresholds.global.minLinePercent ({min_pct}) must not be loosened below {GLOBAL_MIN_LINE_PERCENT}"
        );
    }
}
