//! Markdown parser for `docs/coverage-report.md`.
//!
//! Extracted from `round6_coverage_proof` so report parsing and strict
//! arithmetic/threshold verification live in separate single-concern modules.

use crate::lcov::{CrateCoverage, FileCoverage};

/// Parsed per-crate row carrying optional `8ce14c69` baseline counts alongside
/// current measured counts and reported percentages.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCrateRow {
    /// Optional `(hit_lines, total_lines, reported_pct)` from the `8ce14c69`
    /// baseline (`None` for crates added after `8ce14c69`).
    pub before: Option<(usize, usize, f64)>,
    /// Current measured line counts for the crate.
    pub after: CrateCoverage,
    /// Current reported line coverage percentage.
    pub after_pct: f64,
    /// Optional reported percentage-point delta (`after_pct - before_pct`).
    pub delta_pp: Option<f64>,
}

/// Parsed contents of `docs/coverage-report.md`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCoverageReport {
    /// Before-baseline global line coverage from Round 5 (`44081cb`).
    pub before_round5_pct: f64,
    /// Before-baseline global line coverage from the Round 6 reproduction test.
    pub before_repro_pct: f64,
    /// Earliest git-preserved per-crate baseline (`8ce14c69`) hit lines.
    pub before_baseline_hit: usize,
    /// Earliest git-preserved per-crate baseline (`8ce14c69`) total lines.
    pub before_baseline_total: usize,
    /// Earliest git-preserved per-crate baseline (`8ce14c69`) percentage.
    pub before_baseline_pct: f64,
    /// Overall executed instrumented lines recorded in the After (source-only) row.
    pub overall_hit: usize,
    /// Overall instrumented lines recorded in the After (source-only) row.
    pub overall_total: usize,
    /// Overall line coverage percentage recorded in the After (source-only) row.
    pub overall_pct: f64,
    /// Overall hit lines reported by `codeyam-editor editor coverage-check`.
    pub coverage_check_hit: usize,
    /// Overall total lines reported by `codeyam-editor editor coverage-check`.
    pub coverage_check_total: usize,
    /// Overall percentage reported by `codeyam-editor editor coverage-check`.
    pub coverage_check_pct: f64,
    /// Per-crate breakdown rows parsed from `## Per-Crate Line Coverage`.
    pub crates: Vec<ParsedCrateRow>,
    /// Target-file breakdown rows parsed from `## Round 6 Target Files`.
    pub target_files: Vec<(FileCoverage, f64)>,
    /// Whether the recorded `codeyam-editor editor coverage-check` verdict passed.
    pub coverage_check_passed: bool,
    /// Parsed percentage from the verbatim `coverage-check: PASS — X.Y% ...` line.
    pub verdict_pct: Option<f64>,
    /// Parsed line count from the verbatim `coverage-check: PASS — ... (N lines)` line.
    pub verdict_lines: Option<usize>,
    /// Whether the report includes the `## Ledger and Acceptance Rules` section
    /// naming the Round 6 deferred deliverable and scope reconciliation.
    pub has_ledger_section: bool,
}

fn parse_percent_cell(cell: &str, label: &str) -> Result<f64, String> {
    let trimmed = cell
        .trim()
        .strip_suffix('%')
        .ok_or_else(|| format!("missing '%' suffix for {label}: '{cell}'"))?;
    let val: f64 = trimmed
        .trim()
        .parse()
        .map_err(|e| format!("invalid percentage '{cell}' for {label}: {e}"))?;
    if !val.is_finite() || !(0.0..=100.0).contains(&val) {
        return Err(format!("percentage out of [0, 100] for {label}: {val}"));
    }
    Ok(val)
}

fn parse_usize_cell(cell: &str, label: &str) -> Result<usize, String> {
    let cleaned: String = cell.trim().chars().filter(|&c| c != ',').collect();
    cleaned
        .parse::<usize>()
        .map_err(|e| format!("invalid integer '{cell}' for {label}: {e}"))
}

fn strip_backticks(cell: &str) -> Option<&str> {
    cell.trim().strip_prefix('`')?.strip_suffix('`')
}

