//! CLI argument parsing for `cargo run -p xtask -- coverage`.

use std::path::{Path, PathBuf};

use repo_rules::round6_coverage_proof::GLOBAL_MIN_LINE_PERCENT;

const DEFAULT_LCOV_PATH: &str = "target/llvm-cov/lcov.info";

/// Parsed CLI options for `cargo run -p xtask -- coverage`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CoverageArgs {
    pub(crate) measure: bool,
    pub(crate) export_only: bool,
    pub(crate) ignore_run_fail: bool,
    pub(crate) refresh_pkgs: Vec<String>,
    pub(crate) lcov_path: PathBuf,
    pub(crate) out_path: Option<PathBuf>,
    pub(crate) per_file_out: Option<PathBuf>,
    pub(crate) min_percent: f64,
    pub(crate) check: bool,
    pub(crate) coverage_check_line: Option<String>,
    pub(crate) coverage_check_counts: Option<(usize, usize)>,
    pub(crate) wasm_summary: Option<String>,
}

/// Parses CLI arguments for `xtask coverage`.
pub(crate) fn parse_args(root: &Path, args: &[String]) -> Result<CoverageArgs, String> {
    let mut cfg = CoverageArgs {
        measure: false,
        export_only: false,
        ignore_run_fail: false,
        refresh_pkgs: Vec::new(),
        lcov_path: root.join(DEFAULT_LCOV_PATH),
        out_path: None,
        per_file_out: None,
        min_percent: GLOBAL_MIN_LINE_PERCENT,
        check: false,
        coverage_check_line: None,
        coverage_check_counts: None,
        wasm_summary: None,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--measure" => cfg.measure = true,
            "--export-only" => cfg.export_only = true,
            "--ignore-run-fail" => cfg.ignore_run_fail = true,
            "--refresh-pkg" => {
                i += 1;
                let pkg = args.get(i).ok_or("--refresh-pkg needs a package name")?;
                cfg.refresh_pkgs.push(pkg.clone());
            }
            "--check" => cfg.check = true,
            "--lcov" => {
                i += 1;
                let p = args.get(i).ok_or("--lcov needs a path")?;
                cfg.lcov_path = resolve_path(root, p);
            }
            "--out" => {
                i += 1;
                let p = args.get(i).ok_or("--out needs a path")?;
                cfg.out_path = Some(resolve_path(root, p));
            }
            "--per-file-out" => {
                i += 1;
                let p = args.get(i).ok_or("--per-file-out needs a path")?;
                cfg.per_file_out = Some(resolve_path(root, p));
            }
            "--min-percent" => {
                i += 1;
                let raw = args.get(i).ok_or("--min-percent needs a number")?;
                cfg.min_percent = parse_min_percent(raw)?;
            }
            "--coverage-check-line" => {
                i += 1;
                let s = args.get(i).ok_or("--coverage-check-line needs a string")?;
                cfg.coverage_check_line = Some(s.clone());
            }
            "--coverage-check-counts" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or("--coverage-check-counts needs <hit>/<total>")?;
                cfg.coverage_check_counts = Some(parse_hit_total(raw)?);
            }
            "--wasm-summary" => {
                i += 1;
                let s = args.get(i).ok_or("--wasm-summary needs a string")?;
                cfg.wasm_summary = Some(s.clone());
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    Ok(cfg)
}

fn parse_min_percent(raw: &str) -> Result<f64, String> {
    let val: f64 = raw
        .parse()
        .map_err(|e| format!("invalid --min-percent '{raw}': {e}"))?;
    if !val.is_finite() || !(0.0..=100.0).contains(&val) {
        return Err(format!("--min-percent out of [0, 100]: {val}"));
    }
    Ok(val)
}

fn parse_hit_total(raw: &str) -> Result<(usize, usize), String> {
    let (h, t) = raw
        .split_once('/')
        .ok_or_else(|| format!("--coverage-check-counts must be <hit>/<total>, got '{raw}'"))?;
    let hit: usize = h
        .trim()
        .parse()
        .map_err(|e| format!("invalid hit count in '{raw}': {e}"))?;
    let total: usize = t
        .trim()
        .parse()
        .map_err(|e| format!("invalid total count in '{raw}': {e}"))?;
    if total == 0 || hit > total {
        return Err(format!(
            "invalid --coverage-check-counts '{raw}': hit={hit}, total={total}"
        ));
    }
    Ok((hit, total))
}

fn resolve_path(root: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_args` applies default paths and the 90.0% floor when no flags
    /// are passed, and resolves relative vs. absolute paths cleanly including
    /// `--per-file-out`.
    #[test]
    fn parse_args_defaults_and_all_flags() {
        let root = Path::new("/repo");
        let defaults = parse_args(root, &[]).expect("default args");
        assert!(!defaults.measure);
        assert!(!defaults.export_only);
        assert!(!defaults.ignore_run_fail);
        assert!(defaults.refresh_pkgs.is_empty());
        assert!(!defaults.check);
        assert_eq!(
            defaults.lcov_path,
            PathBuf::from("/repo/target/llvm-cov/lcov.info")
        );
        assert_eq!(defaults.out_path, None);
        assert_eq!(defaults.per_file_out, None);
        assert!((defaults.min_percent - 90.0).abs() < 1e-12);
        assert_eq!(defaults.coverage_check_line, None);
        assert_eq!(defaults.coverage_check_counts, None);
        assert_eq!(defaults.wasm_summary, None);

        let args: Vec<String> = [
            "--measure",
            "--export-only",
            "--ignore-run-fail",
            "--refresh-pkg",
            "repo-rules",
            "--refresh-pkg",
            "xtask",
            "--check",
            "--lcov",
            "/abs/lcov.info",
            "--out",
            "docs/coverage-report.md",
            "--per-file-out",
            "docs/coverage-per-file.md",
            "--min-percent",
            "92.5",
            "--coverage-check-line",
            "coverage-check: PASS — 92.5% global across 1 runners (1000 lines)",
            "--coverage-check-counts",
            "925/1000",
            "--wasm-summary",
            "12/12 passed",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let parsed = parse_args(root, &args).expect("all flags");
        assert!(parsed.measure);
        assert!(parsed.export_only);
        assert!(parsed.ignore_run_fail);
        assert_eq!(parsed.refresh_pkgs, vec!["repo-rules", "xtask"]);
        assert!(parsed.check);
        assert_eq!(parsed.lcov_path, PathBuf::from("/abs/lcov.info"));
        assert_eq!(
            parsed.out_path,
            Some(PathBuf::from("/repo/docs/coverage-report.md"))
        );
        assert_eq!(
            parsed.per_file_out,
            Some(PathBuf::from("/repo/docs/coverage-per-file.md"))
        );
        assert!((parsed.min_percent - 92.5).abs() < 1e-12);
        assert_eq!(
            parsed.coverage_check_line.as_deref(),
            Some("coverage-check: PASS — 92.5% global across 1 runners (1000 lines)")
        );
        assert_eq!(parsed.coverage_check_counts, Some((925, 1000)));
        assert_eq!(parsed.wasm_summary.as_deref(), Some("12/12 passed"));
    }

    /// `parse_args` rejects missing flag arguments, out-of-range or invalid
    /// `--min-percent` values, malformed `--coverage-check-counts`, and unknown
    /// options with descriptive errors.
    #[test]
    fn parse_args_rejects_invalid_inputs() {
        let root = Path::new("/repo");
        for bad in [
            vec!["--lcov"],
            vec!["--out"],
            vec!["--per-file-out"],
            vec!["--min-percent"],
            vec!["--min-percent", "abc"],
            vec!["--min-percent", "101.0"],
            vec!["--min-percent", "-1.0"],
            vec!["--min-percent", "NaN"],
            vec!["--refresh-pkg"],
            vec!["--coverage-check-line"],
            vec!["--coverage-check-counts"],
            vec!["--coverage-check-counts", "not-a-ratio"],
            vec!["--coverage-check-counts", "10/5"],
            vec!["--coverage-check-counts", "0/0"],
            vec!["--wasm-summary"],
            vec!["--bogus"],
        ] {
            let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
            assert!(
                parse_args(root, &owned).is_err(),
                "expected error for {owned:?}"
            );
        }
    }
}
