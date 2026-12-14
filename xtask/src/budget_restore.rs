//! Pure parsers and comparison helpers verifying that the five performance,
//! realism, and WASM-size budgets loosened in `6d32ec96` stay restored to (or
//! tighter than) their `6d32ec96~1` values.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Snapshot of the six numeric budget thresholds across the five files touched
/// by `6d32ec96` (lower is stricter for every field).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BudgetSnapshot {
    /// Max ms per frame asserted in `flagship_room_frame_time`.
    pub flagship_frame_ms: f64,
    /// `P99_RATIO_BUDGET` constant in `xtask/src/walk_path.rs`.
    pub walk_p99_ratio: f64,
    /// Max ms per step asserted in `gi_frame_cost`.
    pub gi_step_ms: f64,
    /// `flagship-room flip` floor in `site/realism-floor.txt`.
    pub flagship_flip: f64,
    /// `simbiguity_thermal_wasm.wasm` byte budget in `site/pkg-budget.txt`.
    pub thermal_wasm_bytes: u64,
    /// `simbiguity_thermal_wasm.simd.wasm` byte budget in `site/pkg-budget.txt`.
    pub thermal_simd_wasm_bytes: u64,
}

/// Extracts a frame/step budget in milliseconds from either a renamed raw
/// pacing test (`const BUDGET_MS: f64 = <val>` or `check_budget(<val>`) or
/// its historical `6d32ec96~1` averaged test (`legacy_prefix`).
fn parse_pacing_or_legacy_budget_ms(
    src: &str,
    pacing_fn: &str,
    legacy_fn: &str,
    legacy_prefix: &str,
) -> Result<f64, String> {
    let pacing_header = format!("fn {pacing_fn}(");
    if let Some(body) = slice_after(src, &pacing_header) {
        return parse_float_after(body, "const BUDGET_MS: f64 = ")
            .or_else(|| parse_float_after(body, "check_budget("))
            .ok_or_else(|| format!("missing `const BUDGET_MS: f64 = <val>` in {pacing_fn}"));
    }
    let legacy_header = format!("fn {legacy_fn}(");
    let body = slice_after(src, &legacy_header).ok_or_else(|| format!("missing fn {legacy_fn}"))?;
    parse_float_after(body, legacy_prefix)
        .ok_or_else(|| format!("missing `{legacy_prefix}<val>` in {legacy_fn}"))
}

/// Extracts the flagship room frame-time budget from
/// `crates/simbiguity-render-wasm/src/flagship.rs`, supporting both the
/// raw p99/max pacing test (`flagship_room_cpu_step_and_encode_pacing`) and
/// the historical `6d32ec96~1` form (`flagship_room_frame_time`).
pub fn parse_flagship_frame_budget_ms(src: &str) -> Result<f64, String> {
    parse_pacing_or_legacy_budget_ms(
        src,
        "flagship_room_cpu_step_and_encode_pacing",
        "flagship_room_frame_time",
        "assert!(ms <= ",
    )
}

/// Extracts `pub const P99_RATIO_BUDGET: f64 = <val>;` from
/// `xtask/src/walk_path.rs`.
pub fn parse_walk_p99_budget(src: &str) -> Result<f64, String> {
    parse_float_after(src, "pub const P99_RATIO_BUDGET: f64 = ")
        .ok_or_else(|| "missing `pub const P99_RATIO_BUDGET: f64 = <val>;`".to_string())
}

/// Extracts the GI step-time budget from
/// `crates/simbiguity-render-wasm/src/indirect.rs`, supporting both the raw
/// p99/max pacing test (`gi_cpu_step_pacing`) and the historical `6d32ec96~1`
/// form (`gi_frame_cost`).
pub fn parse_gi_step_budget_ms(src: &str) -> Result<f64, String> {
    parse_pacing_or_legacy_budget_ms(src, "gi_cpu_step_pacing", "gi_frame_cost", "assert!(ms < ")
}

