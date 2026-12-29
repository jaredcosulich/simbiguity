//! WASM size budget ratcheting and per-release growth-cap rules.
//!
//! Mirrors the policy enforced by `scripts/check-budgets.sh` over
//! `site/pkg-budget/*.txt` (or a legacy single `site/pkg-budget.txt`) and
//! `site/pkg-baseline.txt` so repository-rule tests can verify both the exact
//! arithmetic formulas and the live release baseline.

use std::collections::BTreeMap;

pub use crate::wasm_budget_allowances::{
    allowance_sum, apply_allowances_to_entries, apply_allowances_to_source,
    format_dry_run_allowances, load_allowances, parse_allowance_line, BudgetAllowance,
};
pub use crate::wasm_budget_files::{
    default_budget_path, load_budget_entries, load_budget_source, migrate_budget_file,
    split_budget_file,
};
pub use crate::wasm_budget_fold::{fold_allowances, FoldedAllowanceSummary};
pub use crate::wasm_budget_history::{
    count_live_binary_checks_in_fn, extract_recorded_measured_bytes,
};

/// Target name for approving a total scalar WASM budget sum above the default
/// 10% per-release growth cap in `site/pkg-baseline.txt`.
pub const TOTAL_SCALAR_TARGET: &str = "total_scalar";

/// Parsed contents of a release baseline file (`site/pkg-baseline.txt`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReleaseBaseline {
    /// Measured byte sizes at the latest release tag keyed by artifact name.
    pub baselines: BTreeMap<String, u64>,
    /// Explicit one-time architectural approvals keyed by artifact name or
    /// [`TOTAL_SCALAR_TARGET`].
    pub approvals: BTreeMap<String, u64>,
}

/// Computes the tightened WASM budget limit from a measured byte size:
/// `ceil_500(measured + max(2000, measured * 0.02))`.
///
/// Uses exact integer arithmetic so results match `scripts/check-budgets.sh`
/// with zero floating-point rounding drift.
pub fn tightened_budget(measured: u64) -> u64 {
    if measured <= 100_000 {
        let target = measured + 2_000;
        target.div_ceil(500) * 500
    } else {
        (51 * measured).div_ceil(25_000) * 500
    }
}

/// Returns `true` when `budget` carries more headroom over `measured` than the
/// downward-ratchet threshold `max(4000, measured * 0.04)`.
pub fn has_excess_headroom(measured: u64, budget: u64) -> bool {
    if budget <= measured {
        return false;
    }
    let headroom = budget - measured;
    headroom > 4_000 && headroom.saturating_mul(25) > measured
}

/// Checks a measured WASM artifact size against its budget under the downward
/// ratchet rule: rejects over-budget regressions (`measured > budget`) and
/// excess headroom (`budget - measured > max(4000, measured * 0.04)`),
/// reporting the tightened limit on ratchet failure.
pub fn check_ratchet(artifact: &str, measured: u64, budget: u64) -> Result<(), String> {
    if measured > budget {
        return Err(format!(
            "{artifact} size ({measured}) exceeds budget ({budget})"
        ));
    }
    if has_excess_headroom(measured, budget) {
        let headroom = budget - measured;
        let tight = tightened_budget(measured);
        return Err(format!(
            "{artifact} budget ({budget}) has excess headroom ({headroom} B over measured {measured} B); tighten to {tight}"
        ));
    }
    Ok(())
}

/// Returns `true` when `artifact` names a scalar (non-SIMD) WASM bridge.
pub fn is_scalar_wasm(artifact: &str) -> bool {
    artifact.ends_with(".wasm") && !artifact.ends_with(".simd.wasm")
}

/// Returns `true` when `trimmed` is a `# reason: <non-empty>` comment line.
fn is_reason_comment(trimmed: &str) -> bool {
    trimmed
        .strip_prefix('#')
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix("reason:"))
        .map(|reason| !reason.trim().is_empty())
        .unwrap_or(false)
}

/// Parses an `approve <target> <cap>` entry, requiring a non-empty reason
/// either on the immediately preceding `# reason:` line or inline after `#`.
fn parse_approval_entry(
    parts: &[&str],
    raw_line: &str,
    has_reason: bool,
) -> Result<(String, u64), String> {
    if parts.len() != 3 {
        return Err(format!("Malformed approval line: {raw_line}"));
    }
    let target = parts[1];
    let cap: u64 = parts[2]
        .parse()
        .map_err(|_| format!("Non-numeric approval cap '{}' for {target}", parts[2]))?;
    if !has_reason {
        return Err(format!("Approval entry for {target} must include a reason"));
    }
    Ok((target.to_string(), cap))
}

/// Parses a `<artifact> <bytes>` baseline entry.
fn parse_baseline_entry(parts: &[&str], raw_line: &str) -> Result<(String, u64), String> {
    if parts.len() != 2 {
        return Err(format!("Malformed baseline line: {raw_line}"));
    }
    let artifact = parts[0];
    let bytes: u64 = parts[1]
        .parse()
        .map_err(|_| format!("Non-numeric baseline '{}' for {artifact}", parts[1]))?;
    Ok((artifact.to_string(), bytes))
}

