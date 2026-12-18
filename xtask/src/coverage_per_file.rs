//! Per-file Markdown report formatting and top-uncovered console summary for
//! `xtask coverage --per-file-out <path>`.

use repo_rules::lcov::{crate_name_for_path, FileCoverage, WorkspaceCoverage};
use repo_rules::round6_coverage_proof::{COVERAGE_REPORT_PATH, GLOBAL_MIN_LINE_PERCENT};

fn push_summary_section(
    md: &mut String,
    cov: &WorkspaceCoverage,
    coverage_check_line: Option<&str>,
) {
    md.push_str("## Summary\n\n");
    md.push_str("| Stage | Files | Hit Lines | Total Lines | Uncovered | Line Coverage |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|\n");
    md.push_str(&format!(
        "| Workspace source-only (excluding `tests`/`examples`/`benches`) | {} | {} | {} | {} | {:.2}% |\n\n",
        cov.files.len(),
        cov.hit_lines,
        cov.total_lines,
        cov.uncovered_lines(),
        cov.line_percent()
    ));
    if let Some(line) = coverage_check_line {
        md.push_str(&format!(
            "- `codeyam-editor editor coverage-check`: `{line}`\n"
        ));
    } else {
        md.push_str("- `codeyam-editor editor coverage-check`: pending external run\n");
    }
    md.push_str(&format!(
        "- Unloosened global floor: `{GLOBAL_MIN_LINE_PERCENT:.2}%` (`coverageThresholds.global.minLinePercent = 90` in `.codeyam/editor.json`).\n"
    ));
    md.push_str(&format!(
        "- Cross-referenced crate summary report: `{COVERAGE_REPORT_PATH}`.\n\n"
    ));
}

fn crate_label(file: &FileCoverage) -> String {
    crate_name_for_path(&file.path).unwrap_or_else(|| "unknown".to_string())
}

fn push_top_uncovered_section(md: &mut String, cov: &WorkspaceCoverage) {
    md.push_str("## Top 15 Uncovered Files\n\n");
    md.push_str("| Rank | Crate | File | Hit | Total | Uncovered | Line % |\n");
    md.push_str("|---:|---|---|---:|---:|---:|---:|\n");
    for (idx, file) in cov.top_uncovered_files(15).into_iter().enumerate() {
        md.push_str(&format!(
            "| {} | `{}` | `{}` | {} | {} | {} | {:.2}% |\n",
            idx + 1,
            crate_label(file),
            file.path,
            file.hit_lines,
            file.total_lines,
            file.uncovered_lines(),
            file.line_percent()
        ));
    }
    md.push('\n');
}

fn push_all_files_section(md: &mut String, cov: &WorkspaceCoverage) {
    md.push_str("## All Instrumented Files\n\n");
    md.push_str(
        "Every instrumented workspace source file sorted by uncovered lines descending, breaking ties alphabetically by path.\n\n",
    );
    md.push_str("| Crate | File | Hit | Total | Uncovered | Line % |\n");
    md.push_str("|---|---|---:|---:|---:|---:|\n");
    for file in cov.files_by_uncovered_desc() {
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} | {} | {:.2}% |\n",
            crate_label(file),
            file.path,
            file.hit_lines,
            file.total_lines,
            file.uncovered_lines(),
            file.line_percent()
        ));
    }
}

/// Renders the full per-file line coverage ledger matching
/// `repo_rules::per_file_coverage_proof::verify_per_file_coverage_report`.
pub(crate) fn format_per_file_markdown_report(
    cov: &WorkspaceCoverage,
    coverage_check_line: Option<&str>,
) -> String {
    let mut md = String::new();
    md.push_str("# Round 6 Per-File Line Coverage Report\n\n");
    md.push_str(
        "Measured across the full Rust workspace using native LLVM source-based coverage (`rustc -C instrument-coverage` + `llvm-profdata` + `llvm-cov export --format=lcov`) with `.codeyam/editor.json` `coverageExcludePaths` (`**/tests/**`, `**/examples/**`, `**/benches/**`) and the unloosened `90.0%` global floor.\n\n",
    );
    push_summary_section(&mut md, cov, coverage_check_line);
    push_top_uncovered_section(&mut md, cov);
    push_all_files_section(&mut md, cov);
    md
}

