//! Pure helpers and required acceptance tests verifying that the WASM
//! de-monomorphization and compact-sort refactor locks in at least 12,000 B of
//! savings on both `simbiguity_render_wasm.wasm` and
//! `simbiguity_house_wasm.wasm`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::budget_restore::parse_pkg_budget_bytes;

/// Pre-diff budget of `simbiguity_render_wasm.wasm` in `site/pkg-budget.txt`
/// (commit `365b180c`).
const RENDER_WASM_BASELINE_BUDGET_BYTES: u64 = 924_000;

/// Pre-diff measured byte size of `simbiguity_render_wasm.wasm` (v0.2.0 /
/// `365b180c`, which kept all render features on `simbiguity-render-wasm`).
const RENDER_WASM_BASELINE_MEASURED_BYTES: u64 = 923_757;

/// Pre-diff budget of `simbiguity_house_wasm.wasm` in `site/pkg-budget.txt`
/// immediately before this change (after `365b180c` feature-gated unused render
/// passes).
const HOUSE_WASM_BASELINE_BUDGET_BYTES: u64 = 385_000;

/// Pre-diff measured byte size of `simbiguity_house_wasm.wasm` immediately
/// before this change (after `365b180c` feature-gated unused render passes).
const HOUSE_WASM_BASELINE_MEASURED_BYTES: u64 = 380_777;

/// Minimum required byte reduction (`delta <= -12000 B`) for each target WASM.
const MIN_REDUCTION_BYTES: u64 = 12_000;

/// Approved milestone-1 growth allowance (`<= 40,000 B`) for hosting the
/// unified walkable world (`world`, `world_scene`, `world_stream`, exterior
/// portals) inside `simbiguity-render-wasm` (`site/pkg-budget/simbiguity_render_wasm.txt`).
const RENDER_WASM_WORLD_ALLOWANCE_BYTES: u64 = 40_000;

/// Checks that `site/pkg-budget.txt` locks in at least `min_reduction_bytes` of
/// savings below `baseline_budget_bytes` for `artifact`, and — when
/// `actual_bytes` is supplied — that the built WASM artifact fits within its
/// tightened budget and is at least `min_reduction_bytes` below
/// `baseline_measured_bytes`. Returns the measured byte delta (`actual -
/// baseline_measured`, or `budget - baseline_budget` when `actual_bytes` is
/// `None`).
fn check_wasm_reduction(
    pkg_budget_src: &str,
    artifact: &str,
    actual_bytes: Option<u64>,
    baseline_budget_bytes: u64,
    baseline_measured_bytes: u64,
    min_reduction_bytes: u64,
) -> Result<i64, String> {
    let budget = parse_pkg_budget_bytes(pkg_budget_src, artifact)?;
    let max_budget = baseline_budget_bytes.saturating_sub(min_reduction_bytes);
    if budget > max_budget {
        return Err(format!(
            "{artifact} budget {budget} exceeds required ceiling {max_budget} \
             (pre-diff budget {baseline_budget_bytes} - {min_reduction_bytes})"
        ));
    }
    if let Some(actual) = actual_bytes {
        if actual > budget {
            return Err(format!(
                "{artifact} actual size {actual} exceeds budget {budget}"
            ));
        }
        let delta = actual as i64 - baseline_measured_bytes as i64;
        if delta > -(min_reduction_bytes as i64) {
            return Err(format!(
                "{artifact} actual delta {delta} B (vs {baseline_measured_bytes} B) \
                 is looser than <= -{min_reduction_bytes} B"
            ));
        }
        return Ok(delta);
    }
    Ok(budget as i64 - baseline_budget_bytes as i64)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives directly under the repository root")
        .to_path_buf()
}

fn read_actual_wasm_bytes(root: &Path, artifact: &str) -> Option<u64> {
    let wasm_path = root.join("site/pkg").join(artifact);
    wasm_path
        .exists()
        .then(|| fs::metadata(&wasm_path).expect("stat built wasm").len())
}

