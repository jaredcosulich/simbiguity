//! Per-release performance and realism history snapshots (`site/status/history/`).
//!
//! ```text
//! cargo run -p xtask -- perf-history snapshot [--release vX.Y.Z] [--health <path>] [--report <path>] [--runs <n>]
//! cargo run -p xtask -- perf-history backfill <tag> [--runs <n>] [--allow-software]
//! ```
//!
//! Each release is stored as one compact append-only JSONL file under
//! `site/status/history/`: line 1 is a [`PerfHeader`] describing the release,
//! commit, date, GPU adapter, viewport, and sweep run count; every following
//! line is one [`PerfLine`] sorted by demo slug. Regression flags (`r`) are
//! computed here in Rust against the previous release using the cross-build
//! tolerances from `scripts/browser-bench/scorecard-axes.js` (`SCORECARD_TARGETS`)
//! and `site/realism-floor.txt`, only when adapter and viewport match.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use repo_rules::json::{self, Json};

use crate::perf_history_backfill::run_backfill_cli;
use crate::perf_history_io::{
    read_releases_index, release_sort_key, round_to, upsert_release_entry, write_releases_index,
    Axis, PerfHeader, PerfLine, PerfSnapshot, HISTORY_DIR_REL,
};
use crate::realism_floors::{parse_floors, DemoFloor};
use crate::site_report_cmd::now_iso8601;

/// Cross-build load regression multiplier (`SCORECARD_TARGETS.loadRegressionFactor`).
pub const LOAD_REGRESSION_FACTOR: f64 = 1.25;
/// Cross-build load regression absolute floor in ms (`SCORECARD_TARGETS.loadRegressionMinDeltaS * 1000`).
pub const LOAD_REGRESSION_MIN_DELTA_MS: f64 = 500.0;
/// Cross-build interaction p95 regression multiplier (`SCORECARD_TARGETS.usabilityRegressionFactor`).
pub const P95_REGRESSION_FACTOR: f64 = 1.25;
/// Cross-build interaction p95 regression absolute floor in ms (`SCORECARD_TARGETS.usabilityRegressionMinDeltaMs`).
pub const P95_REGRESSION_MIN_DELTA_MS: f64 = 3.0;
/// Cross-build realism FLIP regression delta (`SCORECARD_TARGETS.realismRegressionDelta`).
pub const FLIP_REGRESSION_DELTA: f64 = 0.01;

/// Default real-GPU health sweep path relative to the repository root.
pub const DEFAULT_HEALTH_REL: &str = "site/status/demo-health.json";
/// Default site status report path relative to the repository root.
pub const DEFAULT_REPORT_REL: &str = "site/status/report.json";
/// Default realism floor file path relative to the repository root.
pub const REALISM_FLOOR_REL: &str = "site/realism-floor.txt";

/// Per-demo `(load_ms, p95_ms)` map parsed from a health sweep.
pub(crate) type DemoMeasurements = BTreeMap<String, (Option<f64>, Option<f64>)>;

/// Returns `true` when two release headers share the exact same adapter and viewport,
/// making their timing numbers directly comparable.
pub fn headers_comparable(prev: &PerfHeader, cur: &PerfHeader) -> bool {
    prev.adapter == cur.adapter && prev.viewport == cur.viewport
}