fn check_uncovered_count(
    kind: &str,
    name: &str,
    hit_lines: usize,
    total_lines: usize,
    uncovered: usize,
) -> Result<(), String> {
    if hit_lines > total_lines || total_lines - hit_lines != uncovered {
        return Err(format!(
            "inconsistent uncovered count for {kind} '{name}': hit={hit_lines}, total={total_lines}, uncovered={uncovered}"
        ));
    }
    Ok(())
}

fn parse_signed_pp_cell(cell: &str, label: &str) -> Result<f64, String> {
    let trimmed = cell
        .trim()
        .strip_suffix(" pp")
        .ok_or_else(|| format!("missing ' pp' suffix for {label}: '{cell}'"))?;
    let val: f64 = trimmed
        .trim()
        .parse()
        .map_err(|e| format!("invalid delta '{cell}' for {label}: {e}"))?;
    if !val.is_finite() {
        return Err(format!("non-finite delta for {label}: {val}"));
    }
    Ok(val)
}

fn parse_ratio_cell(cell: &str, label: &str) -> Result<(usize, usize), String> {
    let (h, t) = cell
        .trim()
        .split_once('/')
        .ok_or_else(|| format!("missing '/' in ratio cell for {label}: '{cell}'"))?;
    let hit = parse_usize_cell(h, label)?;
    let total = parse_usize_cell(t, label)?;
    if hit > total {
        return Err(format!(
            "hit exceeds total in ratio cell for {label}: {hit}/{total}"
        ));
    }
    Ok((hit, total))
}

fn parse_coverage_check_verdict(line: &str) -> Result<(f64, usize), String> {
    let after_pass = line
        .split("coverage-check: PASS")
        .nth(1)
        .ok_or_else(|| format!("missing 'coverage-check: PASS' in '{line}'"))?;
    let pct_token = after_pass
        .split_whitespace()
        .find(|tok| tok.ends_with('%'))
        .ok_or_else(|| format!("missing percentage in coverage-check line '{line}'"))?;
    let pct = parse_percent_cell(pct_token.trim_matches(|c| c == '(' || c == '`'), "verdict")?;
    let lines_part = after_pass
        .split('(')
        .nth(1)
        .and_then(|s| s.split(" lines)").next())
        .ok_or_else(|| format!("missing '(N lines)' in coverage-check line '{line}'"))?;
    let lines = parse_usize_cell(lines_part, "verdict lines")?;
    Ok((pct, lines))
}

fn parse_crate_row(line: &str, cols: &[&str]) -> Result<Option<ParsedCrateRow>, String> {
    let Some(crate_name) = strip_backticks(cols[1]) else {
        return Ok(None);
    };
    if cols.len() < 10 {
        return Err(format!("malformed crate row: {line}"));
    }
    let before = if cols[2].starts_with('—') {
        None
    } else {
        let (bh, bt) = parse_ratio_cell(cols[2], crate_name)?;
        let bp = parse_percent_cell(cols[3], crate_name)?;
        Some((bh, bt, bp))
    };
    let files = parse_usize_cell(cols[4], crate_name)?;
    let hit_lines = parse_usize_cell(cols[5], crate_name)?;
    let total_lines = parse_usize_cell(cols[6], crate_name)?;
    let uncovered = parse_usize_cell(cols[7], crate_name)?;
    let after_pct = parse_percent_cell(cols[8], crate_name)?;
    let delta_pp = if cols[9].starts_with('—') {
        None
    } else {
        Some(parse_signed_pp_cell(cols[9], crate_name)?)
    };
    check_uncovered_count("crate", crate_name, hit_lines, total_lines, uncovered)?;
    Ok(Some(ParsedCrateRow {
        before,
        after: CrateCoverage {
            crate_name: crate_name.to_string(),
            files,
            hit_lines,
            total_lines,
        },
        after_pct,
        delta_pp,
    }))
}

fn parse_target_file_row(line: &str, cols: &[&str]) -> Result<Option<(FileCoverage, f64)>, String> {
    let Some(path) = strip_backticks(cols[1]) else {
        return Ok(None);
    };
    if cols.len() < 6 {
        return Err(format!("malformed target file row: {line}"));
    }
    let hit_lines = parse_usize_cell(cols[2], path)?;
    let total_lines = parse_usize_cell(cols[3], path)?;
    let uncovered = parse_usize_cell(cols[4], path)?;
    let pct = parse_percent_cell(cols[5], path)?;
    check_uncovered_count("file", path, hit_lines, total_lines, uncovered)?;
    Ok(Some((
        FileCoverage {
            path: path.to_string(),
            hit_lines,
            total_lines,
        },
        pct,
    )))
}