/// Parses `<artifact> <bytes>` budget lines from a `site/pkg-budget.txt` file,
/// skipping blank lines and `#` comments.
pub fn parse_budget_entries(content: &str) -> Result<Vec<(String, u64)>, String> {
    let mut entries = Vec::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() != 2 {
            return Err(format!("Malformed budget line: {raw_line}"));
        }
        let artifact = parts[0];
        let budget: u64 = parts[1]
            .parse()
            .map_err(|_| format!("Non-numeric budget '{}' for {artifact}", parts[1]))?;
        entries.push((artifact.to_string(), budget));
    }
    if entries.is_empty() {
        return Err("No budget entries found".to_string());
    }
    Ok(entries)
}

/// Parses a `site/pkg-baseline.txt` file containing `<artifact> <bytes>`
/// release baseline lines and optional `approve <target> <bytes>` entries
/// (which require either a preceding `# reason:` comment or an inline `# ...`
/// comment).
pub fn parse_release_baseline(content: &str) -> Result<ReleaseBaseline, String> {
    let mut parsed = ReleaseBaseline::default();
    let mut prev_reason = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            prev_reason = false;
            continue;
        }
        if trimmed.starts_with('#') {
            prev_reason = is_reason_comment(trimmed);
            continue;
        }

        let (body, inline_reason) = match trimmed.split_once('#') {
            Some((left, right)) => (left.trim(), right.trim()),
            None => (trimmed, ""),
        };

        let parts: Vec<&str> = body.split_whitespace().collect();
        if parts.first().copied() == Some("approve") {
            let has_reason = prev_reason || !inline_reason.is_empty();
            let (target, cap) = parse_approval_entry(&parts, raw_line, has_reason)?;
            parsed.approvals.insert(target, cap);
        } else {
            let (artifact, bytes) = parse_baseline_entry(&parts, raw_line)?;
            parsed.baselines.insert(artifact, bytes);
        }
        prev_reason = false;
    }

    if parsed.baselines.is_empty() {
        return Err("No baseline entries found".to_string());
    }
    Ok(parsed)
}

/// Sums byte sizes for all scalar (non-SIMD) WASM entries in `entries`.
fn sum_scalar_bytes<'a>(entries: impl IntoIterator<Item = (&'a str, u64)>) -> u64 {
    entries
        .into_iter()
        .filter(|(name, _)| is_scalar_wasm(name))
        .fold(0u64, |acc, (_, bytes)| acc.saturating_add(bytes))
}

/// Checks `actual` against either an explicit `approved` cap or the default
/// 10% cumulative growth cap over `base`, returning a formatted violation if
/// exceeded.
fn check_release_cap(
    subject: &str,
    actual: u64,
    base: u64,
    approved: Option<u64>,
    approved_label: &str,
) -> Option<String> {
    if let Some(approved_cap) = approved {
        if actual > approved_cap {
            return Some(format!(
                "{subject} ({actual}) exceeds {approved_label} ({approved_cap}, baseline {base})"
            ));
        }
    } else if actual.saturating_mul(10) > base.saturating_mul(11) {
        let cap = base.saturating_mul(11) / 10;
        return Some(format!(
            "{subject} ({actual}) exceeds 10% release growth cap ({cap}, baseline {base})"
        ));
    }
    None
}

/// Checks every budgeted bridge against its 10% cumulative per-release growth
/// cap over `baseline` (unless an explicit approval entry is recorded) and
/// verifies the total scalar budget sum across all budgeted scalar bridges.
///
/// Returns every violation found; an empty `Vec` means all caps passed.
pub fn check_release_growth_caps(
    budgets: &[(String, u64)],
    baseline: &ReleaseBaseline,
) -> Vec<String> {
    let mut violations = Vec::new();

    for (artifact, budget) in budgets {
        if let Some(&base_bytes) = baseline.baselines.get(artifact) {
            let subject = format!("{artifact} budget");
            let approved = baseline.approvals.get(artifact).copied();
            if let Some(msg) = check_release_cap(
                &subject,
                *budget,
                base_bytes,
                approved,
                "approved release cap",
            ) {
                violations.push(msg);
            }
        }
    }

    let scalar_budget_sum = sum_scalar_bytes(budgets.iter().map(|(n, b)| (n.as_str(), *b)));
    let baseline_scalar_sum =
        sum_scalar_bytes(baseline.baselines.iter().map(|(n, b)| (n.as_str(), *b)));
    let approved_sum = baseline.approvals.get(TOTAL_SCALAR_TARGET).copied();

    if approved_sum.is_some() || baseline_scalar_sum > 0 {
        let approved_label = format!("approved {TOTAL_SCALAR_TARGET} cap");
        if let Some(msg) = check_release_cap(
            "total scalar WASM budget sum",
            scalar_budget_sum,
            baseline_scalar_sum,
            approved_sum,
            &approved_label,
        ) {
            violations.push(msg);
        }
    }

    violations
}

#[cfg(test)]
#[path = "wasm_budget_tests.rs"]
mod tests;