/// Computes which axes regressed for one demo against `prev` and `floors`.
///
/// Tolerances mirror `SCORECARD_TARGETS` (`scripts/browser-bench/scorecard-axes.js`):
/// - load: `cur >= prev * 1.25` AND `cur - prev >= 500 ms`
/// - p95: `cur >= prev * 1.25` AND `cur - prev >= 3.0 ms`
/// - FLIP: `cur > prev + 0.01`, OR `cur > floor` in `site/realism-floor.txt`
pub fn regressions(
    prev: Option<&PerfLine>,
    cur: &PerfLine,
    floors: &BTreeMap<String, DemoFloor>,
) -> Vec<Axis> {
    let mut flags = Vec::new();
    if let (Some(pl), Some(cl)) = (prev.and_then(|p| p.load_ms), cur.load_ms) {
        if pl > 0.0
            && cl >= pl * LOAD_REGRESSION_FACTOR
            && (cl - pl) >= LOAD_REGRESSION_MIN_DELTA_MS
        {
            flags.push(Axis::Load);
        }
    }
    if let (Some(pp), Some(cp)) = (prev.and_then(|p| p.p95_ms), cur.p95_ms) {
        if pp > 0.0 && cp >= pp * P95_REGRESSION_FACTOR && (cp - pp) >= P95_REGRESSION_MIN_DELTA_MS
        {
            flags.push(Axis::P95);
        }
    }
    if let Some(cf) = cur.flip {
        let worse_than_prev = prev
            .and_then(|p| p.flip)
            .is_some_and(|pf| cf > pf + FLIP_REGRESSION_DELTA);
        let exceeds_floor = floors
            .get(&cur.demo)
            .and_then(|f| f.max_flip)
            .is_some_and(|limit| cf > limit);
        if worse_than_prev || exceeds_floor {
            flags.push(Axis::Flip);
        }
    }
    flags
}

/// Computes regressions for one demo across two release headers.
///
/// When `prev_header` names a different adapter or viewport than `cur_header`,
/// comparison is skipped and an empty vector is returned.
pub fn regressions_for_release(
    prev_header: Option<&PerfHeader>,
    cur_header: &PerfHeader,
    prev: Option<&PerfLine>,
    cur: &PerfLine,
    floors: &BTreeMap<String, DemoFloor>,
) -> Vec<Axis> {
    if let Some(ph) = prev_header {
        if !headers_comparable(ph, cur_header) {
            return Vec::new();
        }
    }
    regressions(prev, cur, floors)
}

/// CLI entry point for `cargo run -p xtask -- perf-history <snapshot|backfill> ...`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("snapshot") => run_snapshot_cli(root, &args[1..]),
        Some("backfill") => run_backfill_cli(root, &args[1..]),
        _ => Err(
            "usage: perf-history snapshot [--release vX.Y.Z] [--health <path>] [--report <path>] [--runs <n>]\n       perf-history backfill <tag> [--runs <n>] [--allow-software]"
                .into(),
        ),
    }
}

fn run_snapshot_cli(root: &Path, args: &[String]) -> Result<(), String> {
    let mut release: Option<String> = None;
    let mut health_path = root.join(DEFAULT_HEALTH_REL);
    let mut report_path = root.join(DEFAULT_REPORT_REL);
    let mut explicit_report = false;
    let mut runs: u32 = 3;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => {
                i += 1;
                let tag = args
                    .get(i)
                    .ok_or("perf-history snapshot: --release requires a tag (e.g. v0.6.0)")?;
                release = Some(tag.clone());
            }
            "--health" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or("perf-history snapshot: --health requires a path")?;
                health_path = resolve_path(root, p);
            }
            "--report" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or("perf-history snapshot: --report requires a path")?;
                report_path = resolve_path(root, p);
                explicit_report = true;
            }
            "--runs" => {
                i += 1;
                let n = args
                    .get(i)
                    .ok_or("perf-history snapshot: --runs requires a number")?;
                runs = n
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --runs `{n}`"))?;
            }
            other => return Err(format!("perf-history snapshot: unknown argument `{other}`")),
        }
        i += 1;
    }

    let written = if !explicit_report && runs == 3 && health_path == root.join(DEFAULT_HEALTH_REL) {
        snapshot(root, release.as_deref())?
    } else {
        snapshot_with_inputs(
            root,
            release.as_deref(),
            &health_path,
            &report_path,
            explicit_report,
            runs,
        )?
    };
    eprintln!("perf-history: wrote {}", written.display());
    Ok(())
}

