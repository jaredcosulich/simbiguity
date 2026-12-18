//! Markdown parser for `docs/coverage-per-file.md`.
//!
//! Extracted from `per_file_coverage_proof` so report parsing and strict
//! arithmetic/cross-reconciliation verification live in separate single-concern
//! modules.

use crate::coverage_markdown_cells::{
    check_uncovered_count, parse_percent_cell, parse_usize_cell, strip_backticks,
};
use crate::lcov::FileCoverage;

/// One parsed file row from `docs/coverage-per-file.md`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPerFileRow {
    /// Workspace crate name recorded in the `Crate` column.
    pub crate_name: String,
    /// Parsed file path and line hit/total counts.
    pub file: FileCoverage,
    /// Reported line coverage percentage (`0.0..=100.0`).
    pub line_pct: f64,
}

/// Parsed contents of `docs/coverage-per-file.md`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPerFileReport {
    /// Total instrumented file count recorded in `## Summary`.
    pub summary_files: usize,
    /// Total hit lines recorded in `## Summary`.
    pub summary_hit: usize,
    /// Total instrumented lines recorded in `## Summary`.
    pub summary_total: usize,
    /// Reported global line coverage percentage in `## Summary`.
    pub summary_pct: f64,
    /// Whether `## Summary` records a passing `coverage-check: PASS` verdict.
    pub coverage_check_passed: bool,
    /// Ranked rows parsed from `## Top 15 Uncovered Files`.
    pub top_uncovered: Vec<ParsedPerFileRow>,
    /// Full per-file rows parsed from `## All Instrumented Files`.
    pub files: Vec<ParsedPerFileRow>,
}

fn parse_file_metrics_cells(
    kind: &str,
    crate_name: &str,
    path: &str,
    metric_cols: &[&str],
) -> Result<ParsedPerFileRow, String> {
    let hit_lines = parse_usize_cell(metric_cols[0], path)?;
    let total_lines = parse_usize_cell(metric_cols[1], path)?;
    let uncovered = parse_usize_cell(metric_cols[2], path)?;
    let line_pct = parse_percent_cell(metric_cols[3], path)?;
    check_uncovered_count(kind, path, hit_lines, total_lines, uncovered)?;
    Ok(ParsedPerFileRow {
        crate_name: crate_name.to_string(),
        file: FileCoverage {
            path: path.to_string(),
            hit_lines,
            total_lines,
        },
        line_pct,
    })
}

fn parse_ranked_file_row(
    line: &str,
    cols: &[&str],
    expected_rank: usize,
) -> Result<Option<ParsedPerFileRow>, String> {
    if cols.len() < 8 {
        return Err(format!("malformed top uncovered file row: {line}"));
    }
    let Some(crate_name) = strip_backticks(cols[2]) else {
        return Ok(None);
    };
    let Some(path) = strip_backticks(cols[3]) else {
        return Err(format!("missing backticked file path in top row: {line}"));
    };
    let rank = parse_usize_cell(cols[1], "rank")?;
    if rank != expected_rank {
        return Err(format!(
            "top uncovered file rank mismatch for '{path}': expected {expected_rank}, found {rank}"
        ));
    }
    parse_file_metrics_cells("top file", crate_name, path, &cols[4..8]).map(Some)
}

fn parse_all_file_row(line: &str, cols: &[&str]) -> Result<Option<ParsedPerFileRow>, String> {
    if cols.len() < 7 {
        return Err(format!("malformed per-file row: {line}"));
    }
    let Some(crate_name) = strip_backticks(cols[1]) else {
        return Ok(None);
    };
    let Some(path) = strip_backticks(cols[2]) else {
        return Err(format!("missing backticked file path in row: {line}"));
    };
    parse_file_metrics_cells("file", crate_name, path, &cols[3..7]).map(Some)
}

