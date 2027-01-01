//! Parsing helpers for `xtask browser-bench`: manifest demo discovery,
//! `max_ratio` budget parsing, and zero-dependency `bench.json` row extraction.

use std::collections::{BTreeMap, BTreeSet};

use crate::browser_bench::DemoTimingRow;

/// Extracts every demo `"slug"` in order from `site/demos/manifest.json`.
pub fn discover_manifest_demos(manifest_json: &str) -> Result<Vec<String>, String> {
    let mut slugs = Vec::new();
    let mut seen = BTreeSet::new();
    for line in manifest_json.lines() {
        let Some((_, rest)) = line.split_once("\"slug\"") else {
            continue;
        };
        let Some((_, after_colon)) = rest.split_once(':') else {
            continue;
        };
        let trimmed = after_colon.trim();
        let Some(after_open) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some((slug, _)) = after_open.split_once('"') else {
            continue;
        };
        if !slug.is_empty() && seen.insert(slug.to_string()) {
            slugs.push(slug.to_string());
        }
    }
    if slugs.is_empty() {
        return Err("no demo slugs found in manifest".into());
    }
    Ok(slugs)
}

/// Parses `max_ratio <key> <limit>` upper-bound ratio budgets from budget text.
///
/// Ignores comments, blank lines, two-token native ceiling budgets, and
/// `min_ratio` SIMD-speedup floors so browser budgets coexist cleanly in
/// `site/bench-budget.txt`.
pub fn parse_max_ratio_budgets(content: &str) -> Result<BTreeMap<String, f64>, String> {
    let mut map = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.first().copied() != Some("max_ratio") {
            continue;
        }
        if parts.len() != 3 {
            return Err(format!("malformed max_ratio line: `{trimmed}`"));
        }
        let limit: f64 = parts[2]
            .parse()
            .map_err(|_| format!("invalid max_ratio limit `{}` for {}", parts[2], parts[1]))?;
        if !(limit.is_finite() && limit > 0.0) {
            return Err(format!(
                "max_ratio limit for {} must be finite and positive, got {limit}",
                parts[1]
            ));
        }
        map.insert(parts[1].to_string(), limit);
    }
    Ok(map)
}

/// Splits a JSON array of objects into individual top-level object substrings.
pub(crate) fn split_json_objects(json: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escape = false;
    let mut start = None;

    for (idx, &b) in bytes.iter().enumerate() {
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start.take() {
                        out.push(&json[s..=idx]);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub(crate) fn json_string_field(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let (_, after_key) = obj.split_once(&needle)?;
    let (_, after_colon) = after_key.split_once(':')?;
    let trimmed = after_colon.trim_start();
    let after_quote = trimmed.strip_prefix('"')?;
    let (val, _) = after_quote.split_once('"')?;
    Some(val.to_string())
}

pub(crate) fn json_f64_field(obj: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let (_, after_key) = obj.split_once(&needle)?;
    let (_, after_colon) = after_key.split_once(':')?;
    let trimmed = after_colon.trim_start();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(trimmed.len());
    trimmed[..end].parse::<f64>().ok()
}

pub(crate) fn json_bool_field(obj: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let (_, after_key) = obj.split_once(&needle)?;
    let (_, after_colon) = after_key.split_once(':')?;
    let trimmed = after_colon.trim_start();
    for (lit, val) in [("true", true), ("false", false)] {
        if let Some(rest) = trimmed.strip_prefix(lit) {
            let boundary = rest
                .chars()
                .next()
                .map_or(true, |c| !(c.is_ascii_alphanumeric() || c == '_'));
            if boundary {
                return Some(val);
            }
        }
    }
    None
}

/// Returns raw JSON object strings for every `"kind": "browser-demo"` entry in `json`.
pub fn extract_browser_demo_json_objects(json: &str) -> Vec<&str> {
    split_json_objects(json)
        .into_iter()
        .filter(|obj| json_string_field(obj, "kind").as_deref() == Some("browser-demo"))
        .collect()
}

/// Parses browser-demo timing rows from a `bench.json` payload, skipping plain
/// native microbenchmark rows.
pub fn parse_demo_rows_json(json: &str) -> Result<Vec<DemoTimingRow>, String> {
    let mut rows = Vec::new();
    for obj in split_json_objects(json) {
        let is_browser = json_string_field(obj, "kind").as_deref() == Some("browser-demo")
            || json_f64_field(obj, "stepP50").is_some();
        if !is_browser {
            continue;
        }
        let name = json_string_field(obj, "name")
            .ok_or_else(|| "browser-demo entry missing `name`".to_string())?;
        let slug = json_string_field(obj, "slug")
            .unwrap_or_else(|| name.strip_suffix(" (SIMD)").unwrap_or(&name).to_string());
        let variant = json_string_field(obj, "variant").unwrap_or_else(|| {
            if name.ends_with(" (SIMD)") {
                "simd".into()
            } else {
                "scalar".into()
            }
        });
        let step_p50 = json_f64_field(obj, "stepP50")
            .ok_or_else(|| format!("browser-demo `{name}` missing numeric `stepP50`"))?;
        let encode_p50 = json_f64_field(obj, "encodeP50").unwrap_or(0.0);
        let frame_p50 = json_f64_field(obj, "frameP50")
            .or_else(|| json_f64_field(obj, "p50"))
            .or_else(|| json_f64_field(obj, "medianUs").map(|us| us / 1000.0))
            .ok_or_else(|| format!("browser-demo `{name}` missing frame p50"))?;
        let ratio = json_f64_field(obj, "ratio")
            .ok_or_else(|| format!("browser-demo `{name}` missing numeric `ratio`"))?;
        let partial = json_bool_field(obj, "partial").unwrap_or(false);
        rows.push(DemoTimingRow {
            name,
            slug,
            variant,
            step_p50,
            encode_p50,
            frame_p50,
            ratio,
            partial,
        });
    }
    Ok(rows)
}
