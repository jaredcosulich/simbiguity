//! Zero-dependency LCOV parser and workspace crate/file aggregator.
//!
//! Parses standard `SF:` / `DA:` / `end_of_record` tracefiles emitted by
//! `llvm-cov export --format=lcov` (or `cargo llvm-cov --lcov`), normalizes
//! paths relative to the workspace root, applies the same `**/tests/**`,
//! `**/examples/**`, and `**/benches/**` exclusions as `.codeyam/editor.json`,
//! and computes exact line-hit totals per file, per crate, and overall.

use std::collections::BTreeMap;

/// Line coverage counts for a single normalized workspace source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCoverage {
    /// Forward-slash path relative to the repository root.
    pub path: String,
    /// Number of instrumented lines executed at least once.
    pub hit_lines: usize,
    /// Total number of instrumented lines in the file.
    pub total_lines: usize,
}

impl FileCoverage {
    /// Number of instrumented lines with zero recorded executions.
    pub fn uncovered_lines(&self) -> usize {
        self.total_lines.saturating_sub(self.hit_lines)
    }

    /// Line coverage percentage in `[0.0, 100.0]`, returning `100.0` when
    /// `total_lines == 0`.
    pub fn line_percent(&self) -> f64 {
        line_percent(self.hit_lines, self.total_lines)
    }
}

/// Aggregated line coverage counts for one workspace crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrateCoverage {
    /// Workspace crate name (`simbiguity-circuits`, `repo-rules`, `xtask`, …).
    pub crate_name: String,
    /// Number of instrumented files aggregated into this crate.
    pub files: usize,
    /// Total executed instrumented lines across the crate's files.
    pub hit_lines: usize,
    /// Total instrumented lines across the crate's files.
    pub total_lines: usize,
}

impl CrateCoverage {
    /// Number of instrumented lines with zero recorded executions.
    pub fn uncovered_lines(&self) -> usize {
        self.total_lines.saturating_sub(self.hit_lines)
    }

    /// Line coverage percentage in `[0.0, 100.0]`.
    pub fn line_percent(&self) -> f64 {
        line_percent(self.hit_lines, self.total_lines)
    }
}

/// Aggregated line coverage across every workspace crate and source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCoverage {
    /// Per-crate breakdown sorted alphabetically by crate name.
    pub crates: Vec<CrateCoverage>,
    /// Per-file breakdown sorted alphabetically by normalized path.
    pub files: Vec<FileCoverage>,
    /// Overall executed instrumented lines across all included workspace files.
    pub hit_lines: usize,
    /// Overall instrumented lines across all included workspace files.
    pub total_lines: usize,
}

impl WorkspaceCoverage {
    /// Overall uncovered instrumented lines across the workspace.
    pub fn uncovered_lines(&self) -> usize {
        self.total_lines.saturating_sub(self.hit_lines)
    }

    /// Overall line coverage percentage in `[0.0, 100.0]`.
    pub fn line_percent(&self) -> f64 {
        line_percent(self.hit_lines, self.total_lines)
    }

    /// Looks up a single normalized repo-relative file path.
    pub fn file(&self, rel_path: &str) -> Option<&FileCoverage> {
        self.files.iter().find(|f| f.path == rel_path)
    }

    /// Returns every instrumented file sorted by uncovered lines descending,
    /// breaking ties alphabetically by normalized path.
    pub fn files_by_uncovered_desc(&self) -> Vec<&FileCoverage> {
        let mut ranked: Vec<&FileCoverage> = self.files.iter().collect();
        ranked.sort_by(|a, b| {
            b.uncovered_lines()
                .cmp(&a.uncovered_lines())
                .then_with(|| a.path.cmp(&b.path))
        });
        ranked
    }

    /// Returns the `limit` files with the most uncovered lines, breaking ties
    /// alphabetically by normalized path.
    pub fn top_uncovered_files(&self, limit: usize) -> Vec<&FileCoverage> {
        self.files_by_uncovered_desc()
            .into_iter()
            .filter(|f| f.uncovered_lines() > 0)
            .take(limit)
            .collect()
    }
}

/// Computes `100.0 * hit / total`, returning `100.0` when `total == 0`.
pub fn line_percent(hit: usize, total: usize) -> f64 {
    if total == 0 {
        100.0
    } else {
        (hit as f64) * 100.0 / (total as f64)
    }
}

/// Returns `true` when `rel_path` matches the `coverageExcludePaths` globs in
/// `.codeyam/editor.json` (`**/tests/**`, `**/examples/**`, `**/benches/**`).
pub fn is_excluded_coverage_path(rel_path: &str) -> bool {
    rel_path
        .split('/')
        .any(|seg| matches!(seg, "tests" | "examples" | "benches"))
}