/// Formats the top-`limit` uncovered files as plain text lines suitable for
/// terminal inspection or commit-body recording.
pub(crate) fn format_top_uncovered_lines(cov: &WorkspaceCoverage, limit: usize) -> String {
    let mut out = String::new();
    for (idx, file) in cov.top_uncovered_files(limit).into_iter().enumerate() {
        out.push_str(&format!(
            "{:>2}. {} — {}/{} lines ({} uncovered, {:.2}%)\n",
            idx + 1,
            file.path,
            file.hit_lines,
            file.total_lines,
            file.uncovered_lines(),
            file.line_percent()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::coverage_report::format_markdown_report;
    use repo_rules::lcov::{line_percent, CrateCoverage};
    use repo_rules::per_file_coverage_proof::verify_per_file_coverage_report;
    use repo_rules::round6_coverage_proof::{BASELINE_8CE14C69_CRATES, ROUND6_TARGET_FILES};

    fn sample_workspace_for_per_file() -> WorkspaceCoverage {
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
        files.push(FileCoverage {
            path: "repo-rules/src/lcov.rs".to_string(),
            hit_lines: 200,
            total_lines: 200,
        });

        let mut crate_map: BTreeMap<String, CrateCoverage> = BTreeMap::new();
        for f in &files {
            let cname = crate_name_for_path(&f.path).unwrap();
            let entry = crate_map.entry(cname.clone()).or_insert(CrateCoverage {
                crate_name: cname,
                files: 0,
                hit_lines: 0,
                total_lines: 0,
            });
            entry.files += 1;
            entry.hit_lines += f.hit_lines;
            entry.total_lines += f.total_lines;
        }
        for &(cname, _, _) in BASELINE_8CE14C69_CRATES {
            if !crate_map.contains_key(cname) {
                let fpath = if cname == "xtask" {
                    "xtask/src/main.rs".to_string()
                } else {
                    format!("crates/{cname}/src/lib.rs")
                };
                files.push(FileCoverage {
                    path: fpath,
                    hit_lines: 100,
                    total_lines: 100,
                });
                crate_map.insert(
                    cname.to_string(),
                    CrateCoverage {
                        crate_name: cname.to_string(),
                        files: 1,
                        hit_lines: 100,
                        total_lines: 100,
                    },
                );
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let hit_lines: usize = files.iter().map(|f| f.hit_lines).sum();
        let total_lines: usize = files.iter().map(|f| f.total_lines).sum();
        WorkspaceCoverage {
            crates: crate_map.into_values().collect(),
            files,
            hit_lines,
            total_lines,
        }
    }

    /// `format_per_file_markdown_report` produces a ledger that round-trips
    /// cleanly alongside `format_markdown_report` through the strict
    /// `verify_per_file_coverage_report` proof verifier, and rejects pending runs.
    #[test]
    fn format_per_file_markdown_report_round_trips_through_verifier() {
        let cov = sample_workspace_for_per_file();
        let cc_hit = cov.hit_lines + 40;
        let cc_total = cov.total_lines + 45;
        let cc_pct = line_percent(cc_hit, cc_total);
        let verdict = format!(
            "coverage-check: PASS — {cc_pct:.1}% global across 1 runners ({cc_total} lines)"
        );
        let summary_md = format_markdown_report(
            &cov,
            Some(&verdict),
            Some((cc_hit, cc_total)),
            Some("14/14 integration tests passed"),
        );
        let per_file_md = format_per_file_markdown_report(&cov, Some(&verdict));

        let parsed =
            verify_per_file_coverage_report(&per_file_md, &summary_md, GLOBAL_MIN_LINE_PERCENT)
                .expect("emitted per-file report must pass strict verifier");
        assert_eq!(parsed.summary_files, cov.files.len());
        assert_eq!(parsed.summary_hit, cov.hit_lines);
        assert_eq!(parsed.summary_total, cov.total_lines);
        assert_eq!(parsed.top_uncovered.len(), ROUND6_TARGET_FILES.len());

        let pending = format_per_file_markdown_report(&cov, None);
        assert!(pending.contains("pending external run"));
        assert!(
            verify_per_file_coverage_report(&pending, &summary_md, GLOBAL_MIN_LINE_PERCENT)
                .is_err()
        );
    }

    /// `format_top_uncovered_lines` ranks uncovered files descending, respects
    /// the requested limit, and emits an empty string when all files are 100%.
    #[test]
    fn format_top_uncovered_lines_ranks_truncates_and_handles_full_coverage() {
        let cov = sample_workspace_for_per_file();
        let top3 = format_top_uncovered_lines(&cov, 3);
        let lines: Vec<&str> = top3.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("1. crates/simbiguity-circuits-view-wasm/src/puzzle.rs"));
        assert!(lines[0].contains("12 uncovered"));
        assert!(lines[1].contains("2. crates/simbiguity-circuits-view/src/board_layout.rs"));
        assert!(lines[2].contains("3. crates/simbiguity-circuits-view-wasm/src/sandbox.rs"));

        let full = WorkspaceCoverage {
            crates: vec![CrateCoverage {
                crate_name: "repo-rules".to_string(),
                files: 1,
                hit_lines: 50,
                total_lines: 50,
            }],
            files: vec![FileCoverage {
                path: "repo-rules/src/lcov.rs".to_string(),
                hit_lines: 50,
                total_lines: 50,
            }],
            hit_lines: 50,
            total_lines: 50,
        };
        assert_eq!(format_top_uncovered_lines(&full, 15), "");
    }
}
