//! Runs all workspace `SameRunRatio` timing tests and formats a Markdown
//! baseline table tagged with the host architecture (`std::env::consts::ARCH`).

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use repo_rules::timing_budget::{load_workspace_timing_inventory, InventoryEntry, TimingKind};

const SURVEY_PREFIX: &str = "TIMING_RATIO_SURVEY\t";

/// One parsed `check_ratio_budget` timing measurement row.
#[derive(Clone, Debug, PartialEq)]
struct SurveyRow {
    test: String,
    reference: String,
    rounds: usize,
    median_ratio: f64,
    median_subject_ms: f64,
    median_reference_ms: f64,
    budget: f64,
}

/// Maps a repo-relative inventory file path (`crates/<pkg>/...` or `xtask/...`)
/// to its Cargo package name.
fn package_for_inventory_file(file: &str) -> Option<String> {
    let normalized = file.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("crates/") {
        let (pkg, _) = rest.split_once('/')?;
        if !pkg.is_empty() {
            return Some(pkg.to_string());
        }
    }
    if normalized.starts_with("xtask/") {
        return Some("xtask".to_string());
    }
    None
}

/// Filters workspace timing inventory entries down to `SameRunRatio` tests.
fn same_run_ratio_entries(inventory: &[InventoryEntry]) -> Vec<&InventoryEntry> {
    inventory
        .iter()
        .filter(|entry| entry.kind == TimingKind::SameRunRatio)
        .collect()
}

/// Builds the `cargo test` argument list for running all `SameRunRatio` tests
/// serially with `--ignored --nocapture` under the workspace's default test profile.
fn build_cargo_test_args(entries: &[&InventoryEntry]) -> Vec<String> {
    if entries.is_empty() {
        return Vec::new();
    }
    let packages: BTreeSet<String> = entries
        .iter()
        .filter_map(|e| package_for_inventory_file(&e.file))
        .collect();
    let tests: BTreeSet<&str> = entries.iter().map(|e| e.test.as_str()).collect();

    let mut args = vec!["test".to_string()];
    for pkg in packages {
        args.push("-p".to_string());
        args.push(pkg);
    }
    args.push("--".to_string());
    args.push("--ignored".to_string());
    for test in tests {
        args.push(test.to_string());
    }
    args.push("--nocapture".to_string());
    args.push("--test-threads=1".to_string());
    args
}

/// Parses a single `TIMING_RATIO_SURVEY\t...` line emitted by
/// `simbiguity_core::timing::check_ratio_budget`.
fn parse_survey_line(line: &str) -> Option<SurveyRow> {
    let payload = line.trim().strip_prefix(SURVEY_PREFIX)?;
    let mut parts = payload.split('\t');
    let test = parts.next()?.trim();
    if test.is_empty() {
        return None;
    }
    let rounds: usize = parts.next()?.trim().parse().ok()?;
    let median_ratio: f64 = parts.next()?.trim().parse().ok()?;
    let median_subject_ms: f64 = parts.next()?.trim().parse().ok()?;
    let median_reference_ms: f64 = parts.next()?.trim().parse().ok()?;
    let budget: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !(median_ratio.is_finite()
        && median_subject_ms.is_finite()
        && median_reference_ms.is_finite()
        && budget.is_finite())
    {
        return None;
    }
    Some(SurveyRow {
        test: test.to_string(),
        reference: "(self)".to_string(),
        rounds,
        median_ratio,
        median_subject_ms,
        median_reference_ms,
        budget,
    })
}

/// Extracts all `TIMING_RATIO_SURVEY` rows from combined command output.
fn parse_survey_output(output: &str) -> Vec<SurveyRow> {
    output.lines().filter_map(parse_survey_line).collect()
}

