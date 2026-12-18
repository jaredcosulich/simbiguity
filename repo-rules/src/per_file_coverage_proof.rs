//! Parser and verifier for the full per-file line coverage ledger
//! (`docs/coverage-per-file.md`), checking exact per-file arithmetic,
//! uncovered-line ranking order, top-15 agreement, and cross-reconciliation
//! against `docs/coverage-report.md` and the unloosened `90.0%` global floor.

use std::collections::{BTreeMap, BTreeSet};

use crate::lcov::{crate_name_for_path, is_excluded_coverage_path, line_percent, CrateCoverage};
pub use crate::per_file_coverage_proof_parse::{
    parse_per_file_coverage_report, ParsedPerFileReport, ParsedPerFileRow,
};
use crate::round6_coverage_proof::{verify_coverage_report, ParsedCoverageReport};

/// Repo-relative path to the recorded per-file line coverage ledger.
pub const PER_FILE_COVERAGE_PATH: &str = "docs/coverage-per-file.md";

fn verify_per_file_row(row: &ParsedPerFileRow) -> Result<String, String> {
    let path = &row.file.path;
    if is_excluded_coverage_path(path) {
        return Err(format!(
            "excluded path must not appear in source-only per-file report: '{path}'"
        ));
    }
    let expected_crate = crate_name_for_path(path)
        .ok_or_else(|| format!("file path does not map to a workspace crate: '{path}'"))?;
    if row.crate_name != expected_crate {
        return Err(format!(
            "crate column mismatch for '{path}': reported '{}', expected '{expected_crate}'",
            row.crate_name
        ));
    }
    let computed = line_percent(row.file.hit_lines, row.file.total_lines);
    if (computed - row.line_pct).abs() > 0.01 {
        return Err(format!(
            "file '{path}' percentage mismatch: reported {:.2}%, computed {computed:.2}%",
            row.line_pct
        ));
    }
    Ok(expected_crate)
}

fn verify_uncovered_sort_order(
    prev: &ParsedPerFileRow,
    curr: &ParsedPerFileRow,
) -> Result<(), String> {
    let ord = prev
        .file
        .uncovered_lines()
        .cmp(&curr.file.uncovered_lines())
        .reverse()
        .then_with(|| prev.file.path.cmp(&curr.file.path));
    if ord.is_gt() {
        return Err(format!(
            "per-file table out of order at '{}' ({} uncovered) after '{}' ({} uncovered)",
            curr.file.path,
            curr.file.uncovered_lines(),
            prev.file.path,
            prev.file.uncovered_lines()
        ));
    }
    Ok(())
}

fn verify_files_integrity_and_order(
    files: &[ParsedPerFileRow],
) -> Result<(usize, usize, BTreeMap<String, CrateCoverage>), String> {
    if files.is_empty() {
        return Err("per-file coverage table is empty".to_string());
    }
    let mut seen = BTreeSet::new();
    let mut crate_totals: BTreeMap<String, CrateCoverage> = BTreeMap::new();
    let mut sum_hit = 0usize;
    let mut sum_total = 0usize;

    for (idx, row) in files.iter().enumerate() {
        if !seen.insert(row.file.path.as_str()) {
            return Err(format!(
                "duplicate file row in per-file report: '{}'",
                row.file.path
            ));
        }
        let expected_crate = verify_per_file_row(row)?;
        if idx > 0 {
            verify_uncovered_sort_order(&files[idx - 1], row)?;
        }
        let entry = crate_totals
            .entry(expected_crate.clone())
            .or_insert_with(|| CrateCoverage {
                crate_name: expected_crate,
                files: 0,
                hit_lines: 0,
                total_lines: 0,
            });
        entry.files += 1;
        entry.hit_lines += row.file.hit_lines;
        entry.total_lines += row.file.total_lines;
        sum_hit += row.file.hit_lines;
        sum_total += row.file.total_lines;
    }

    Ok((sum_hit, sum_total, crate_totals))
}

