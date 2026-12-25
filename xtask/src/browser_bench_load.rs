//! Cold-load "time to first picture" report parsing and `site/status/bench.json`
//! row merging for `xtask browser-bench --load-json`.

use std::fs;
use std::path::Path;

use repo_rules::json::{self, Json};

use crate::browser_bench_parse::{json_string_field, split_json_objects};

/// The five named demos tracked alongside the all-demos median on the status page.
pub const NAMED_COLD_LOAD_DEMOS: &[(&str, &str)] = &[
    ("glaciers", "Glaciers"),
    ("dunes", "Dunes"),
    ("walk", "Walk"),
    ("flagship-room", "Flagship room"),
    ("landscape", "Landscape"),
];

/// One parsed cold-load "time to first picture" row for `site/status/bench.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct ColdLoadStatusRow {
    pub name: String,
    pub slug: String,
    pub latency_ms: f64,
    pub before_ms: f64,
    pub after_ms: f64,
    pub reduction_pct: f64,
}

fn reduction_pct(before_ms: f64, after_ms: f64) -> f64 {
    if before_ms > 0.0 {
        ((before_ms - after_ms) / before_ms) * 100.0
    } else {
        0.0
    }
}

fn named_demo_pair(doc: &Json, slug: &str) -> Option<(f64, f64)> {
    if let Some(entry) = doc
        .get("summary")
        .and_then(|s| s.get("named"))
        .and_then(|n| n.get(slug))
    {
        if let (Some(b), Some(a)) = (
            entry.get("beforeMs").and_then(Json::as_f64),
            entry.get("afterMs").and_then(Json::as_f64),
        ) {
            return Some((b, a));
        }
    }
    for demo in doc.get("demos").map(Json::items).unwrap_or(&[]) {
        if demo.get("slug").and_then(Json::as_str) != Some(slug) {
            continue;
        }
        let b = demo
            .get("before")
            .and_then(|v| v.get("firstPicture"))
            .and_then(Json::as_f64);
        let a = demo
            .get("after")
            .and_then(|v| v.get("firstPicture"))
            .and_then(Json::as_f64);
        if let (Some(b), Some(a)) = (b, a) {
            return Some((b, a));
        }
    }
    None
}

/// Parses `target/browser-bench/load.json` into status-page "time to first
/// picture" rows: the all-demos median at 40 ms latency plus the five named demos.
pub fn parse_load_report_rows(load_json: &str) -> Result<Vec<ColdLoadStatusRow>, String> {
    let doc = json::parse(load_json).map_err(|e| format!("parsing load.json: {e}"))?;
    let latency_ms = doc
        .get("summary")
        .and_then(|s| s.get("latencyMs"))
        .and_then(Json::as_f64)
        .or_else(|| {
            doc.get("config")
                .and_then(|c| c.get("latencyMs"))
                .and_then(Json::as_f64)
        })
        .unwrap_or(40.0);

    let mut rows = Vec::new();
    if let Some(summary) = doc.get("summary") {
        if let (Some(before_ms), Some(after_ms)) = (
            summary.get("medianBeforeMs").and_then(Json::as_f64),
            summary.get("medianAfterMs").and_then(Json::as_f64),
        ) {
            rows.push(ColdLoadStatusRow {
                name: "All demos (median)".into(),
                slug: "all-demos-median".into(),
                latency_ms,
                before_ms,
                after_ms,
                reduction_pct: reduction_pct(before_ms, after_ms),
            });
        }
    }

    for &(slug, label) in NAMED_COLD_LOAD_DEMOS {
        if let Some((before_ms, after_ms)) = named_demo_pair(&doc, slug) {
            rows.push(ColdLoadStatusRow {
                name: label.into(),
                slug: slug.into(),
                latency_ms,
                before_ms,
                after_ms,
                reduction_pct: reduction_pct(before_ms, after_ms),
            });
        }
    }

    if rows.is_empty() {
        return Err("load.json contained no cold-load first-picture rows".into());
    }
    Ok(rows)
}

/// Merges cold-load status rows into an existing `site/status/bench.json` array,
/// replacing any prior `"kind": "cold-load"` entries while preserving all others.
pub fn merge_cold_load_rows_into_bench(
    existing_bench_json: &str,
    rows: &[ColdLoadStatusRow],
) -> String {
    let mut kept: Vec<String> = split_json_objects(existing_bench_json)
        .into_iter()
        .filter(|obj| json_string_field(obj, "kind").as_deref() != Some("cold-load"))
        .map(|obj| format!("  {obj}"))
        .collect();
    for row in rows {
        let median_us = (row.after_ms * 1000.0 * 100.0).round() / 100.0;
        let p95_us = (row.before_ms * 1000.0 * 100.0).round() / 100.0;
        let before_ms = (row.before_ms * 100.0).round() / 100.0;
        let after_ms = (row.after_ms * 100.0).round() / 100.0;
        let reduction = (row.reduction_pct * 100.0).round() / 100.0;
        kept.push(format!(
            "  {{ \"kind\": \"cold-load\", \"name\": \"{}\", \"slug\": \"{}\", \"latencyMs\": {}, \"beforeMs\": {}, \"afterMs\": {}, \"reductionPct\": {}, \"medianUs\": {}, \"p95Us\": {} }}",
            row.name,
            row.slug,
            row.latency_ms,
            before_ms,
            after_ms,
            reduction,
            median_us,
            p95_us
        ));
    }
    format!("[\n{}\n]\n", kept.join(",\n"))
}

/// Reads `load_path`, parses its cold-load status rows, and merges them into
/// `bench_path`, creating parent directories as needed.
pub fn merge_load_json_into_bench_file(
    load_path: &Path,
    bench_path: &Path,
) -> Result<usize, String> {
    let load_text = fs::read_to_string(load_path)
        .map_err(|e| format!("reading {}: {e}", load_path.display()))?;
    let load_rows = parse_load_report_rows(&load_text)?;
    let existing = fs::read_to_string(bench_path).unwrap_or_else(|_| "[]\n".to_string());
    let merged = merge_cold_load_rows_into_bench(&existing, &load_rows);
    if let Some(parent) = bench_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    fs::write(bench_path, merged).map_err(|e| format!("writing {}: {e}", bench_path.display()))?;
    eprintln!(
        "browser-bench: merged {} cold-load row(s) into {}",
        load_rows.len(),
        bench_path.display()
    );
    Ok(load_rows.len())
}