/// Parses the Markdown sections and tables of `docs/coverage-per-file.md`.
pub fn parse_per_file_coverage_report(report: &str) -> Result<ParsedPerFileReport, String> {
    let mut section = "";
    let mut summary: Option<(usize, usize, usize, f64)> = None;
    let mut coverage_check_passed = false;
    let mut top_uncovered = Vec::new();
    let mut files = Vec::new();

    for raw in report.lines() {
        let line = raw.trim();
        if let Some(heading) = line.strip_prefix("## ") {
            section = heading.trim();
            continue;
        }
        if section == "Summary" && line.contains("coverage-check: PASS") {
            coverage_check_passed = true;
        }
        if !line.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.len() < 4 || cols[1].starts_with("---") {
            continue;
        }

        match section {
            "Summary" if cols.len() >= 7 && cols[1].starts_with("Workspace source-only") => {
                let file_count = parse_usize_cell(cols[2], "summary files")?;
                let hit = parse_usize_cell(cols[3], "summary hit")?;
                let total = parse_usize_cell(cols[4], "summary total")?;
                let uncovered = parse_usize_cell(cols[5], "summary uncovered")?;
                let pct = parse_percent_cell(cols[6], "summary percent")?;
                check_uncovered_count("summary", "workspace", hit, total, uncovered)?;
                summary = Some((file_count, hit, total, pct));
            }
            "Top 15 Uncovered Files" => {
                if let Some(row) = parse_ranked_file_row(line, &cols, top_uncovered.len() + 1)? {
                    top_uncovered.push(row);
                }
            }
            "All Instrumented Files" => {
                if let Some(row) = parse_all_file_row(line, &cols)? {
                    files.push(row);
                }
            }
            _ => {}
        }
    }

    let (summary_files, summary_hit, summary_total, summary_pct) =
        summary.ok_or_else(|| "missing Workspace source-only row in ## Summary".to_string())?;

    Ok(ParsedPerFileReport {
        summary_files,
        summary_hit,
        summary_total,
        summary_pct,
        coverage_check_passed,
        top_uncovered,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_per_file_markdown() -> String {
        "\
# Round 6 Per-File Line Coverage Report

## Summary

| Stage | Files | Hit Lines | Total Lines | Uncovered | Line Coverage |
|---|---:|---:|---:|---:|---:|
| Workspace source-only (excluding `tests`/`examples`/`benches`) | 2 | 1,090 | 1,200 | 110 | 90.83% |

- `codeyam-editor editor coverage-check`: `coverage-check: PASS — 90.8% global across 1 runners (1200 lines)`

## Top 15 Uncovered Files

| Rank | Crate | File | Hit | Total | Uncovered | Line % |
|---:|---|---|---:|---:|---:|---:|
| 1 | `xtask` | `xtask/src/main.rs` | 90 | 200 | 110 | 45.00% |

## All Instrumented Files

| Crate | File | Hit | Total | Uncovered | Line % |
|---|---|---:|---:|---:|---:|
| `xtask` | `xtask/src/main.rs` | 90 | 200 | 110 | 45.00% |
| `repo-rules` | `repo-rules/src/lcov.rs` | 1,000 | 1,000 | 0 | 100.00% |
"
        .to_string()
    }

    /// `parse_per_file_coverage_report` parses comma-formatted summary counts,
    /// the passing `coverage-check` marker, ranked top-15 rows, and all-file rows.
    #[test]
    fn parse_per_file_coverage_report_parses_all_sections() {
        let parsed = parse_per_file_coverage_report(&sample_per_file_markdown())
            .expect("valid per-file report");
        assert_eq!(parsed.summary_files, 2);
        assert_eq!(parsed.summary_hit, 1_090);
        assert_eq!(parsed.summary_total, 1_200);
        assert!((parsed.summary_pct - 90.83).abs() < 1e-12);
        assert!(parsed.coverage_check_passed);
        assert_eq!(parsed.top_uncovered.len(), 1);
        assert_eq!(parsed.top_uncovered[0].crate_name, "xtask");
        assert_eq!(parsed.top_uncovered[0].file.path, "xtask/src/main.rs");
        assert_eq!(parsed.files.len(), 2);
        assert_eq!(parsed.files[1].file.hit_lines, 1_000);
        assert_eq!(parsed.files[1].file.uncovered_lines(), 0);
    }

    /// `parse_per_file_coverage_report` rejects missing summary rows, malformed
    /// table rows, missing backticked file paths, rank mismatches, and
    /// inconsistent uncovered line counts.
    #[test]
    fn parse_per_file_coverage_report_rejects_malformed_and_inconsistent_rows() {
        let ok = sample_per_file_markdown();

        let no_summary = ok.replace("Workspace source-only", "Other");
        assert!(parse_per_file_coverage_report(&no_summary)
            .unwrap_err()
            .contains("missing Workspace source-only row"));

        let short_top = ok.replace(
            "| 1 | `xtask` | `xtask/src/main.rs` | 90 | 200 | 110 | 45.00% |",
            "| 1 | `xtask` | `xtask/src/main.rs` | 90 |",
        );
        assert!(parse_per_file_coverage_report(&short_top)
            .unwrap_err()
            .contains("malformed top uncovered file row"));

        let unquoted_top = ok.replace(
            "| 1 | `xtask` | `xtask/src/main.rs` |",
            "| 1 | `xtask` | xtask/src/main.rs |",
        );
        assert!(parse_per_file_coverage_report(&unquoted_top)
            .unwrap_err()
            .contains("missing backticked file path"));

        let bad_rank = ok.replace(
            "| 1 | `xtask` | `xtask/src/main.rs` |",
            "| 2 | `xtask` | `xtask/src/main.rs` |",
        );
        assert!(parse_per_file_coverage_report(&bad_rank)
            .unwrap_err()
            .contains("rank mismatch"));

        let short_all = ok.replace(
            "| `repo-rules` | `repo-rules/src/lcov.rs` | 1,000 | 1,000 | 0 | 100.00% |",
            "| `repo-rules` | `repo-rules/src/lcov.rs` | 1,000 |",
        );
        assert!(parse_per_file_coverage_report(&short_all)
            .unwrap_err()
            .contains("malformed per-file row"));

        let unquoted_all = ok.replace(
            "| `repo-rules` | `repo-rules/src/lcov.rs` |",
            "| `repo-rules` | repo-rules/src/lcov.rs |",
        );
        assert!(parse_per_file_coverage_report(&unquoted_all)
            .unwrap_err()
            .contains("missing backticked file path"));

        let bad_uncovered = ok.replace(
            "| `xtask` | `xtask/src/main.rs` | 90 | 200 | 110 | 45.00% |",
            "| `xtask` | `xtask/src/main.rs` | 90 | 200 | 109 | 45.00% |",
        );
        assert!(parse_per_file_coverage_report(&bad_uncovered)
            .unwrap_err()
            .contains("inconsistent uncovered count"));
    }
}
