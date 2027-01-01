//! `xtask browser-bench`: drives headless Chromium across every demo in
//! `site/demos/manifest.json` (scalar and SIMD WebAssembly builds), writes
//! per-demo timing rows into `site/status/bench.json`, and enforces ratio
//! budgets (`max_ratio <key> <limit>`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::bench::TRIES;
pub use crate::browser_bench_cli::{
    build_remeasure_args, build_runner_args, is_subset_run, parse_args, BrowserBenchConfig,
};
pub use crate::browser_bench_gate::{
    filter_budgets_for_cfg, gate_browser_ratios, row_budget_key, validate_catalog_coverage,
    DemoTimingRow,
};
use crate::browser_bench_load::merge_load_json_into_bench_file;
pub use crate::browser_bench_parse::{
    discover_manifest_demos, parse_demo_rows_json, parse_max_ratio_budgets,
};

/// Default maximum allowed p50 spread percentage across 3 repeatability runs.
pub const MAX_REPEATABILITY_SPREAD_PCT: f64 = 10.0;

/// Computes `(max - min) / median * 100.0` across repeated p50 runs.
pub fn p50_spread_pct(runs: &[f64]) -> Result<f64, String> {
    if runs.len() < 2 {
        return Err("repeatability requires at least 2 p50 runs".into());
    }
    if runs.iter().any(|v| !(v.is_finite() && *v > 0.0)) {
        return Err("repeatability runs must be finite and positive".into());
    }
    let mut sorted = runs.to_vec();
    sorted.sort_by(f64::total_cmp);
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let mid = sorted.len() / 2;
    let median = if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        0.5 * (sorted[mid - 1] + sorted[mid])
    };
    Ok(((max - min) / median) * 100.0)
}

/// Asserts that repeated p50 runs stay within `max_spread_pct`.
pub fn check_repeatability(runs: &[f64], max_spread_pct: f64) -> Result<f64, String> {
    if !(max_spread_pct.is_finite() && max_spread_pct > 0.0) {
        return Err(format!("invalid max_spread_pct `{max_spread_pct}`"));
    }
    let spread = p50_spread_pct(runs)?;
    if spread > max_spread_pct {
        return Err(format!(
            "p50 repeatability spread {spread:.2}% exceeded {max_spread_pct:.2}% across runs {runs:?}"
        ));
    }
    Ok(spread)
}

/// Re-measures a single over-budget browser demo key in headless Chromium and
/// returns its fresh subject-to-reference ratio for `gate_browser_ratios`.
pub fn remeasure_demo_ratio(root: &Path, cfg: &BrowserBenchConfig, key: &str) -> Option<f64> {
    let safe_key: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let tmp = std::env::temp_dir().join(format!(
        "xtask-browser-bench-retry-{safe_key}-{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp);
    let args = build_remeasure_args(root, cfg, key, &tmp);
    let output = Command::new("node")
        .current_dir(root)
        .args(&args)
        .output()
        .ok()?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    let text = fs::read_to_string(&tmp).ok();
    let _ = fs::remove_file(&tmp);
    let rows = parse_demo_rows_json(&text?).ok()?;
    rows.into_iter()
        .find(|r| row_budget_key(r) == key || r.name == key)
        .map(|r| r.ratio)
}

fn run_runner_once(
    root: &Path,
    runner_args: &[String],
    bench_path: &Path,
) -> Result<Vec<DemoTimingRow>, String> {
    let output = Command::new("node")
        .current_dir(root)
        .args(runner_args)
        .output()
        .map_err(|e| format!("spawning node browser-bench-runner: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!("{stderr}{stdout}").trim().to_string());
    }
    let bench_text = fs::read_to_string(bench_path)
        .map_err(|e| format!("reading {}: {e}", bench_path.display()))?;
    parse_demo_rows_json(&bench_text)
}

fn measure_with_repeatability(
    root: &Path,
    runner_args: &[String],
    bench_path: &Path,
    repeatability_runs: usize,
) -> Result<Vec<DemoTimingRow>, String> {
    if repeatability_runs < 2 {
        return run_runner_once(root, runner_args, bench_path);
    }

    // Warm Chromium and the WASM page cache once before measuring so cold-start
    // setup does not bias run 1 against subsequent runs.
    let _ = run_runner_once(root, runner_args, bench_path)?;

    let max_runs = repeatability_runs.saturating_mul(TRIES.max(1));
    let mut per_demo_p50s: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut last_err = String::new();
    for attempt in 0..max_runs {
        let rows = run_runner_once(root, runner_args, bench_path)?;
        for row in &rows {
            per_demo_p50s
                .entry(row.name.clone())
                .or_default()
                .push(row.frame_p50);
        }
        if attempt + 1 < repeatability_runs {
            continue;
        }
        let check_res = per_demo_p50s.iter().try_for_each(|(name, samples)| {
            let window = &samples[samples.len() - repeatability_runs..];
            check_repeatability(window, MAX_REPEATABILITY_SPREAD_PCT)
                .map(|_| ())
                .map_err(|e| format!("{name}: {e}"))
        });
        match check_res {
            Ok(()) => return Ok(rows),
            Err(err) => {
                last_err = err;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
    Err(last_err)
}

/// Runs the browser benchmark harness (or verifies an existing bench JSON with
/// `--check-only`) and enforces manifest coverage, optional multi-run
/// repeatability, and ratio budgets.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let cfg = parse_args(args)?;
    let resolve = |p: &Path| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };

    let bench_path = resolve(cfg.check_only.as_deref().unwrap_or(&cfg.out));
    if let Some(ref load_rel) = cfg.load_json {
        let load_path = resolve(load_rel);
        merge_load_json_into_bench_file(&load_path, &bench_path)?;
        return Ok(());
    }
    let rows = if cfg.check_only.is_some() {
        let bench_text = fs::read_to_string(&bench_path)
            .map_err(|e| format!("reading {}: {e}", bench_path.display()))?;
        parse_demo_rows_json(&bench_text)?
    } else {
        let mut runner_args = build_runner_args(root, &cfg);
        runner_args.push("--no-gate".into());
        measure_with_repeatability(root, &runner_args, &bench_path, cfg.repeatability_runs)?
    };

    if cfg.demos.is_empty() {
        let manifest_path = resolve(&cfg.manifest);
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
        let manifest_slugs = discover_manifest_demos(&manifest_text)?;
        let require_full_catalog = cfg.check_only.is_some() || !is_subset_run(&cfg);
        validate_catalog_coverage(&rows, &manifest_slugs, require_full_catalog)?;
    }

    let budget_path = resolve(&cfg.budget);
    if budget_path.exists() {
        let budget_text = fs::read_to_string(&budget_path)
            .map_err(|e| format!("reading {}: {e}", budget_path.display()))?;
        let parsed = parse_max_ratio_budgets(&budget_text)?;
        let budgets = filter_budgets_for_cfg(&parsed, &cfg);
        if !budgets.is_empty() {
            if cfg.check_only.is_some() {
                gate_browser_ratios(&budgets, &rows, 1, |_| None)?;
            } else {
                gate_browser_ratios(&budgets, &rows, TRIES, |key| {
                    remeasure_demo_ratio(root, &cfg, key)
                })?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "browser_bench_tests.rs"]
mod tests;