/// `check_wasm_reduction` accepts budgets and built artifacts meeting the exact
/// reduction threshold and rejects loose budgets, oversized artifacts, or
/// missing entries.
#[test]
fn check_wasm_reduction_validates_budget_ceiling_and_actual_size() {
    let pkg = "# reason: tightened\nsimbiguity_render_wasm.wasm 908000\n";

    // Passes at or below the reduction threshold with built artifact present.
    let delta = check_wasm_reduction(
        pkg,
        "simbiguity_render_wasm.wasm",
        Some(903_406),
        RENDER_WASM_BASELINE_BUDGET_BYTES,
        RENDER_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .expect("tightened budget and smaller binary must pass");
    assert_eq!(
        delta,
        903_406_i64 - RENDER_WASM_BASELINE_MEASURED_BYTES as i64
    );
    assert!(delta <= -(MIN_REDUCTION_BYTES as i64));

    // Passes when the artifact is absent on disk as long as the budget locks it in.
    let budget_delta = check_wasm_reduction(
        pkg,
        "simbiguity_render_wasm.wasm",
        None,
        RENDER_WASM_BASELINE_BUDGET_BYTES,
        RENDER_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .expect("budget alone enforces reduction when wasm artifact is not built");
    assert!(budget_delta <= -(MIN_REDUCTION_BYTES as i64));

    // Exact boundary passes (pre-diff budget - 12000, pre-diff measured - 12000).
    let boundary_pkg = "simbiguity_house_wasm.wasm 373000\n";
    let exact = check_wasm_reduction(
        boundary_pkg,
        "simbiguity_house_wasm.wasm",
        Some(368_777),
        HOUSE_WASM_BASELINE_BUDGET_BYTES,
        HOUSE_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .expect("exact -12000 B boundary must pass");
    assert_eq!(exact, -12_000);

    // Rejects a budget above pre-diff budget - 12000 (even by 1 byte),
    // including the pre-diff 385000 budget itself.
    let loose_pkg = "simbiguity_house_wasm.wasm 373001\n";
    assert!(check_wasm_reduction(
        loose_pkg,
        "simbiguity_house_wasm.wasm",
        Some(364_063),
        HOUSE_WASM_BASELINE_BUDGET_BYTES,
        HOUSE_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .is_err());

    // Rejects an actual binary that did not shrink by at least 12000 B below
    // the pre-diff measured size (even when it still fits inside the budget).
    assert!(check_wasm_reduction(
        boundary_pkg,
        "simbiguity_house_wasm.wasm",
        Some(368_778),
        HOUSE_WASM_BASELINE_BUDGET_BYTES,
        HOUSE_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .is_err());

    // Rejects a built binary larger than its budget.
    assert!(check_wasm_reduction(
        pkg,
        "simbiguity_render_wasm.wasm",
        Some(908_001),
        RENDER_WASM_BASELINE_BUDGET_BYTES,
        RENDER_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .is_err());

    // Rejects a missing artifact entry.
    assert!(check_wasm_reduction(
        pkg,
        "missing.wasm",
        None,
        RENDER_WASM_BASELINE_BUDGET_BYTES,
        RENDER_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .is_err());
}

/// Required acceptance test (`render_wasm_size_reduced <= -12000 B` net of the
/// approved +40,000 B walkable-world milestone-1 allowance):
/// `site/pkg-budget/simbiguity_render_wasm.txt` locks `simbiguity_render_wasm.wasm`
/// at least 12,000 B below `924,000 + 40,000` B (ceiling `952,000` B), and when
/// built in `site/pkg/`, its measured byte delta below `923,757 + 40,000` B is
/// at or below `-12,000` B (equivalently `world_render_wasm_growth_bytes <= 40,000`).
#[test]
fn render_wasm_size_reduced() {
    let root = repo_root();
    let content = repo_rules::wasm_budget::load_budget_source(
        &repo_rules::wasm_budget::default_budget_path(&root),
    )
    .expect("read site/pkg-budget");
    let actual = read_actual_wasm_bytes(&root, "simbiguity_render_wasm.wasm");
    let delta = check_wasm_reduction(
        &content,
        "simbiguity_render_wasm.wasm",
        actual,
        RENDER_WASM_BASELINE_BUDGET_BYTES + RENDER_WASM_WORLD_ALLOWANCE_BYTES,
        RENDER_WASM_BASELINE_MEASURED_BYTES + RENDER_WASM_WORLD_ALLOWANCE_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        delta <= -12_000,
        "simbiguity_render_wasm.wasm delta {delta} B exceeds -12000 B"
    );
}

/// Acceptance test (`world_render_wasm_growth_bytes <= 40,000 B`):
/// verifies that adding the walkable world module (`WorldView`) grows
/// `simbiguity_render_wasm.wasm` by at most 40,000 B over its pre-world
/// baseline (`911,536` B).
#[test]
fn world_render_wasm_growth_bytes() {
    let view = simbiguity_render_wasm::world::WorldView::new(1, 12.0);
    assert!(view.stream.progress_pct() < 100.0);
    let root = repo_root();
    let actual = read_actual_wasm_bytes(&root, "simbiguity_render_wasm.wasm")
        .expect("site/pkg/simbiguity_render_wasm.wasm must exist");
    let pre_world_bytes: u64 = 911_536;
    let growth = actual.saturating_sub(pre_world_bytes);
    assert!(
        growth <= 40_000,
        "simbiguity_render_wasm.wasm grew by {growth} B (actual {actual} B vs pre-world {pre_world_bytes} B), exceeding 40000 B cap"
    );
}

/// Required acceptance test (`house_wasm_size_reduced <= -12000 B`):
/// `site/pkg-budget.txt` locks `simbiguity_house_wasm.wasm` at least 12,000 B
/// below its pre-diff 385,000 B budget (after `365b180c`), and when built in
/// `site/pkg/`, its measured byte delta below the pre-diff 380,777 B binary is
/// at or below -12,000 B.
#[test]
fn house_wasm_size_reduced() {
    let root = repo_root();
    let content = repo_rules::wasm_budget::load_budget_source(
        &repo_rules::wasm_budget::default_budget_path(&root),
    )
    .expect("read site/pkg-budget");
    let actual = read_actual_wasm_bytes(&root, "simbiguity_house_wasm.wasm");
    let delta = check_wasm_reduction(
        &content,
        "simbiguity_house_wasm.wasm",
        actual,
        HOUSE_WASM_BASELINE_BUDGET_BYTES,
        HOUSE_WASM_BASELINE_MEASURED_BYTES,
        MIN_REDUCTION_BYTES,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        delta <= -12_000,
        "simbiguity_house_wasm.wasm delta {delta} B exceeds -12000 B"
    );
}