fn verify_top_uncovered_matches_summary(
    parsed: &ParsedPerFileReport,
    summary: &ParsedCoverageReport,
) -> Result<(), String> {
    if summary.top_uncovered_files.is_empty() {
        return Ok(());
    }
    if summary.top_uncovered_files.len() != parsed.top_uncovered.len() {
        return Err(format!(
            "docs/coverage-report.md top-15 row count ({}) disagrees with per-file report ({})",
            summary.top_uncovered_files.len(),
            parsed.top_uncovered.len()
        ));
    }
    for (idx, ((s_file, _), p_row)) in summary
        .top_uncovered_files
        .iter()
        .zip(parsed.top_uncovered.iter())
        .enumerate()
    {
        if s_file != &p_row.file {
            return Err(format!(
                "top-15 row #{} disagrees between docs/coverage-report.md ('{}') and docs/coverage-per-file.md ('{}')",
                idx + 1,
                s_file.path,
                p_row.file.path
            ));
        }
    }
    Ok(())
}

fn verify_top_uncovered(
    parsed: &ParsedPerFileReport,
    summary: &ParsedCoverageReport,
) -> Result<(), String> {
    let expected_top: Vec<&ParsedPerFileRow> = parsed
        .files
        .iter()
        .filter(|r| r.file.uncovered_lines() > 0)
        .take(15)
        .collect();
    if parsed.top_uncovered.len() != expected_top.len() {
        return Err(format!(
            "top uncovered file count mismatch: table has {}, expected {}",
            parsed.top_uncovered.len(),
            expected_top.len()
        ));
    }
    for (idx, (actual, expected)) in parsed
        .top_uncovered
        .iter()
        .zip(expected_top.iter())
        .enumerate()
    {
        if actual != *expected {
            return Err(format!(
                "top uncovered row #{} mismatch: got '{}' ({}/{}), expected '{}' ({}/{})",
                idx + 1,
                actual.file.path,
                actual.file.hit_lines,
                actual.file.total_lines,
                expected.file.path,
                expected.file.hit_lines,
                expected.file.total_lines
            ));
        }
    }
    verify_top_uncovered_matches_summary(parsed, summary)
}

fn verify_crate_breakdown_matches_summary(
    crate_totals: &BTreeMap<String, CrateCoverage>,
    summary: &ParsedCoverageReport,
) -> Result<(), String> {
    if crate_totals.len() != summary.crates.len() {
        return Err(format!(
            "per-file crate count ({}) disagrees with docs/coverage-report.md ({})",
            crate_totals.len(),
            summary.crates.len()
        ));
    }
    for row in &summary.crates {
        let Some(agg) = crate_totals.get(&row.after.crate_name) else {
            return Err(format!(
                "crate '{}' present in docs/coverage-report.md is missing from per-file report",
                row.after.crate_name
            ));
        };
        if agg != &row.after {
            return Err(format!(
                "crate '{}' totals disagree between per-file report ({} files, {}/{}) and docs/coverage-report.md ({} files, {}/{})",
                row.after.crate_name,
                agg.files,
                agg.hit_lines,
                agg.total_lines,
                row.after.files,
                row.after.hit_lines,
                row.after.total_lines
            ));
        }
    }
    Ok(())
}

fn verify_target_files_match_summary(
    parsed: &ParsedPerFileReport,
    summary: &ParsedCoverageReport,
) -> Result<(), String> {
    for (target, _) in &summary.target_files {
        let Some(found) = parsed.files.iter().find(|r| r.file.path == target.path) else {
            return Err(format!(
                "Round 6 target file '{}' missing from per-file report",
                target.path
            ));
        };
        if &found.file != target {
            return Err(format!(
                "Round 6 target file '{}' counts ({}/{}) disagree with docs/coverage-report.md ({}/{})",
                target.path,
                found.file.hit_lines,
                found.file.total_lines,
                target.hit_lines,
                target.total_lines
            ));
        }
    }
    Ok(())
}

fn verify_against_summary(
    parsed: &ParsedPerFileReport,
    sum_hit: usize,
    sum_total: usize,
    crate_totals: &BTreeMap<String, CrateCoverage>,
    summary: &ParsedCoverageReport,
) -> Result<(), String> {
    if sum_hit != summary.overall_hit || sum_total != summary.overall_total {
        return Err(format!(
            "per-file sum ({sum_hit}/{sum_total}) disagrees with docs/coverage-report.md overall ({}/{})",
            summary.overall_hit, summary.overall_total
        ));
    }
    verify_crate_breakdown_matches_summary(crate_totals, summary)?;
    verify_target_files_match_summary(parsed, summary)
}