/// Normalizes an LCOV `SF:` path into a repo-relative forward-slash path inside
/// the Rust workspace (`crates/`, `xtask/`, `repo-rules/`), or returns `None`
/// for external/sysroot/target paths.
pub fn normalize_workspace_path(raw: &str, repo_root: &str) -> Option<String> {
    let slash_raw = raw.trim().replace('\\', "/");
    let slash_root = repo_root.trim().replace('\\', "/");
    let root_trimmed = slash_root.trim_end_matches('/');

    let stripped = if !root_trimmed.is_empty() && slash_raw.starts_with(root_trimmed) {
        let rest = &slash_raw[root_trimmed.len()..];
        rest.strip_prefix('/').unwrap_or(rest)
    } else {
        slash_raw.strip_prefix("./").unwrap_or(&slash_raw)
    };

    if stripped.starts_with("crates/")
        || stripped.starts_with("xtask/")
        || stripped.starts_with("repo-rules/")
    {
        Some(stripped.to_string())
    } else {
        None
    }
}

/// Extracts the workspace crate name for a normalized workspace path.
pub fn crate_name_for_path(rel_path: &str) -> Option<String> {
    if let Some(rest) = rel_path.strip_prefix("crates/") {
        let name = rest.split('/').next()?;
        if name.is_empty() {
            return None;
        }
        return Some(name.to_string());
    }
    if rel_path.starts_with("xtask/") {
        return Some("xtask".to_string());
    }
    if rel_path.starts_with("repo-rules/") {
        return Some("repo-rules".to_string());
    }
    None
}

fn parse_da_line(da: &str, line_num: usize, raw_line: &str) -> Result<(u32, u64), String> {
    let mut parts = da.split(',');
    let line_no: u32 = parts
        .next()
        .ok_or_else(|| format!("line {line_num}: missing DA line number"))?
        .trim()
        .parse()
        .map_err(|e| format!("line {line_num}: invalid DA line number in '{raw_line}': {e}"))?;
    let count_str = parts
        .next()
        .ok_or_else(|| format!("line {line_num}: missing DA hit count in '{raw_line}'"))?
        .trim();
    let hits: u64 = count_str
        .parse()
        .map_err(|e| format!("line {line_num}: invalid DA hit count in '{raw_line}': {e}"))?;
    Ok((line_no, hits))
}

fn aggregate_file_lines(
    file_lines: BTreeMap<String, BTreeMap<u32, u64>>,
) -> Result<WorkspaceCoverage, String> {
    if file_lines.is_empty() {
        return Err("LCOV report contained zero included workspace source files".to_string());
    }

    let mut files = Vec::with_capacity(file_lines.len());
    let mut crate_map: BTreeMap<String, CrateCoverage> = BTreeMap::new();
    let mut overall_hit = 0usize;
    let mut overall_total = 0usize;

    for (path, lines) in file_lines {
        let total_lines = lines.len();
        let hit_lines = lines.values().filter(|&&c| c > 0).count();
        overall_hit += hit_lines;
        overall_total += total_lines;

        if let Some(crate_name) = crate_name_for_path(&path) {
            let agg = crate_map
                .entry(crate_name.clone())
                .or_insert_with(|| CrateCoverage {
                    crate_name,
                    files: 0,
                    hit_lines: 0,
                    total_lines: 0,
                });
            agg.files += 1;
            agg.hit_lines += hit_lines;
            agg.total_lines += total_lines;
        }

        files.push(FileCoverage {
            path,
            hit_lines,
            total_lines,
        });
    }

    if overall_total == 0 {
        return Err("LCOV report contained zero instrumented workspace lines".to_string());
    }

    Ok(WorkspaceCoverage {
        crates: crate_map.into_values().collect(),
        files,
        hit_lines: overall_hit,
        total_lines: overall_total,
    })
}