/// Parses the Markdown sections and tables of `docs/coverage-report.md`.
pub fn parse_coverage_report(report: &str) -> Result<ParsedCoverageReport, String> {
    let mut section = "";
    let mut before_round5_pct: Option<f64> = None;
    let mut before_repro_pct: Option<f64> = None;
    let mut before_baseline: Option<(usize, usize, f64)> = None;
    let mut overall: Option<(usize, usize, f64)> = None;
    let mut cov_check: Option<(usize, usize, f64)> = None;
    let mut crates = Vec::new();
    let mut target_files = Vec::new();
    let mut coverage_check_passed = false;
    let mut verdict_pct = None;
    let mut verdict_lines = None;
    let mut has_ledger_section = false;

    for raw in report.lines() {
        let line = raw.trim();
        if let Some(heading) = line.strip_prefix("## ") {
            section = heading.trim();
            if section == "Ledger and Acceptance Rules" {
                has_ledger_section = true;
            }
            continue;
        }
        if section == "Verification" && line.contains("coverage-check: PASS") {
            coverage_check_passed = true;
            let (vp, vl) = parse_coverage_check_verdict(line)?;
            verdict_pct = Some(vp);
            verdict_lines = Some(vl);
        }
        if !line.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.len() < 4 || cols[1].starts_with("---") {
            continue;
        }

        match section {
            "Overall Before vs. After" if cols.len() >= 6 => {
                if cols[1].contains("Round 5") && cols[1].contains("44081cb") {
                    before_round5_pct = Some(parse_percent_cell(cols[4], "Round 5 baseline")?);
                } else if cols[1].contains("Round 6 reproduction") {
                    before_repro_pct = Some(parse_percent_cell(cols[4], "Round 6 repro baseline")?);
                } else if cols[1].contains("8ce14c69") {
                    before_baseline = Some((
                        parse_usize_cell(cols[2], "8ce14c69 baseline hit")?,
                        parse_usize_cell(cols[3], "8ce14c69 baseline total")?,
                        parse_percent_cell(cols[4], "8ce14c69 baseline percent")?,
                    ));
                } else if cols[1].starts_with("After (workspace") {
                    overall = Some((
                        parse_usize_cell(cols[2], "overall hit")?,
                        parse_usize_cell(cols[3], "overall total")?,
                        parse_percent_cell(cols[4], "overall percent")?,
                    ));
                } else if cols[1].starts_with("After (`codeyam-editor") {
                    cov_check = Some((
                        parse_usize_cell(cols[2], "coverage-check hit")?,
                        parse_usize_cell(cols[3], "coverage-check total")?,
                        parse_percent_cell(cols[4], "coverage-check percent")?,
                    ));
                }
            }
            "Per-Crate Line Coverage" => {
                if let Some(row) = parse_crate_row(line, &cols)? {
                    crates.push(row);
                }
            }
            "Round 6 Target Files" => {
                if let Some(row) = parse_target_file_row(line, &cols)? {
                    target_files.push(row);
                }
            }
            _ => {}
        }
    }

    let (before_baseline_hit, before_baseline_total, before_baseline_pct) =
        before_baseline.ok_or_else(|| "missing 8ce14c69 baseline row".to_string())?;
    let (overall_hit, overall_total, overall_pct) =
        overall.ok_or_else(|| "missing After (workspace) overall row".to_string())?;
    let (coverage_check_hit, coverage_check_total, coverage_check_pct) =
        cov_check.ok_or_else(|| "missing After (coverage-check) row".to_string())?;

    Ok(ParsedCoverageReport {
        before_round5_pct: before_round5_pct
            .ok_or_else(|| "missing Round 5 (44081cb) baseline row".to_string())?,
        before_repro_pct: before_repro_pct
            .ok_or_else(|| "missing Round 6 reproduction baseline row".to_string())?,
        before_baseline_hit,
        before_baseline_total,
        before_baseline_pct,
        overall_hit,
        overall_total,
        overall_pct,
        coverage_check_hit,
        coverage_check_total,
        coverage_check_pct,
        crates,
        target_files,
        coverage_check_passed,
        verdict_pct,
        verdict_lines,
        has_ledger_section,
    })
}
