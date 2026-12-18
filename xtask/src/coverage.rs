//! Workspace line-coverage collection and Markdown report generation.
//!
//! Supports two modes:
//! - `--measure`: collects native LLVM source-based coverage across the whole
//!   Rust workspace using `rustc -C instrument-coverage`, `llvm-profdata`, and
//!   `llvm-cov export --format=lcov` from the installed `llvm-tools` rustup
//!   component (writing `target/llvm-cov/lcov.info` without requiring the
//!   external `cargo-llvm-cov` binary).
//! - Report/check mode (default, or immediately after `--measure`): parses
//!   `target/llvm-cov/lcov.info` through `repo_rules::lcov::parse_lcov`, prints
//!   per-crate and overall coverage figures, optionally writes a Markdown
//!   report (`--out <path>`), and enforces the unloosened `90.0%` global floor
//!   (`--check`).

use std::fs;
use std::path::Path;

use repo_rules::lcov::{parse_lcov, WorkspaceCoverage};

use crate::coverage_args::{parse_args, CoverageArgs};
use crate::coverage_collect::collect_workspace_lcov;
use crate::coverage_per_file::{format_per_file_markdown_report, format_top_uncovered_lines};
use crate::coverage_report::format_markdown_report;

fn write_text_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("writing {}: {e}", path.display()))
}

fn write_summary_report(
    out_path: &Path,
    cov: &WorkspaceCoverage,
    cfg: &CoverageArgs,
) -> Result<(), String> {
    let report = format_markdown_report(
        cov,
        cfg.coverage_check_line.as_deref(),
        cfg.coverage_check_counts,
        cfg.wasm_summary.as_deref(),
    );
    write_text_file(out_path, &report)?;
    eprintln!(
        "coverage: wrote {} ({}/{} lines, {:.2}% across {} crates)",
        out_path.display(),
        cov.hit_lines,
        cov.total_lines,
        cov.line_percent(),
        cov.crates.len()
    );
    Ok(())
}

fn write_per_file_report(
    per_file_out: &Path,
    cov: &WorkspaceCoverage,
    cfg: &CoverageArgs,
) -> Result<(), String> {
    let report = format_per_file_markdown_report(cov, cfg.coverage_check_line.as_deref());
    write_text_file(per_file_out, &report)?;
    eprintln!(
        "coverage: wrote {} ({} files, {}/{} lines, {:.2}%)",
        per_file_out.display(),
        cov.files.len(),
        cov.hit_lines,
        cov.total_lines,
        cov.line_percent()
    );
    print!("{}", format_top_uncovered_lines(cov, 15));
    Ok(())
}

/// Entry point for `cargo run -p xtask -- coverage`.
pub(crate) fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let cfg = parse_args(root, args)?;
    if cfg.measure || cfg.export_only || !cfg.refresh_pkgs.is_empty() {
        collect_workspace_lcov(
            root,
            &cfg.lcov_path,
            cfg.export_only,
            &cfg.refresh_pkgs,
            cfg.ignore_run_fail,
        )?;
    }
    let lcov_text = fs::read_to_string(&cfg.lcov_path)
        .map_err(|e| format!("reading {}: {e}", cfg.lcov_path.display()))?;
    let cov = parse_lcov(&lcov_text, &root.to_string_lossy())?;
    let pct = cov.line_percent();

    if let Some(ref out_path) = cfg.out_path {
        write_summary_report(out_path, &cov, &cfg)?;
    }

    if let Some(ref per_file_out) = cfg.per_file_out {
        write_per_file_report(per_file_out, &cov, &cfg)?;
    }

    if cfg.out_path.is_none() && cfg.per_file_out.is_none() {
        println!(
            "workspace coverage: {}/{} lines ({pct:.2}%) across {} crates, {} files",
            cov.hit_lines,
            cov.total_lines,
            cov.crates.len(),
            cov.files.len()
        );
    }

    if cfg.check && pct < cfg.min_percent {
        return Err(format!(
            "workspace line coverage {pct:.2}% is below required {:.2}%",
            cfg.min_percent
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `run` reads an LCOV tracefile, writes formatted summary and per-file
    /// Markdown reports (`--out` and `--per-file-out`), enforces `--check`
    /// against `--min-percent`, and errors cleanly on shortfall or missing input.
    #[test]
    fn run_generates_report_and_enforces_check_threshold() {
        let dir = std::env::temp_dir().join(format!("xtask-cov-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let lcov_path = dir.join("lcov.info");
        let out_path = dir.join("out/report.md");
        let per_file_path = dir.join("out/per-file.md");
        let lcov = format!(
            "SF:{0}/crates/simbiguity-math/src/lib.rs\nDA:1,1\nDA:2,1\nDA:3,1\nDA:4,0\nend_of_record\n\
             SF:{0}/repo-rules/src/lcov.rs\nDA:1,1\nDA:2,1\nend_of_record\n",
            dir.display()
        );
        fs::write(&lcov_path, lcov).unwrap();

        let pass_args: Vec<String> = [
            "--lcov",
            &lcov_path.to_string_lossy(),
            "--out",
            &out_path.to_string_lossy(),
            "--per-file-out",
            &per_file_path.to_string_lossy(),
            "--coverage-check-line",
            "coverage-check: PASS — 83.3% global across 1 runners (6 lines)",
            "--min-percent",
            "80.0",
            "--check",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        run(&dir, &pass_args).expect("83.33% meets 80% floor");
        let rendered = fs::read_to_string(&out_path).unwrap();
        assert!(rendered.contains("| After (workspace source-only re-measurement, excluding `tests`/`examples`/`benches`) | 5 | 6 | 83.33% |"));
        let per_file = fs::read_to_string(&per_file_path).unwrap();
        assert!(per_file.contains("# Round 6 Per-File Line Coverage Report"));
        assert!(per_file.contains(
            "| 1 | `simbiguity-math` | `crates/simbiguity-math/src/lib.rs` | 3 | 4 | 1 | 75.00% |"
        ));
        assert!(
            per_file.contains("| `repo-rules` | `repo-rules/src/lcov.rs` | 2 | 2 | 0 | 100.00% |")
        );

        let summary_only: Vec<String> = ["--lcov", &lcov_path.to_string_lossy()]
            .into_iter()
            .map(str::to_string)
            .collect();
        run(&dir, &summary_only).expect("stdout summary succeeds without --out");

        let fail_args: Vec<String> = [
            "--lcov",
            &lcov_path.to_string_lossy(),
            "--min-percent",
            "90.0",
            "--check",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let err = run(&dir, &fail_args).unwrap_err();
        assert!(err.contains("83.33% is below required 90.00%"));

        let missing_args: Vec<String> = ["--lcov", "does-not-exist.info"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert!(run(&dir, &missing_args).unwrap_err().contains("reading"));

        let _ = fs::remove_dir_all(&dir);
    }
}