/// Parses an LCOV tracefile, merging duplicate records per source file by
/// taking the maximum execution count on each instrumented line, applying the
/// workspace `coverageExcludePaths` filter, and aggregating per-crate and
/// overall totals.
pub fn parse_lcov(lcov: &str, repo_root: &str) -> Result<WorkspaceCoverage, String> {
    let mut file_lines: BTreeMap<String, BTreeMap<u32, u64>> = BTreeMap::new();
    let mut current_file: Option<String> = None;

    for (idx, raw) in lcov.lines().enumerate() {
        let line = raw.trim();
        if let Some(path) = line.strip_prefix("SF:") {
            current_file = normalize_workspace_path(path, repo_root)
                .filter(|rel| !is_excluded_coverage_path(rel));
        } else if line == "end_of_record" {
            current_file = None;
        } else if let Some(da) = line.strip_prefix("DA:") {
            let Some(ref rel) = current_file else {
                continue;
            };
            let (line_no, hits) = parse_da_line(da, idx + 1, line)?;
            let entry = file_lines
                .entry(rel.clone())
                .or_default()
                .entry(line_no)
                .or_insert(0);
            if hits > *entry {
                *entry = hits;
            }
        }
    }

    aggregate_file_lines(file_lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `line_percent` computes exact percentages and returns `100.0` when
    /// there are zero instrumented lines.
    #[test]
    fn line_percent_handles_zero_partial_and_full_coverage() {
        assert!((line_percent(0, 0) - 100.0).abs() < 1e-12);
        assert!((line_percent(0, 10) - 0.0).abs() < 1e-12);
        assert!((line_percent(9, 10) - 90.0).abs() < 1e-12);
        assert!((line_percent(42, 42) - 100.0).abs() < 1e-12);
    }

    /// `is_excluded_coverage_path` mirrors `.codeyam/editor.json`'s
    /// `coverageExcludePaths` globs without excluding normal source files whose
    /// filenames contain `test` or `bench`.
    #[test]
    fn is_excluded_coverage_path_matches_directory_segments_only() {
        assert!(is_excluded_coverage_path(
            "crates/simbiguity-core/tests/it.rs"
        ));
        assert!(is_excluded_coverage_path(
            "crates/simbiguity-math/examples/demo.rs"
        ));
        assert!(is_excluded_coverage_path(
            "crates/simbiguity-circuits/benches/mna.rs"
        ));
        assert!(is_excluded_coverage_path("xtask/tests/cli.rs"));
        assert!(!is_excluded_coverage_path(
            "crates/simbiguity-core/src/lib.rs"
        ));
        assert!(!is_excluded_coverage_path("xtask/src/bench_fixtures.rs"));
        assert!(!is_excluded_coverage_path(
            "repo-rules/src/test_descriptions.rs"
        ));
    }

    /// `normalize_workspace_path` strips the repo root (with or without
    /// trailing slash), normalizes backslashes, strips leading `./`, and
    /// discards external/sysroot/target paths.
    #[test]
    fn normalize_workspace_path_handles_roots_separators_and_externals() {
        assert_eq!(
            normalize_workspace_path("/workspace/crates/simbiguity-math/src/lib.rs", "/workspace"),
            Some("crates/simbiguity-math/src/lib.rs".to_string())
        );
        assert_eq!(
            normalize_workspace_path("/workspace/xtask/src/coverage.rs", "/workspace/"),
            Some("xtask/src/coverage.rs".to_string())
        );
        assert_eq!(
            normalize_workspace_path(r"C:\repo\repo-rules\src\lcov.rs", r"C:\repo\"),
            Some("repo-rules/src/lcov.rs".to_string())
        );
        assert_eq!(
            normalize_workspace_path("./crates/simbiguity-core/src/lib.rs", "/other"),
            Some("crates/simbiguity-core/src/lib.rs".to_string())
        );
        assert_eq!(
            normalize_workspace_path("/root/.cargo/registry/src/foo/lib.rs", "/workspace"),
            None
        );
        assert_eq!(
            normalize_workspace_path("/workspace/target/debug/build/out.rs", "/workspace"),
            None
        );
    }

    /// `crate_name_for_path` extracts crate names under `crates/`, `xtask/`,
    /// and `repo-rules/` and returns `None` for non-crate paths.
    #[test]
    fn crate_name_for_path_maps_all_workspace_roots() {
        assert_eq!(
            crate_name_for_path("crates/simbiguity-circuits/src/mna.rs").as_deref(),
            Some("simbiguity-circuits")
        );
        assert_eq!(
            crate_name_for_path("xtask/src/coverage.rs").as_deref(),
            Some("xtask")
        );
        assert_eq!(
            crate_name_for_path("repo-rules/src/lcov.rs").as_deref(),
            Some("repo-rules")
        );
        assert_eq!(crate_name_for_path("crates/"), None);
        assert_eq!(crate_name_for_path("site/js/main.js"), None);
    }

    /// `parse_lcov` merges duplicate `SF:` records by max execution count per
    /// line, skips excluded and external paths, aggregates exact crate and
    /// workspace totals, and ranks `top_uncovered_files` deterministically.
    #[test]
    fn parse_lcov_merges_duplicates_filters_exclusions_and_ranks_uncovered() {
        let lcov = "\
SF:/workspace/crates/simbiguity-math/src/lib.rs
DA:10,0
DA:11,3
DA:12,0
end_of_record
SF:/workspace/crates/simbiguity-math/src/lib.rs
DA:10,5
DA:11,1
DA:12,0
end_of_record
SF:/workspace/crates/simbiguity-math/tests/integration.rs
DA:1,0
DA:2,0
end_of_record
SF:/root/.cargo/registry/src/external.rs
DA:1,0
end_of_record
SF:/workspace/xtask/src/coverage.rs
DA:1,2
DA:2,0
DA:3,0
end_of_record
SF:/workspace/repo-rules/src/lcov.rs
DA:1,1
DA:2,0
end_of_record
";
        let cov = parse_lcov(lcov, "/workspace").expect("valid LCOV");
        assert_eq!(cov.hit_lines, 4);
        assert_eq!(cov.total_lines, 8);
        assert_eq!(cov.uncovered_lines(), 4);
        assert!((cov.line_percent() - 50.0).abs() < 1e-12);

        assert_eq!(cov.crates.len(), 3);
        assert_eq!(cov.crates[0].crate_name, "repo-rules");
        assert_eq!(cov.crates[0].hit_lines, 1);
        assert_eq!(cov.crates[0].total_lines, 2);
        assert_eq!(cov.crates[0].uncovered_lines(), 1);
        assert!((cov.crates[0].line_percent() - 50.0).abs() < 1e-12);

        let math = cov
            .file("crates/simbiguity-math/src/lib.rs")
            .expect("math file present");
        assert_eq!(math.hit_lines, 2);
        assert_eq!(math.total_lines, 3);
        assert_eq!(math.uncovered_lines(), 1);
        assert!((math.line_percent() - (200.0 / 3.0)).abs() < 1e-9);

        let top = cov.top_uncovered_files(2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].path, "xtask/src/coverage.rs");
        assert_eq!(top[1].path, "crates/simbiguity-math/src/lib.rs");
    }

    /// `parse_lcov` returns descriptive errors on empty input, files with no
    /// `DA:` lines, or malformed `DA:` records.
    #[test]
    fn parse_lcov_rejects_empty_and_malformed_da_records() {
        let empty_err =
            parse_lcov("SF:/external/foo.rs\nDA:1,1\nend_of_record\n", "/workspace").unwrap_err();
        assert!(empty_err.contains("zero included workspace source files"));

        let bad_line = parse_lcov(
            "SF:/workspace/xtask/src/main.rs\nDA:abc,1\nend_of_record\n",
            "/workspace",
        )
        .unwrap_err();
        assert!(bad_line.contains("invalid DA line number"));

        let missing_count = parse_lcov(
            "SF:/workspace/xtask/src/main.rs\nDA:10\nend_of_record\n",
            "/workspace",
        )
        .unwrap_err();
        assert!(missing_count.contains("missing DA hit count"));

        let bad_count = parse_lcov(
            "SF:/workspace/xtask/src/main.rs\nDA:10,nope\nend_of_record\n",
            "/workspace",
        )
        .unwrap_err();
        assert!(bad_count.contains("invalid DA hit count"));
    }

    /// `files_by_uncovered_desc` includes every file (including 0-uncovered
    /// files at the end) sorted by uncovered lines descending with alphabetical
    /// path tie-breaking, while `top_uncovered_files` filters out 0-uncovered files.
    #[test]
    fn files_by_uncovered_desc_orders_all_files_including_zero_uncovered() {
        let lcov = "\
SF:/workspace/crates/simbiguity-core/src/z.rs
DA:1,1
DA:2,1
end_of_record
SF:/workspace/crates/simbiguity-core/src/a.rs
DA:1,1
DA:2,1
end_of_record
SF:/workspace/xtask/src/b.rs
DA:1,0
DA:2,1
end_of_record
SF:/workspace/xtask/src/a.rs
DA:1,0
DA:2,1
end_of_record
SF:/workspace/repo-rules/src/big.rs
DA:1,0
DA:2,0
DA:3,1
end_of_record
";
        let cov = parse_lcov(lcov, "/workspace").expect("valid LCOV");
        let ranked: Vec<&str> = cov
            .files_by_uncovered_desc()
            .into_iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(
            ranked,
            vec![
                "repo-rules/src/big.rs",
                "xtask/src/a.rs",
                "xtask/src/b.rs",
                "crates/simbiguity-core/src/a.rs",
                "crates/simbiguity-core/src/z.rs",
            ]
        );
        let top: Vec<&str> = cov
            .top_uncovered_files(10)
            .into_iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(
            top,
            vec!["repo-rules/src/big.rs", "xtask/src/a.rs", "xtask/src/b.rs",]
        );
    }
}