/// Collapses duplicate rows for the same test (e.g. a 10-run stress test) into
/// one row per test sorted by test name, retaining the highest `median_ratio`
/// observed so worst-case headroom is never hidden.
fn dedupe_survey_rows(rows: Vec<SurveyRow>) -> Vec<SurveyRow> {
    let mut by_test: BTreeMap<String, SurveyRow> = BTreeMap::new();
    for row in rows {
        match by_test.get(&row.test) {
            Some(existing) if existing.median_ratio >= row.median_ratio => {}
            _ => {
                by_test.insert(row.test.clone(), row);
            }
        }
    }
    by_test.into_values().collect()
}

/// Extracts the constant RHS of `const REF_ITERS: u32 = <val>;` from a test
/// function body, if present.
fn extract_ref_iters_const(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("const REF_ITERS:") {
            let (_, rhs) = rest.split_once('=')?;
            let val = rhs.trim().trim_end_matches(';').trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

/// Finds the argument inside `<callee>(...)` in `body`, resolving `REF_ITERS`
/// if that constant is declared in the same function body.
fn extract_call_arg(body: &str, callee: &str) -> Option<String> {
    let needle = format!("{callee}(");
    let pos = body.find(&needle)?;
    let after = &body[pos + needle.len()..];
    let end = after.find(')')?;
    let raw = after[..end].trim();
    if raw == "REF_ITERS" {
        if let Some(val) = extract_ref_iters_const(body) {
            return Some(val);
        }
    }
    Some(raw.to_string())
}

/// Inspects `source` for `fn <test_name>(` and identifies the reference
/// workload expression used in its ratio measurement.
fn detect_reference_expr(source: &str, test_name: &str) -> String {
    let fn_sig = format!("fn {test_name}(");
    let Some(start) = source.find(&fn_sig) else {
        return "(self)".to_string();
    };
    let tail = &source[start..];
    let body = match tail[fn_sig.len()..].find("\n#[test]") {
        Some(rel_end) => &tail[..fn_sig.len() + rel_end],
        None => tail,
    };

    if let Some(arg) = extract_call_arg(body, "throughput_reference_work_loop") {
        return format!("`throughput_reference_work_loop({arg})`");
    }
    if let Some(arg) = extract_call_arg(body, "reference_work_loop") {
        return format!("`reference_work_loop({arg})`");
    }
    if body.contains("baseline_probe_update") {
        return "`baseline_probe_update` (self)".to_string();
    }
    if body.contains("measure_step_cost_ratio") || body.contains("reference_fft2d_batch") {
        return "`reference_fft2d_batch(6)` (self)".to_string();
    }
    "(self)".to_string()
}

/// Attaches the detected reference workload expression from each test's source
/// file to its matching [`SurveyRow`].
fn attach_reference_labels(repo_root: &Path, entries: &[&InventoryEntry], rows: &mut [SurveyRow]) {
    let mut cache: BTreeMap<&str, String> = BTreeMap::new();
    for row in rows.iter_mut() {
        if let Some(entry) = entries.iter().find(|e| e.test == row.test) {
            let source = cache.entry(entry.file.as_str()).or_insert_with(|| {
                fs::read_to_string(repo_root.join(&entry.file)).unwrap_or_default()
            });
            row.reference = detect_reference_expr(source, &row.test);
        }
    }
}

/// Formats survey rows as a Markdown table tagged with `arch`.
fn format_survey_table(rows: &[SurveyRow], arch: &str) -> String {
    let mut out = format!(
        "| Test | Reference | Rounds | {arch} median | Budget |\n|------|-----------|--------|---------------|--------|\n"
    );
    for row in rows {
        out.push_str(&format!(
            "| `{}` | {} | {} | ~{:.2}× ({:.2} ms / {:.2} ms) | {:.2}× |\n",
            row.test,
            row.reference,
            row.rounds,
            row.median_ratio,
            row.median_subject_ms,
            row.median_reference_ms,
            row.budget,
        ));
    }
    out
}

/// Runs all inventoried `SameRunRatio` tests with `SIMBIGUITY_PRINT_TIMING=1`
/// and prints a Markdown summary table for the host architecture.
pub fn run(repo_root: &Path) -> Result<(), String> {
    let inventory = load_workspace_timing_inventory(repo_root)?;
    let entries = same_run_ratio_entries(&inventory);
    let args = build_cargo_test_args(&entries);
    if args.is_empty() {
        return Err("no SameRunRatio timing tests found in workspace inventory".to_string());
    }

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(cargo)
        .current_dir(repo_root)
        .args(&args)
        .env("SIMBIGUITY_PRINT_TIMING", "1")
        .output()
        .map_err(|e| format!("running cargo test for timing-survey: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");

    let mut rows = dedupe_survey_rows(parse_survey_output(&combined));
    attach_reference_labels(repo_root, &entries, &mut rows);

    if !rows.is_empty() {
        print!("{}", format_survey_table(&rows, env::consts::ARCH));
    }

    if !output.status.success() {
        eprint!("{stderr}");
        eprint!("{stdout}");
        return Err(format!(
            "timing-survey tests failed (exit status: {})",
            output.status
        ));
    }

    if rows.is_empty() {
        return Err("timing-survey ran tests but captured no TIMING_RATIO_SURVEY rows".to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(file: &str, test: &str, kind: TimingKind) -> InventoryEntry {
        InventoryEntry {
            file: file.to_string(),
            test: test.to_string(),
            kind,
            guards: "test guard".to_string(),
        }
    }

    /// `package_for_inventory_file` maps `crates/<pkg>/...` and `xtask/...`
    /// paths (with forward or backslashes) to their Cargo package name and
    /// rejects unrelated or malformed paths.
    #[test]
    fn package_for_inventory_file_resolves_crates_and_xtask() {
        assert_eq!(
            package_for_inventory_file("crates/simbiguity-terrain/tests/acceptance.rs").as_deref(),
            Some("simbiguity-terrain")
        );
        assert_eq!(
            package_for_inventory_file("crates\\simbiguity-render\\src\\pipeline.rs").as_deref(),
            Some("simbiguity-render")
        );
        assert_eq!(
            package_for_inventory_file("xtask/src/walk_path.rs").as_deref(),
            Some("xtask")
        );
        assert_eq!(package_for_inventory_file("crates/"), None);
        assert_eq!(package_for_inventory_file("site/js/main.js"), None);
    }

    /// `same_run_ratio_entries` keeps only `TimingKind::SameRunRatio` items and
    /// drops `RealtimeBudget`, `PrintOnly`, and `ClockUnitTest` entries.
    #[test]
    fn same_run_ratio_entries_filters_other_kinds() {
        let inv = [
            entry("crates/a/src/lib.rs", "ratio_a", TimingKind::SameRunRatio),
            entry("crates/b/src/lib.rs", "rt_b", TimingKind::RealtimeBudget),
            entry("crates/c/src/lib.rs", "print_c", TimingKind::PrintOnly),
            entry("crates/d/src/lib.rs", "unit_d", TimingKind::ClockUnitTest),
            entry(
                "xtask/src/walk_path.rs",
                "walk_ratio",
                TimingKind::SameRunRatio,
            ),
        ];
        let filtered = same_run_ratio_entries(&inv);
        let names: Vec<&str> = filtered.iter().map(|e| e.test.as_str()).collect();
        assert_eq!(names, vec!["ratio_a", "walk_ratio"]);
    }

    /// `build_cargo_test_args` deduplicates and sorts `-p` package flags, places
    /// all test filter names after `--` with `--nocapture`, and returns empty
    /// args when given no entries.
    #[test]
    fn build_cargo_test_args_deduplicates_packages_and_places_filters_after_dash_dash() {
        assert!(build_cargo_test_args(&[]).is_empty());

        let inv = [
            entry(
                "crates/simbiguity-render/src/frame.rs",
                "t_frame",
                TimingKind::SameRunRatio,
            ),
            entry(
                "crates/simbiguity-render/src/pipeline.rs",
                "t_pipe",
                TimingKind::SameRunRatio,
            ),
            entry(
                "crates/simbiguity-core/src/timing.rs",
                "t_core",
                TimingKind::SameRunRatio,
            ),
        ];
        let refs: Vec<&InventoryEntry> = inv.iter().collect();
        let args = build_cargo_test_args(&refs);
        assert_eq!(
            args,
            vec![
                "test",
                "-p",
                "simbiguity-core",
                "-p",
                "simbiguity-render",
                "--",
                "--ignored",
                "t_core",
                "t_frame",
                "t_pipe",
                "--nocapture",
                "--test-threads=1",
            ]
        );
    }

    /// `parse_survey_line` and `parse_survey_output` parse valid tagged rows
    /// while ignoring noise lines, truncated rows, extra columns, and non-finite
    /// numbers.
    #[test]
    fn parse_survey_output_extracts_valid_rows_and_ignores_noise() {
        let log = "\
running 2 tests
TIMING_RATIO_SURVEY\terode_512_by_1000_steps_time\t5\t1.8200\t58.400\t32.100\t4.00
some random stderr line
TIMING_RATIO_SURVEY\tbad_nan\t5\tNaN\t10.0\t10.0\t4.0
TIMING_RATIO_SURVEY\ttoo_few\t5\t1.2
TIMING_RATIO_SURVEY\t\t5\t1.2\t1.0\t1.0\t3.0
TIMING_RATIO_SURVEY\ttoo_many\t5\t1.2\t1.0\t1.0\t3.0\textra
TIMING_RATIO_SURVEY\tdof_and_blur_cost_1080p\t7\t1.2500\t2.500\t2.000\t3.50
test result: ok. 2 passed
";
        let rows = parse_survey_output(log);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].test, "erode_512_by_1000_steps_time");
        assert_eq!(rows[0].rounds, 5);
        assert!((rows[0].median_ratio - 1.82).abs() < 1e-9);
        assert!((rows[0].median_subject_ms - 58.4).abs() < 1e-9);
        assert!((rows[0].median_reference_ms - 32.1).abs() < 1e-9);
        assert!((rows[0].budget - 4.0).abs() < 1e-9);
        assert_eq!(rows[1].test, "dof_and_blur_cost_1080p");
        assert_eq!(rows[1].rounds, 7);
    }

    /// `dedupe_survey_rows` sorts rows by test name and keeps the highest
    /// observed `median_ratio` when a test emits multiple measurements.
    #[test]
    fn dedupe_survey_rows_keeps_worst_ratio_per_test() {
        let rows = vec![
            SurveyRow {
                test: "b_test".into(),
                reference: "(self)".into(),
                rounds: 7,
                median_ratio: 1.05,
                median_subject_ms: 1.0,
                median_reference_ms: 0.95,
                budget: 2.0,
            },
            SurveyRow {
                test: "a_test".into(),
                reference: "(self)".into(),
                rounds: 5,
                median_ratio: 1.50,
                median_subject_ms: 3.0,
                median_reference_ms: 2.0,
                budget: 4.0,
            },
            SurveyRow {
                test: "b_test".into(),
                reference: "(self)".into(),
                rounds: 7,
                median_ratio: 1.32,
                median_subject_ms: 1.3,
                median_reference_ms: 0.98,
                budget: 2.0,
            },
        ];
        let deduped = dedupe_survey_rows(rows);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].test, "a_test");
        assert_eq!(deduped[1].test, "b_test");
        assert!((deduped[1].median_ratio - 1.32).abs() < 1e-9);
    }

    /// `detect_reference_expr` identifies throughput loops, scalar reference
    /// loops (resolving `const REF_ITERS`), self-referenced baselines, and falls
    /// back to `(self)` when unrecognized.
    #[test]
    fn detect_reference_expr_resolves_reference_workloads() {
        let src = r#"
#[test]
fn erode_512_by_1000_steps_time() {
    const REF_ITERS: u32 = 150_000;
    let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
}
#[test]
fn sleeping_test() {
    const REF_ITERS: u32 = 500_000;
    let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
}
#[test]
fn probe_update_cost() {
    baseline_probe_update();
}
#[test]
fn ocean_256_step_cost() {
    let _ = measure_step_cost_ratio(&mut cascades, 5);
}
"#;
        assert_eq!(
            detect_reference_expr(src, "erode_512_by_1000_steps_time"),
            "`throughput_reference_work_loop(150_000)`"
        );
        assert_eq!(
            detect_reference_expr(src, "sleeping_test"),
            "`reference_work_loop(500_000)`"
        );
        assert_eq!(
            detect_reference_expr(src, "probe_update_cost"),
            "`baseline_probe_update` (self)"
        );
        assert_eq!(
            detect_reference_expr(src, "ocean_256_step_cost"),
            "`reference_fft2d_batch(6)` (self)"
        );
        assert_eq!(detect_reference_expr(src, "missing_test"), "(self)");
    }

    /// `format_survey_table` emits a Markdown table with the host architecture
    /// header and one formatted row per measurement.
    #[test]
    fn format_survey_table_renders_markdown_with_arch_column() {
        let rows = vec![SurveyRow {
            test: "erode_512_by_1000_steps_time".into(),
            reference: "`throughput_reference_work_loop(150_000)`".into(),
            rounds: 5,
            median_ratio: 1.45,
            median_subject_ms: 58.2,
            median_reference_ms: 40.1,
            budget: 4.0,
        }];
        let table = format_survey_table(&rows, "aarch64");
        assert!(table.contains("| Test | Reference | Rounds | aarch64 median | Budget |"));
        assert!(table.contains(
            "| `erode_512_by_1000_steps_time` | `throughput_reference_work_loop(150_000)` | 5 | ~1.45× (58.20 ms / 40.10 ms) | 4.00× |"
        ));
    }

    /// `run` returns a clear error when a workspace has no `SameRunRatio`
    /// inventory entries or contains a malformed `timing-inventory.toml`,
    /// without leaving temporary files behind.
    #[test]
    fn run_reports_missing_entries_and_invalid_inventory() {
        let dir = std::env::temp_dir().join(format!("xtask-timing-survey-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/empty-crate")).unwrap();

        let err = run(&dir).expect_err("empty workspace should report no SameRunRatio entries");
        assert!(err.contains("no SameRunRatio"), "{err}");

        fs::write(
            dir.join("crates/empty-crate/timing-inventory.toml"),
            "not_in_an_entry = \"bad\"\n",
        )
        .unwrap();
        let parse_err = run(&dir).expect_err("malformed timing-inventory.toml should error");
        assert!(parse_err.contains("timing-inventory.toml"), "{parse_err}");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifies `attach_reference_labels` populates each `SurveyRow` reference label from its test source file.
    #[test]
    fn attach_reference_labels_reads_detected_reference() {
        let dir =
            std::env::temp_dir().join(format!("xtask-timing-survey-labels-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/demo/tests")).unwrap();
        fs::write(
            dir.join("crates/demo/tests/ratio.rs"),
            "#[test]\nfn my_ratio_test() {\n    let _ = reference_mat_mul(64);\n}\n",
        )
        .unwrap();
        let entry = InventoryEntry {
            file: "crates/demo/tests/ratio.rs".to_string(),
            test: "my_ratio_test".to_string(),
            kind: TimingKind::SameRunRatio,
            guards: "guards ratio".to_string(),
        };
        let mut rows = vec![SurveyRow {
            test: "my_ratio_test".to_string(),
            reference: String::new(),
            rounds: 3,
            median_ratio: 1.5,
            median_subject_ms: 3.0,
            median_reference_ms: 2.0,
            budget: 5.0,
        }];
        attach_reference_labels(&dir, &[&entry], &mut rows);
        assert!(!rows[0].reference.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