/// Reads `site/status/demo-health.json` and `site/status/report.json`, joins
/// them by slug, flags regressions against the previous release in
/// `site/status/history/releases.json`, and writes `next.jsonl` (or
/// `<release>.jsonl` when `release` is `Some`).
pub fn snapshot(root: &Path, release: Option<&str>) -> Result<PathBuf, String> {
    snapshot_with_inputs(
        root,
        release,
        &root.join(DEFAULT_HEALTH_REL),
        &root.join(DEFAULT_REPORT_REL),
        false,
        3,
    )
}

/// Variant of [`snapshot`] with explicit input paths and run count.
pub fn snapshot_with_inputs(
    root: &Path,
    release: Option<&str>,
    health_path: &Path,
    report_path: &Path,
    require_report: bool,
    runs: u32,
) -> Result<PathBuf, String> {
    let health = read_health_file(health_path)?;
    let flip_by_slug = if report_path.is_file() {
        read_report_flips(report_path)?
    } else if require_report {
        return Err(format!("report file not found: {}", report_path.display()));
    } else {
        BTreeMap::new()
    };
    let floors = load_floors_if_present(root)?;

    let target_name = release.unwrap_or("next");
    let history_dir = root.join(HISTORY_DIR_REL);
    let mut index = read_releases_index(&history_dir)?;
    let prev = load_previous_snapshot(&history_dir, &index, target_name)?;

    let commit = head_commit(root).unwrap_or(health.commit);
    let header = PerfHeader {
        release: target_name.to_string(),
        commit,
        at: health.at,
        adapter: health.adapter,
        viewport: health.viewport,
        runs,
        backfilled: false,
    };

    let snapshot = build_snapshot(header, &health.demos, &flip_by_slug, prev.as_ref(), &floors);
    fs::create_dir_all(&history_dir)
        .map_err(|e| format!("creating {}: {e}", history_dir.display()))?;
    let out_path = history_dir.join(format!("{target_name}.jsonl"));
    fs::write(&out_path, snapshot.to_jsonl())
        .map_err(|e| format!("writing {}: {e}", out_path.display()))?;

    upsert_release_entry(&mut index, target_name);
    write_releases_index(&history_dir, &index)?;
    Ok(out_path)
}

pub(crate) struct ParsedHealth {
    pub(crate) commit: String,
    pub(crate) at: String,
    pub(crate) adapter: String,
    pub(crate) viewport: String,
    pub(crate) demos: DemoMeasurements,
}

pub(crate) fn read_health_file(path: &Path) -> Result<ParsedHealth, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let val = json::parse(&text).map_err(|e| format!("parsing {}: {e}", path.display()))?;

    let commit = val
        .get("commit")
        .and_then(Json::as_str)
        .unwrap_or("unknown")
        .to_string();
    let recorded_at = val
        .get("recordedAt")
        .and_then(Json::as_str)
        .map(|s| s.get(..10).unwrap_or(s).to_string())
        .unwrap_or_else(|| {
            let now = now_iso8601();
            now.get(..10).unwrap_or(&now).to_string()
        });
    let adapter = val
        .get("adapter")
        .and_then(|a| {
            a.get("description")
                .and_then(Json::as_str)
                .or_else(|| a.get("renderer").and_then(Json::as_str))
        })
        .unwrap_or("unknown")
        .to_string();
    let viewport = val
        .get("config")
        .and_then(|c| c.get("viewport"))
        .map(|vp| {
            let w = vp.get("width").and_then(Json::as_usize).unwrap_or(1440);
            let h = vp.get("height").and_then(Json::as_usize).unwrap_or(900);
            let dpr = vp.get("dpr").and_then(Json::as_usize).unwrap_or(1);
            format!("{w}x{h}@{dpr}")
        })
        .unwrap_or_else(|| "1440x900@2".to_string());

    let demos_arr = val
        .get("demos")
        .map(Json::items)
        .ok_or_else(|| format!("{}: missing `demos` array", path.display()))?;
    let mut demos = BTreeMap::new();
    for item in demos_arr {
        let Some(slug) = item.get("slug").and_then(Json::as_str) else {
            continue;
        };
        let load_ms = item.get("loadMs").and_then(Json::as_f64);
        let p95_ms = item.get("interactionP95Ms").and_then(Json::as_f64);
        demos.insert(slug.to_string(), (load_ms, p95_ms));
    }

    Ok(ParsedHealth {
        commit,
        at: recorded_at,
        adapter,
        viewport,
        demos,
    })
}