/// Parses and strictly validates `docs/coverage-per-file.md` against itself,
/// `docs/coverage-report.md`, and the unloosened `min_line_percent` floor.
pub fn verify_per_file_coverage_report(
    per_file_md: &str,
    summary_md: &str,
    min_line_percent: f64,
) -> Result<ParsedPerFileReport, String> {
    let summary = verify_coverage_report(summary_md, min_line_percent)?;
    let parsed = parse_per_file_coverage_report(per_file_md)?;
    if !parsed.coverage_check_passed {
        return Err(
            "per-file report must record a passing `codeyam-editor editor coverage-check` verdict"
                .to_string(),
        );
    }

    let (sum_hit, sum_total, crate_totals) = verify_files_integrity_and_order(&parsed.files)?;
    if parsed.files.len() != parsed.summary_files {
        return Err(format!(
            "per-file row count ({}) does not match summary file count ({})",
            parsed.files.len(),
            parsed.summary_files
        ));
    }
    if sum_hit != parsed.summary_hit || sum_total != parsed.summary_total {
        return Err(format!(
            "per-file sum ({sum_hit}/{sum_total}) does not match summary ({}/{})",
            parsed.summary_hit, parsed.summary_total
        ));
    }
    let computed_pct = line_percent(sum_hit, sum_total);
    if (computed_pct - parsed.summary_pct).abs() > 0.01 {
        return Err(format!(
            "per-file summary percentage mismatch: reported {:.2}%, computed {computed_pct:.2}%",
            parsed.summary_pct
        ));
    }
    if computed_pct < min_line_percent {
        return Err(format!(
            "per-file global coverage {computed_pct:.2}% is below required floor {min_line_percent:.2}%"
        ));
    }

    verify_against_summary(&parsed, sum_hit, sum_total, &crate_totals, &summary)?;
    verify_top_uncovered(&parsed, &summary)?;

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcov::FileCoverage;
    use crate::round6_coverage_proof::{
        baseline_8ce14c69_for_crate, BASELINE_8CE14C69_CRATES, COVERAGE_REPORT_PATH,
        GLOBAL_MIN_LINE_PERCENT, ROUND6_TARGET_FILES,
    };

    fn sample_reports() -> (String, String) {
        let mut files: Vec<FileCoverage> = ROUND6_TARGET_FILES
            .iter()
            .enumerate()
            .map(|(i, &path)| {
                let total = 100 + i * 10;
                let uncovered = 12 - i;
                FileCoverage {
                    path: path.to_string(),
                    hit_lines: total - uncovered,
                    total_lines: total,
                }
            })
            .collect();
        // Add a fully covered file (0 uncovered) to exercise the tail ordering.
        files.push(FileCoverage {
            path: "repo-rules/src/lcov.rs".to_string(),
            hit_lines: 200,
            total_lines: 200,
        });

        let mut ranked = files.clone();
        ranked.sort_by(|a, b| {
            b.uncovered_lines()
                .cmp(&a.uncovered_lines())
                .then_with(|| a.path.cmp(&b.path))
        });

        let mut crate_map: BTreeMap<String, CrateCoverage> = BTreeMap::new();
        let mut hit_sum = 0usize;
        let mut total_sum = 0usize;
        for f in &ranked {
            let k = crate_name_for_path(&f.path).unwrap();
            let entry = crate_map.entry(k.clone()).or_insert(CrateCoverage {
                crate_name: k,
                files: 0,
                hit_lines: 0,
                total_lines: 0,
            });
            entry.files += 1;
            entry.hit_lines += f.hit_lines;
            entry.total_lines += f.total_lines;
            hit_sum += f.hit_lines;
            total_sum += f.total_lines;
        }
        // Add synthetic files for the remaining 8ce14c69 baseline crates so
        // every historical crate appears in both the summary and per-file tables.
        let mut all_ranked = ranked;
        for &(cname, _, _) in BASELINE_8CE14C69_CRATES {
            if !crate_map.contains_key(cname) {
                let fpath = if cname == "xtask" {
                    "xtask/src/main.rs".to_string()
                } else {
                    format!("crates/{cname}/src/lib.rs")
                };
                let f = FileCoverage {
                    path: fpath,
                    hit_lines: 100,
                    total_lines: 100,
                };
                crate_map.insert(
                    cname.to_string(),
                    CrateCoverage {
                        crate_name: cname.to_string(),
                        files: 1,
                        hit_lines: 100,
                        total_lines: 100,
                    },
                );
                hit_sum += 100;
                total_sum += 100;
                all_ranked.push(f);
            }
        }
        all_ranked.sort_by(|a, b| {
            b.uncovered_lines()
                .cmp(&a.uncovered_lines())
                .then_with(|| a.path.cmp(&b.path))
        });

        let overall_pct = line_percent(hit_sum, total_sum);
        let cc_hit = hit_sum + 20;
        let cc_total = total_sum + 20;
        let cc_pct = line_percent(cc_hit, cc_total);

        let mut summary = format!(
            "# Round 6 Coverage Re-Measurement Report\n\n\
             ## Overall Before vs. After\n\n\
             | Stage | Hit Lines | Total Lines | Line Coverage | Delta vs. Floor (90.00%) |\n\
             |---|---:|---:|---:|---:|\n\
             | Before (Round 5, commit `44081cb`) | — | — | 85.59% | -4.41 pp |\n\
             | Before (Round 6 reproduction test) | — | — | 86.4% | -3.60 pp |\n\
             | Before (PR #1 squash-merge `8ce14c69`, 16 crates) | 13,554 | 14,935 | 90.75% | +0.75 pp |\n\
             | After (workspace source-only re-measurement) | {hit_sum} | {total_sum} | {overall_pct:.2}% | {:+.2} pp |\n\
             | After (`codeyam-editor editor coverage-check`, full LCOV) | {cc_hit} | {cc_total} | {cc_pct:.2}% | {:+.2} pp |\n\n\
             ## Per-Crate Line Coverage\n\n\
             | Crate | Before (`8ce14c69`) | Before % | Files | Hit | Total | Uncovered | After % | Delta |\n\
             |---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
            overall_pct - GLOBAL_MIN_LINE_PERCENT,
            cc_pct - GLOBAL_MIN_LINE_PERCENT,
        );
        for k in crate_map.values() {
            let ap = k.line_percent();
            if let Some((bh, bt)) = baseline_8ce14c69_for_crate(&k.crate_name) {
                let bp = line_percent(bh, bt);
                summary.push_str(&format!(
                    "| `{}` | {bh}/{bt} | {bp:.2}% | {} | {} | {} | {} | {ap:.2}% | {:+.2} pp |\n",
                    k.crate_name,
                    k.files,
                    k.hit_lines,
                    k.total_lines,
                    k.uncovered_lines(),
                    ap - bp
                ));
            } else {
                summary.push_str(&format!(
                    "| `{}` | — (new) | — | {} | {} | {} | {} | {ap:.2}% | — |\n",
                    k.crate_name,
                    k.files,
                    k.hit_lines,
                    k.total_lines,
                    k.uncovered_lines()
                ));
            }
        }
        summary.push_str("\n## Round 6 Target Files\n\n| File | Hit | Total | Uncovered | Line % |\n|---|---:|---:|---:|---:|\n");
        for &target in ROUND6_TARGET_FILES {
            let f = all_ranked.iter().find(|x| x.path == target).unwrap();
            summary.push_str(&format!(
                "| `{}` | {} | {} | {} | {:.2}% |\n",
                f.path,
                f.hit_lines,
                f.total_lines,
                f.uncovered_lines(),
                f.line_percent()
            ));
        }
        summary.push_str("\n## Top 15 Remaining Uncovered Files\n\n| File | Hit | Total | Uncovered | Line % |\n|---|---:|---:|---:|---:|\n");
        let top: Vec<&FileCoverage> = all_ranked
            .iter()
            .filter(|f| f.uncovered_lines() > 0)
            .take(15)
            .collect();
        for f in &top {
            summary.push_str(&format!(
                "| `{}` | {} | {} | {} | {:.2}% |\n",
                f.path,
                f.hit_lines,
                f.total_lines,
                f.uncovered_lines(),
                f.line_percent()
            ));
        }
        let verdict = format!(
            "coverage-check: PASS — {cc_pct:.1}% global across 1 runners ({cc_total} lines)"
        );
        summary.push_str(&format!(
            "\n## Verification\n\n- `codeyam-editor editor coverage-check`: `{verdict}`\n\n\
             ## Ledger and Acceptance Rules\n\n- Active deliverable.\n"
        ));

        let mut per_file = format!(
            "# Round 6 Per-File Line Coverage Report\n\n\
             ## Summary\n\n\
             | Stage | Files | Hit Lines | Total Lines | Uncovered | Line Coverage |\n\
             |---|---:|---:|---:|---:|---:|\n\
             | Workspace source-only (excluding `tests`/`examples`/`benches`) | {} | {hit_sum} | {total_sum} | {} | {overall_pct:.2}% |\n\n\
             - `codeyam-editor editor coverage-check`: `{verdict}`\n\n\
             ## Top 15 Uncovered Files\n\n\
             | Rank | Crate | File | Hit | Total | Uncovered | Line % |\n\
             |---:|---|---|---:|---:|---:|---:|\n",
            all_ranked.len(),
            total_sum - hit_sum
        );
        for (idx, f) in top.iter().enumerate() {
            per_file.push_str(&format!(
                "| {} | `{}` | `{}` | {} | {} | {} | {:.2}% |\n",
                idx + 1,
                crate_name_for_path(&f.path).unwrap(),
                f.path,
                f.hit_lines,
                f.total_lines,
                f.uncovered_lines(),
                f.line_percent()
            ));
        }
        per_file.push_str(
            "\n## All Instrumented Files\n\n\
             | Crate | File | Hit | Total | Uncovered | Line % |\n\
             |---|---|---:|---:|---:|---:|\n",
        );
        for f in &all_ranked {
            per_file.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} | {:.2}% |\n",
                crate_name_for_path(&f.path).unwrap(),
                f.path,
                f.hit_lines,
                f.total_lines,
                f.uncovered_lines(),
                f.line_percent()
            ));
        }

        (per_file, summary)
    }

    /// `verify_per_file_coverage_report` accepts a consistent per-file report
    /// that reconciles with the summary report and meets the 90.0% floor.
    #[test]
    fn verify_per_file_coverage_report_accepts_consistent_reports() {
        let (per_file, summary) = sample_reports();
        let parsed = verify_per_file_coverage_report(&per_file, &summary, GLOBAL_MIN_LINE_PERCENT)
            .expect("consistent per-file report must pass");
        assert!(parsed.coverage_check_passed);
        assert_eq!(parsed.files.len(), parsed.summary_files);
        assert_eq!(parsed.top_uncovered.len(), ROUND6_TARGET_FILES.len());
    }

    /// `verify_per_file_coverage_report` rejects missing PASS verdicts, duplicate
    /// paths, excluded test paths, wrong crate columns, percentage rounding
    /// drift, uncovered-line sort violations, summary mismatches, and floors.
    #[test]
    fn verify_per_file_coverage_report_rejects_integrity_and_order_violations() {
        let (per_file, summary) = sample_reports();

        let no_pass = per_file.replace("coverage-check: PASS", "coverage-check: FAIL");
        assert!(
            verify_per_file_coverage_report(&no_pass, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("coverage-check")
        );

        let dup = format!(
            "{per_file}| `repo-rules` | `repo-rules/src/lcov.rs` | 200 | 200 | 0 | 100.00% |\n"
        );
        assert!(
            verify_per_file_coverage_report(&dup, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("duplicate file row")
        );

        let excluded = format!(
            "{per_file}| `repo-rules` | `repo-rules/tests/extra.rs` | 10 | 10 | 0 | 100.00% |\n"
        );
        assert!(
            verify_per_file_coverage_report(&excluded, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("excluded path")
        );

        let bad_crate = per_file.replace(
            "| `repo-rules` | `repo-rules/src/lcov.rs` |",
            "| `xtask` | `repo-rules/src/lcov.rs` |",
        );
        assert!(
            verify_per_file_coverage_report(&bad_crate, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("crate column mismatch")
        );

        let bad_pct = per_file.replace(
            "| `repo-rules` | `repo-rules/src/lcov.rs` | 200 | 200 | 0 | 100.00% |",
            "| `repo-rules` | `repo-rules/src/lcov.rs` | 200 | 200 | 0 | 99.50% |",
        );
        assert!(
            verify_per_file_coverage_report(&bad_pct, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("percentage mismatch")
        );

        let out_of_order = per_file
            .replace(
                "| `simbiguity-circuits-view-wasm` | `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 88 | 100 | 12 | 88.00% |\n\
                 | `simbiguity-circuits-view` | `crates/simbiguity-circuits-view/src/board_layout.rs` | 99 | 110 | 11 | 90.00% |",
                "| `simbiguity-circuits-view` | `crates/simbiguity-circuits-view/src/board_layout.rs` | 99 | 110 | 11 | 90.00% |\n\
                 | `simbiguity-circuits-view-wasm` | `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 88 | 100 | 12 | 88.00% |",
            );
        assert!(
            verify_per_file_coverage_report(&out_of_order, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("out of order")
        );

        let high_floor = verify_per_file_coverage_report(&per_file, &summary, 99.9);
        assert!(high_floor.unwrap_err().contains("below required floor"));
    }

    /// `verify_per_file_coverage_report` rejects summary-row, global-sum,
    /// per-crate, target-file, and top-15 disagreements between
    /// `docs/coverage-per-file.md` and `docs/coverage-report.md`.
    #[test]
    fn verify_per_file_coverage_report_rejects_cross_report_mismatches() {
        let (per_file, summary) = sample_reports();

        let bad_file_count = per_file.replace("| 22 |", "| 21 |");
        assert!(verify_per_file_coverage_report(
            &bad_file_count,
            &summary,
            GLOBAL_MIN_LINE_PERCENT
        )
        .unwrap_err()
        .contains("does not match summary file count"));

        let dropped_top = per_file.replace(
            "| 12 | `simbiguity-circuits-view` | `crates/simbiguity-circuits-view/src/lib.rs` | 209 | 210 | 1 | 99.52% |\n",
            "",
        );
        assert!(
            verify_per_file_coverage_report(&dropped_top, &summary, GLOBAL_MIN_LINE_PERCENT)
                .unwrap_err()
                .contains("top uncovered file count mismatch")
        );

        let swapped_summary_top = summary.replace(
            "| `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 88 | 100 | 12 | 88.00% |\n\
             | `crates/simbiguity-circuits-view/src/board_layout.rs` | 99 | 110 | 11 | 90.00% |",
            "| `crates/simbiguity-circuits-view/src/board_layout.rs` | 99 | 110 | 11 | 90.00% |\n\
             | `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 88 | 100 | 12 | 88.00% |",
        );
        assert!(verify_per_file_coverage_report(
            &per_file,
            &swapped_summary_top,
            GLOBAL_MIN_LINE_PERCENT
        )
        .unwrap_err()
        .contains("top-15 row #1 disagrees"));

        let altered_target_summary = summary.replace(
            "## Round 6 Target Files\n\n| File | Hit | Total | Uncovered | Line % |\n|---|---:|---:|---:|---:|\n| `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 88 | 100 | 12 | 88.00% |",
            "## Round 6 Target Files\n\n| File | Hit | Total | Uncovered | Line % |\n|---|---:|---:|---:|---:|\n| `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 89 | 100 | 11 | 89.00% |",
        );
        assert!(verify_per_file_coverage_report(
            &per_file,
            &altered_target_summary,
            GLOBAL_MIN_LINE_PERCENT
        )
        .unwrap_err()
        .contains("Round 6 target file"));
    }

    /// Required Round 6 "1. Measure" proof: verifies `docs/coverage-per-file.md`
    /// exists, passes strict per-file arithmetic, sort-order, and top-15 checks,
    /// reconciles identically with `docs/coverage-report.md` across every crate
    /// and target file, and meets the unloosened `90.0%` global floor.
    #[test]
    fn round6_per_file_coverage_report_matches_workspace_summary_and_floor() {
        let root = crate::repo_root();
        let per_file = std::fs::read_to_string(root.join(PER_FILE_COVERAGE_PATH))
            .expect("docs/coverage-per-file.md must exist and be readable");
        let summary = std::fs::read_to_string(root.join(COVERAGE_REPORT_PATH))
            .expect("docs/coverage-report.md must exist and be readable");
        let parsed = verify_per_file_coverage_report(&per_file, &summary, GLOBAL_MIN_LINE_PERCENT)
            .expect("docs/coverage-per-file.md must satisfy strict per-file proof checks");
        assert_eq!(
            parsed.top_uncovered.len(),
            15,
            "per-file report must record the exact top-15 uncovered files"
        );
        assert!(
            parsed.files.len() >= 1_000,
            "per-file report must cover the entire workspace, found {} files",
            parsed.files.len()
        );
        assert!(
            parsed.summary_pct >= GLOBAL_MIN_LINE_PERCENT,
            "per-file global coverage {:.2}% must meet unloosened {:.2}% floor",
            parsed.summary_pct,
            GLOBAL_MIN_LINE_PERCENT
        );
    }
}