/// Extracts `<demo> <metric> <value>` from `site/realism-floor.txt`.
pub fn parse_realism_floor_metric(src: &str, demo: &str, metric: &str) -> Result<f64, String> {
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 3 && parts[0] == demo && parts[1] == metric {
            return parts[2].parse::<f64>().map_err(|_| {
                format!(
                    "non-numeric realism floor for `{demo} {metric}`: `{}`",
                    parts[2]
                )
            });
        }
    }
    Err(format!("missing realism floor entry `{demo} {metric}`"))
}

/// Extracts `<artifact> <bytes>` from `site/pkg-budget.txt`.
pub fn parse_pkg_budget_bytes(src: &str, artifact: &str) -> Result<u64, String> {
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 2 && parts[0] == artifact {
            return parts[1]
                .parse::<u64>()
                .map_err(|_| format!("non-numeric pkg budget for `{artifact}`: `{}`", parts[1]));
        }
    }
    Err(format!("missing pkg budget entry `{artifact}`"))
}

/// Parses all six budgets from the five file contents into a [`BudgetSnapshot`].
pub fn parse_budget_snapshot(
    flagship_rs: &str,
    walk_path_rs: &str,
    indirect_rs: &str,
    realism_floor: &str,
    pkg_budget: &str,
) -> Result<BudgetSnapshot, String> {
    Ok(BudgetSnapshot {
        flagship_frame_ms: parse_flagship_frame_budget_ms(flagship_rs)?,
        walk_p99_ratio: parse_walk_p99_budget(walk_path_rs)?,
        gi_step_ms: parse_gi_step_budget_ms(indirect_rs)?,
        flagship_flip: parse_realism_floor_metric(realism_floor, "flagship-room", "flip")?,
        thermal_wasm_bytes: parse_pkg_budget_bytes(pkg_budget, "simbiguity_thermal_wasm.wasm")?,
        thermal_simd_wasm_bytes: parse_pkg_budget_bytes(
            pkg_budget,
            "simbiguity_thermal_wasm.simd.wasm",
        )?,
    })
}

/// Lists every budget in `current` that is strictly looser (higher) than
/// `baseline`. An empty list means zero budgets were loosened.
pub fn find_loosened_budgets(baseline: &BudgetSnapshot, current: &BudgetSnapshot) -> Vec<String> {
    let mut loosened = Vec::new();
    if current.flagship_frame_ms > baseline.flagship_frame_ms {
        loosened.push(format!(
            "flagship_frame_ms: {} > {}",
            current.flagship_frame_ms, baseline.flagship_frame_ms
        ));
    }
    if current.walk_p99_ratio > baseline.walk_p99_ratio {
        loosened.push(format!(
            "walk_p99_ratio: {} > {}",
            current.walk_p99_ratio, baseline.walk_p99_ratio
        ));
    }
    if current.gi_step_ms > baseline.gi_step_ms {
        loosened.push(format!(
            "gi_step_ms: {} > {}",
            current.gi_step_ms, baseline.gi_step_ms
        ));
    }
    if current.flagship_flip > baseline.flagship_flip {
        loosened.push(format!(
            "flagship_flip: {} > {}",
            current.flagship_flip, baseline.flagship_flip
        ));
    }
    if current.thermal_wasm_bytes > baseline.thermal_wasm_bytes {
        loosened.push(format!(
            "simbiguity_thermal_wasm.wasm: {} > {}",
            current.thermal_wasm_bytes, baseline.thermal_wasm_bytes
        ));
    }
    if current.thermal_simd_wasm_bytes > baseline.thermal_simd_wasm_bytes {
        loosened.push(format!(
            "simbiguity_thermal_wasm.simd.wasm: {} > {}",
            current.thermal_simd_wasm_bytes, baseline.thermal_simd_wasm_bytes
        ));
    }
    loosened
}

/// Reads the five budget files from the working tree rooted at `root`.
pub fn load_budget_snapshot_from_worktree(root: &Path) -> Result<BudgetSnapshot, String> {
    let read =
        |rel: &str| fs::read_to_string(root.join(rel)).map_err(|e| format!("reading {rel}: {e}"));
    parse_budget_snapshot(
        &read("crates/simbiguity-render-wasm/src/flagship.rs")?,
        &read("xtask/src/walk_path.rs")?,
        &read("crates/simbiguity-render-wasm/src/indirect.rs")?,
        &read("site/realism-floor.txt")?,
        &read("site/pkg-budget.txt")?,
    )
}