pub(crate) fn read_report_flips(path: &Path) -> Result<BTreeMap<String, f64>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let val = json::parse(&text).map_err(|e| format!("parsing {}: {e}", path.display()))?;
    let mut map = BTreeMap::new();
    if let Some(arr) = val.get("realism").map(Json::items) {
        for item in arr {
            if let (Some(slug), Some(flip)) = (
                item.get("slug").and_then(Json::as_str),
                item.get("flip").and_then(Json::as_f64),
            ) {
                if flip.is_finite() {
                    map.insert(slug.to_string(), flip);
                }
            }
        }
    }
    Ok(map)
}

pub(crate) fn load_floors_if_present(root: &Path) -> Result<BTreeMap<String, DemoFloor>, String> {
    let floor_path = root.join(REALISM_FLOOR_REL);
    if !floor_path.is_file() {
        return Ok(BTreeMap::new());
    }
    let content = fs::read_to_string(&floor_path)
        .map_err(|e| format!("reading {}: {e}", floor_path.display()))?;
    parse_floors(&content)
}

pub(crate) fn load_previous_snapshot(
    history_dir: &Path,
    index: &[String],
    target_name: &str,
) -> Result<Option<PerfSnapshot>, String> {
    let target_key = release_sort_key(target_name);
    let prev_id = index
        .iter()
        .filter(|id| id.as_str() != target_name && release_sort_key(id) < target_key)
        .max_by(|a, b| release_sort_key(a).cmp(&release_sort_key(b)));
    let Some(prev_id) = prev_id else {
        return Ok(None);
    };
    let path = history_dir.join(format!("{prev_id}.jsonl"));
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    PerfSnapshot::from_jsonl(&text).map(Some)
}

pub(crate) fn build_snapshot(
    header: PerfHeader,
    demos: &DemoMeasurements,
    flip_by_slug: &BTreeMap<String, f64>,
    prev: Option<&PerfSnapshot>,
    floors: &BTreeMap<String, DemoFloor>,
) -> PerfSnapshot {
    let prev_by_slug: BTreeMap<&str, &PerfLine> = prev
        .map(|s| s.lines.iter().map(|l| (l.demo.as_str(), l)).collect())
        .unwrap_or_default();
    let prev_header = prev.map(|s| &s.header);

    let mut slugs: BTreeSet<&str> = demos.keys().map(String::as_str).collect();
    for slug in flip_by_slug.keys() {
        slugs.insert(slug.as_str());
    }

    let mut lines = Vec::with_capacity(slugs.len());
    for slug in slugs {
        let (load_ms, p95_ms) = demos.get(slug).copied().unwrap_or((None, None));
        let flip = flip_by_slug.get(slug).copied();
        let mut line = PerfLine {
            demo: slug.to_string(),
            load_ms: load_ms.map(|v| round_to(v, 1)),
            p95_ms: p95_ms.map(|v| round_to(v, 1)),
            flip: flip.map(|v| round_to(v, 3)),
            regressions: Vec::new(),
        };
        let prev_line = prev_by_slug.get(slug).copied();
        line.regressions = regressions_for_release(prev_header, &header, prev_line, &line, floors);
        lines.push(line);
    }
    PerfSnapshot { header, lines }
}

fn head_commit(root: &Path) -> Option<String> {
    git_out(root, &["rev-parse", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) fn git_out(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|e| format!("running git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn resolve_path(root: &Path, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

#[cfg(test)]
#[path = "perf_history_tests.rs"]
mod tests;
