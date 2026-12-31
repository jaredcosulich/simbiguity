//! Pure manifest-coverage and ratio-budget gating helpers for
//! `xtask browser-bench`.

use std::collections::{BTreeMap, BTreeSet};

use crate::browser_bench_cli::{is_subset_run, BrowserBenchConfig};

/// One parsed browser-demo timing row from `site/status/bench.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct DemoTimingRow {
    pub name: String,
    pub slug: String,
    pub variant: String,
    pub step_p50: f64,
    pub encode_p50: f64,
    pub frame_p50: f64,
    pub ratio: f64,
    pub partial: bool,
}

/// Returns `true` when `rows` contains at least one non-partial browser-demo
/// entry (indicating a full-catalog run rather than a partial local subset).
pub fn has_full_catalog_browser_rows(rows: &[DemoTimingRow]) -> bool {
    rows.iter().any(|row| !row.partial)
}

/// Returns every manifest demo slug that has no matching browser timing row.
pub fn missing_demo_slugs(manifest_slugs: &[String], rows: &[DemoTimingRow]) -> Vec<String> {
    let covered: BTreeSet<&str> = rows.iter().map(|r| r.slug.as_str()).collect();
    manifest_slugs
        .iter()
        .filter(|slug| !covered.contains(slug.as_str()))
        .cloned()
        .collect()
}

/// Verifies manifest coverage for `rows`, rejecting partial-only snapshots when
/// `require_full_catalog` is set and reporting any missing manifest slugs.
pub fn validate_catalog_coverage(
    rows: &[DemoTimingRow],
    manifest_slugs: &[String],
    require_full_catalog: bool,
) -> Result<(), String> {
    if require_full_catalog && !rows.is_empty() && !has_full_catalog_browser_rows(rows) {
        return Err(
            "bench file contains only partial browser-demo rows; run a full-catalog benchmark"
                .into(),
        );
    }
    let missing = missing_demo_slugs(manifest_slugs, rows);
    if !missing.is_empty() {
        return Err(format!(
            "{} demo(s) missing browser timing rows: {}",
            missing.len(),
            missing.join(", ")
        ));
    }
    Ok(())
}

/// Canonical budget lookup keys accepted for a demo timing row.
pub fn row_budget_key(row: &DemoTimingRow) -> String {
    if row.variant == "simd" {
        format!("{}_simd", row.slug)
    } else {
        row.slug.clone()
    }
}

/// Filters `budgets` to keys matching `cfg.demos` and `cfg.variants` for subset runs.
pub fn filter_budgets_for_cfg(
    budgets: &BTreeMap<String, f64>,
    cfg: &BrowserBenchConfig,
) -> BTreeMap<String, f64> {
    if cfg.check_only.is_some() || !is_subset_run(cfg) {
        return budgets.clone();
    }
    let want_scalar = cfg.variants.iter().any(|v| v == "scalar");
    let want_simd = cfg.variants.iter().any(|v| v == "simd");
    budgets
        .iter()
        .filter(|(key, _)| {
            let (slug, is_simd) = if let Some(base) = key.strip_suffix("_simd") {
                (base, true)
            } else if let Some(base) = key.strip_suffix(" (SIMD)") {
                (base, true)
            } else {
                (key.as_str(), false)
            };
            let variant_ok = if is_simd { want_simd } else { want_scalar };
            let demo_ok = cfg.demos.is_empty() || cfg.demos.iter().any(|d| d == slug);
            variant_ok && demo_ok
        })
        .map(|(k, &v)| (k.clone(), v))
        .collect()
}

/// Compares each budgeted browser demo's measured ratio against its `max_ratio`
/// ceiling, retrying noisy spikes up to `tries` times before failing.
pub fn gate_browser_ratios(
    budgets: &BTreeMap<String, f64>,
    rows: &[DemoTimingRow],
    tries: usize,
    mut remeasure: impl FnMut(&str) -> Option<f64>,
) -> Result<(), String> {
    let attempts = tries.max(1);
    let mut by_key: BTreeMap<String, f64> = BTreeMap::new();
    for row in rows {
        if !(row.ratio.is_finite() && row.ratio > 0.0) {
            return Err(format!(
                "Browser demo {} reported invalid ratio {}",
                row.name, row.ratio
            ));
        }
        by_key.insert(row_budget_key(row), row.ratio);
        by_key.insert(row.name.clone(), row.ratio);
    }

    for (key, &limit) in budgets {
        if !(limit.is_finite() && limit > 0.0) {
            return Err(format!("Invalid max_ratio budget for {key}: {limit}"));
        }
        let actual = *by_key
            .get(key)
            .ok_or_else(|| format!("Missing browser bench result for {key}"))?;
        let mut seen = vec![actual];
        while seen.last().is_some_and(|r| *r > limit) && seen.len() < attempts {
            match remeasure(key) {
                Some(r) if r.is_finite() && r > 0.0 => seen.push(r),
                _ => break,
            }
        }
        if seen.last().is_some_and(|r| *r > limit) {
            let formatted: Vec<String> = seen.iter().map(|r| format!("{r:.3}x")).collect();
            return Err(if seen.len() == 1 {
                format!(
                    "Browser demo {key} ratio was {}, exceeds max_ratio budget {limit:.3}x",
                    formatted[0]
                )
            } else {
                format!(
                    "Browser demo {key} ratio was {} over {} tries, exceeds max_ratio budget {limit:.3}x",
                    formatted.join(", "),
                    seen.len()
                )
            });
        }
    }
    Ok(())
}