/// Reads the five budget files at git revision `rev` (e.g. `"6d32ec96~1"`).
pub fn load_budget_snapshot_from_git(root: &Path, rev: &str) -> Result<BudgetSnapshot, String> {
    let show = |rel: &str| {
        let spec = format!("{rev}:{rel}");
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .arg("show")
            .arg(&spec)
            .output()
            .map_err(|e| format!("running git show {spec}: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "git show {spec} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        String::from_utf8(output.stdout).map_err(|e| format!("utf8 in {spec}: {e}"))
    };
    parse_budget_snapshot(
        &show("crates/simbiguity-render-wasm/src/flagship.rs")?,
        &show("xtask/src/walk_path.rs")?,
        &show("crates/simbiguity-render-wasm/src/indirect.rs")?,
        &show("site/realism-floor.txt")?,
        &show("site/pkg-budget.txt")?,
    )
}

fn slice_after<'a>(haystack: &'a str, needle: &str) -> Option<&'a str> {
    let idx = haystack.find(needle)?;
    Some(&haystack[idx + needle.len()..])
}

fn parse_float_after(haystack: &str, prefix: &str) -> Option<f64> {
    let rest = slice_after(haystack, prefix)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{
        find_loosened_budgets, load_budget_snapshot_from_git, load_budget_snapshot_from_worktree,
        parse_budget_snapshot, parse_flagship_frame_budget_ms, parse_gi_step_budget_ms,
        parse_pkg_budget_bytes, parse_realism_floor_metric, parse_walk_p99_budget, BudgetSnapshot,
    };
    use crate::realism::{DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
    use crate::realism_demos::{build_demo, check_floors, parse_floors, score_scene};

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask lives directly under the repository root")
            .to_path_buf()
    }

    /// Parsers extract numeric budget thresholds from each of the five tracked
    /// file formats and return descriptive errors on missing or non-numeric inputs.
    #[test]
    fn budget_parsers_extract_valid_values_and_reject_malformed_inputs() {
        let flagship = "fn flagship_room_frame_time() { assert!(ms <= 16.7, \"x\"); }";
        assert_eq!(parse_flagship_frame_budget_ms(flagship), Ok(16.7));
        let flagship_pacing =
            "fn flagship_room_cpu_step_and_encode_pacing() { const BUDGET_MS: f64 = 16.7; }";
        assert_eq!(parse_flagship_frame_budget_ms(flagship_pacing), Ok(16.7));
        let flagship_inline =
            "fn flagship_room_cpu_step_and_encode_pacing() { stats.check_budget(15.5, true, \"x\"); }";
        assert_eq!(parse_flagship_frame_budget_ms(flagship_inline), Ok(15.5));
        assert!(parse_flagship_frame_budget_ms("fn other() {}").is_err());
        assert!(parse_flagship_frame_budget_ms("fn flagship_room_frame_time() {}").is_err());
        assert!(
            parse_flagship_frame_budget_ms("fn flagship_room_cpu_step_and_encode_pacing() {}")
                .is_err()
        );

        let walk = "pub const P99_RATIO_BUDGET: f64 = 1.5;\n";
        assert_eq!(parse_walk_p99_budget(walk), Ok(1.5));
        assert!(parse_walk_p99_budget("const OTHER: f64 = 1.5;").is_err());

        let indirect = "fn gi_frame_cost() { assert!(ms < 250.0, \"x\"); }";
        assert_eq!(parse_gi_step_budget_ms(indirect), Ok(250.0));
        let indirect_pacing = "fn gi_cpu_step_pacing() { const BUDGET_MS: f64 = 250.0; }";
        assert_eq!(parse_gi_step_budget_ms(indirect_pacing), Ok(250.0));
        assert!(parse_gi_step_budget_ms("fn other() {}").is_err());
        assert!(parse_gi_step_budget_ms("fn gi_frame_cost() {}").is_err());
        assert!(parse_gi_step_budget_ms("fn gi_cpu_step_pacing() {}").is_err());

        let realism = "# comment\nflagship-room flip 0.23\nwalk flip 0.15\n";
        assert_eq!(
            parse_realism_floor_metric(realism, "flagship-room", "flip"),
            Ok(0.23)
        );
        assert!(parse_realism_floor_metric(realism, "flagship-room", "crushed").is_err());
        assert!(
            parse_realism_floor_metric("flagship-room flip nope\n", "flagship-room", "flip")
                .is_err()
        );

        let pkg = "# reason: thermal\nsimbiguity_thermal_wasm.wasm 130000\nsimbiguity_thermal_wasm.simd.wasm 129000\n";
        assert_eq!(
            parse_pkg_budget_bytes(pkg, "simbiguity_thermal_wasm.wasm"),
            Ok(130_000)
        );
        assert_eq!(
            parse_pkg_budget_bytes(pkg, "simbiguity_thermal_wasm.simd.wasm"),
            Ok(129_000)
        );
        assert!(parse_pkg_budget_bytes(pkg, "missing.wasm").is_err());
        assert!(parse_pkg_budget_bytes(
            "simbiguity_thermal_wasm.wasm 130KB\n",
            "simbiguity_thermal_wasm.wasm"
        )
        .is_err());

        let snap = parse_budget_snapshot(flagship, walk, indirect, realism, pkg).unwrap();
        assert_eq!(
            snap,
            BudgetSnapshot {
                flagship_frame_ms: 16.7,
                walk_p99_ratio: 1.5,
                gi_step_ms: 250.0,
                flagship_flip: 0.23,
                thermal_wasm_bytes: 130_000,
                thermal_simd_wasm_bytes: 129_000,
            }
        );
    }

    /// `find_loosened_budgets` returns an empty list when budgets are equal or
    /// tighter, and names every single budget that grew looser than `baseline`.
    #[test]
    fn find_loosened_budgets_detects_each_loosened_budget_and_allows_tightening() {
        let base = BudgetSnapshot {
            flagship_frame_ms: 16.7,
            walk_p99_ratio: 1.5,
            gi_step_ms: 250.0,
            flagship_flip: 0.23,
            thermal_wasm_bytes: 130_000,
            thermal_simd_wasm_bytes: 129_000,
        };
        assert!(find_loosened_budgets(&base, &base).is_empty());

        let tighter = BudgetSnapshot {
            flagship_frame_ms: 15.0,
            walk_p99_ratio: 1.4,
            gi_step_ms: 200.0,
            flagship_flip: 0.21,
            thermal_wasm_bytes: 128_000,
            thermal_simd_wasm_bytes: 127_000,
        };
        assert!(find_loosened_budgets(&base, &tighter).is_empty());

        let all_looser = BudgetSnapshot {
            flagship_frame_ms: 75.0,
            walk_p99_ratio: 3.5,
            gi_step_ms: 400.0,
            flagship_flip: 0.30,
            thermal_wasm_bytes: 135_000,
            thermal_simd_wasm_bytes: 135_000,
        };
        assert_eq!(find_loosened_budgets(&base, &all_looser).len(), 6);
    }

    /// Required acceptance test (`flagship_room_flip_floor <= 0.23`):
    /// `site/realism-floor.txt` holds `flagship-room flip` at or below 0.23 and the
    /// flagship-room realism gate passes against its floor with zero unshadowed
    /// lights and zero floating objects.
    #[test]
    fn flagship_room_flip_floor() {
        let root = repo_root();
        let content = fs::read_to_string(root.join("site/realism-floor.txt"))
            .expect("read site/realism-floor.txt");
        let floors = parse_floors(&content).expect("parse site/realism-floor.txt");
        let floor = floors
            .get("flagship-room")
            .cloned()
            .expect("flagship-room entry in site/realism-floor.txt");
        let max_flip = floor
            .max_flip
            .expect("flagship-room flip floor must be set");
        assert!(
            max_flip <= 0.23,
            "flagship-room flip floor {max_flip} exceeds 0.23"
        );

        let demo = build_demo("flagship-room").expect("flagship-room canonical demo must build");
        let cache_dir = root.join("target/xtask/realism-cache");
        let (score, _, _, _) = score_scene(
            demo.slug,
            demo.title,
            &demo.scene,
            &demo.camera,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            DEFAULT_SAMPLES,
            Some(&cache_dir),
        );

        let mut only_flagship = BTreeMap::new();
        only_flagship.insert("flagship-room".to_string(), floor);
        check_floors(&only_flagship, &[score])
            .unwrap_or_else(|e| panic!("flagship-room failed its realism floor ({max_flip}): {e}"));
    }

    /// Required acceptance test (`thermal_wasm_size <= 130 000 bytes`):
    /// `site/pkg-budget.txt` keeps `simbiguity_thermal_wasm.wasm <= 130 000` bytes
    /// (and `.simd.wasm <= 129 000`), and when the WASM artifacts are built in
    /// `site/pkg/`, their measured byte sizes fit within both budgets.
    #[test]
    fn thermal_wasm_size() {
        let root = repo_root();
        let content =
            fs::read_to_string(root.join("site/pkg-budget.txt")).expect("read site/pkg-budget.txt");
        let scalar_limit: u64 = 130 * 1_000;
        let simd_limit: u64 = 129 * 1_000;
        let scalar_budget =
            parse_pkg_budget_bytes(&content, "simbiguity_thermal_wasm.wasm").unwrap();
        let simd_budget =
            parse_pkg_budget_bytes(&content, "simbiguity_thermal_wasm.simd.wasm").unwrap();
        assert!(
            scalar_budget <= scalar_limit,
            "simbiguity_thermal_wasm.wasm budget {scalar_budget} exceeds {scalar_limit}"
        );
        assert!(
            simd_budget <= simd_limit,
            "simbiguity_thermal_wasm.simd.wasm budget {simd_budget} exceeds {simd_limit}"
        );

        for (artifact, budget) in [
            ("simbiguity_thermal_wasm.wasm", scalar_budget),
            ("simbiguity_thermal_wasm.simd.wasm", simd_budget),
        ] {
            let wasm_path = root.join("site/pkg").join(artifact);
            if wasm_path.exists() {
                let actual = fs::metadata(&wasm_path).unwrap().len();
                assert!(
                    actual <= budget,
                    "{artifact} actual size {actual} exceeds budget {budget}"
                );
            }
        }
    }

    /// Required acceptance test (`budgets_loosened == 0`):
    /// zero budget thresholds across the five files touched by `6d32ec96` may be
    /// looser than their values at `6d32ec96~1`.
    #[test]
    fn budgets_loosened() {
        let root = repo_root();
        let baseline = match load_budget_snapshot_from_git(&root, "6d32ec96~1") {
            Ok(from_git) => {
                assert_eq!(
                    from_git, BASELINE_6D32EC96_PARENT,
                    "pinned 6d32ec96~1 baseline must match git history"
                );
                from_git
            }
            Err(_) => BASELINE_6D32EC96_PARENT,
        };
        let current =
            load_budget_snapshot_from_worktree(&root).expect("load current budgets from worktree");
        let loosened = find_loosened_budgets(&baseline, &current);
        assert_eq!(
            loosened.len(),
            0,
            "budget(s) looser than 6d32ec96~1: {}",
            loosened.join(", ")
        );
    }

    /// Exact budget thresholds recorded at `6d32ec96~1` so shallow CI checkouts
    /// and post-squash `main` checkouts enforce the identical baseline without
    /// requiring the branch commit object to exist locally.
    const BASELINE_6D32EC96_PARENT: BudgetSnapshot = BudgetSnapshot {
        flagship_frame_ms: 16.7,
        walk_p99_ratio: 1.5,
        gi_step_ms: 250.0,
        flagship_flip: 0.23,
        thermal_wasm_bytes: 130_000,
        thermal_simd_wasm_bytes: 129_000,
    };
}
