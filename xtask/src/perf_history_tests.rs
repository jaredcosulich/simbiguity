use std::collections::BTreeMap;
use std::fs;

use crate::perf_history::{
    headers_comparable, regressions, regressions_for_release, run, snapshot, snapshot_with_inputs,
};
use crate::perf_history_backfill::{backfill, backfill_with_options, median_f64};
use crate::perf_history_io::{
    read_releases_index, upsert_release_entry, write_releases_index, Axis, PerfHeader, PerfLine,
    PerfSnapshot,
};
use crate::realism_floors::parse_floors;

fn sample_header(release: &str, adapter: &str, viewport: &str) -> PerfHeader {
    PerfHeader {
        release: release.into(),
        commit: "abcdef1234567890".into(),
        at: "2026-12-21".into(),
        adapter: adapter.into(),
        viewport: viewport.into(),
        runs: 3,
        backfilled: false,
    }
}

fn line(demo: &str, load_ms: Option<f64>, p95_ms: Option<f64>, flip: Option<f64>) -> PerfLine {
    PerfLine {
        demo: demo.into(),
        load_ms,
        p95_ms,
        flip,
        regressions: Vec::new(),
    }
}

/// Serializing a demo measurement line and header to compact JSONL and parsing
/// them back reproduces the exact values and zero differing bytes, including
/// omitted empty regression arrays, flagged axes, and backfilled headers.
#[test]
fn perf_history_line_round_trips() {
    let original = PerfLine {
        demo: "air".into(),
        load_ms: Some(3986.0),
        p95_ms: Some(16.7),
        flip: Some(0.112),
        regressions: vec![Axis::Load, Axis::Flip],
    };
    let encoded = original.to_json_line();
    let decoded = PerfLine::from_json_line(&encoded).expect("line parses");
    assert_eq!(decoded, original);
    let reencoded = decoded.to_json_line();
    let differing_bytes = encoded
        .as_bytes()
        .iter()
        .zip(reencoded.as_bytes())
        .filter(|(a, b)| a != b)
        .count()
        + encoded.len().abs_diff(reencoded.len());
    assert_eq!(
        differing_bytes, 0,
        "encoded={encoded} reencoded={reencoded}"
    );

    // Empty regression list omits "r" cleanly and parses identically to "r":[].
    let clean = line("walk", Some(1200.0), None, Some(0.085));
    let clean_json = clean.to_json_line();
    assert!(!clean_json.contains("\"r\":"), "{clean_json}");
    assert_eq!(PerfLine::from_json_line(&clean_json).unwrap(), clean);
    assert_eq!(
        PerfLine::from_json_line("{\"d\":\"walk\",\"l\":1200,\"p\":null,\"f\":0.085,\"r\":[]}")
            .unwrap(),
        clean
    );

    // Header and full snapshot round-trip with deterministic slug sorting.
    let mut header = sample_header("v0.5.0", "Apple Metal", "1440x900@2");
    header.backfilled = true;
    let header_json = header.to_json_line();
    assert_eq!(PerfHeader::from_json_line(&header_json).unwrap(), header);

    let snap = PerfSnapshot {
        header,
        lines: vec![clean.clone(), original.clone()],
    };
    let text = snap.to_jsonl();
    let parsed = PerfSnapshot::from_jsonl(&text).expect("snapshot parses");
    assert_eq!(parsed.lines[0].demo, "air");
    assert_eq!(parsed.lines[1].demo, "walk");
    assert_eq!(Axis::from_code(Axis::P95.as_code()), Ok(Axis::P95));
    assert!(Axis::from_code("z").is_err());
}

/// A load-time slowdown must exceed both 1.25x and +500 ms before being flagged:
/// 2.0 s -> 2.6 s (+30%, +600 ms) yields 1 Load flag, while 2.0 s -> 2.4 s (+20%)
/// and 200 ms -> 300 ms (+50%, +100 ms) yield 0 flags so measurement jitter cannot
/// trigger false alarms.
#[test]
fn perf_history_flags_load_regression() {
    let floors = BTreeMap::new();
    let prev = line("air", Some(2000.0), Some(16.0), None);
    let regressed = line("air", Some(2600.0), Some(16.0), None);
    let flags = regressions(Some(&prev), &regressed, &floors);
    assert_eq!(flags.len(), 1);
    assert_eq!(flags, vec![Axis::Load]);

    let within_ratio = line("air", Some(2400.0), Some(16.0), None);
    assert_eq!(regressions(Some(&prev), &within_ratio, &floors).len(), 0);

    let fast_prev = line("ants", Some(200.0), Some(16.0), None);
    let within_abs = line("ants", Some(300.0), Some(16.0), None);
    assert_eq!(regressions(Some(&fast_prev), &within_abs, &floors).len(), 0);
}

/// An interaction frame-time slowdown must exceed both 1.25x and +3.0 ms before
/// being flagged: 16.8 ms -> 22.0 ms (+31%, +5.2 ms) yields 1 P95 flag, while
/// 16.8 ms -> 19.0 ms (+13%, +2.2 ms) and 4.0 ms -> 6.0 ms (+50%, +2.0 ms) yield
/// 0 flags.
#[test]
fn perf_history_flags_p95_regression() {
    let floors = BTreeMap::new();
    let prev = line("house", Some(1800.0), Some(16.8), None);
    let regressed = line("house", Some(1800.0), Some(22.0), None);
    let flags = regressions(Some(&prev), &regressed, &floors);
    assert_eq!(flags.len(), 1);
    assert_eq!(flags, vec![Axis::P95]);

    let mild = line("house", Some(1800.0), Some(19.0), None);
    assert_eq!(regressions(Some(&prev), &mild, &floors).len(), 0);

    let low_prev = line("ants", Some(300.0), Some(4.0), None);
    let below_abs = line("ants", Some(300.0), Some(6.0), None);
    assert_eq!(regressions(Some(&low_prev), &below_abs, &floors).len(), 0);
}

/// Because CPU FLIP is deterministic, any rise past +0.01 (0.090 -> 0.105) or any
/// score breaching `site/realism-floor.txt` flags a Flip regression, while a tiny
/// +0.005 drift (0.090 -> 0.095) stays clean.
#[test]
fn perf_history_flags_flip_regression() {
    let floors = parse_floors("walk flip 0.12\n").expect("parse floor");
    let prev = line("walk", Some(1000.0), Some(16.0), Some(0.090));
    let regressed = line("walk", Some(1000.0), Some(16.0), Some(0.105));
    let flags = regressions(Some(&prev), &regressed, &floors);
    assert_eq!(flags.len(), 1);
    assert_eq!(flags, vec![Axis::Flip]);

    let clean = line("walk", Some(1000.0), Some(16.0), Some(0.095));
    assert_eq!(regressions(Some(&prev), &clean, &floors).len(), 0);

    // Even with no previous release, breaching the floor itself flags FLIP.
    let over_floor = line("walk", Some(1000.0), Some(16.0), Some(0.125));
    let floor_flags = regressions(None, &over_floor, &floors);
    assert_eq!(floor_flags.len(), 1);
    assert_eq!(floor_flags, vec![Axis::Flip]);
}

/// Comparing a current release on Apple Metal against a previous release recorded
/// on SwiftShader (or a different viewport) produces 0 flags so hardware changes
/// never masquerade as engine regressions.
#[test]
fn perf_history_skips_comparison_across_adapters() {
    let floors = BTreeMap::new();
    let swift = sample_header("v0.4.0", "Google SwiftShader", "1440x900@2");
    let metal = sample_header("v0.5.0", "Apple Metal", "1440x900@2");
    let metal_hd = sample_header("v0.5.0", "Apple Metal", "1920x1080@1");
    assert!(!headers_comparable(&swift, &metal));
    assert!(!headers_comparable(&metal, &metal_hd));
    assert!(headers_comparable(&metal, &metal));

    let prev = line("air", Some(1000.0), Some(10.0), Some(0.050));
    let cur = line("air", Some(5000.0), Some(40.0), Some(0.200));
    let flags = regressions_for_release(Some(&swift), &metal, Some(&prev), &cur, &floors);
    assert_eq!(flags.len(), 0);
}

/// `snapshot`, `snapshot_with_inputs`, `run`, and `releases.json` index helpers
/// join `demo-health.json` with `report.json`, flag regressions against the
/// prior release on the same adapter, keep semver tags sorted with `"next"` last,
/// and validate CLI arguments cleanly.
#[test]
fn snapshot_joins_health_and_report_and_tracks_index() {
    let dir = std::env::temp_dir().join(format!("xtask-perf-hist-snap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("site/status/history")).unwrap();

    // Seed v0.5.0 baseline in the scratch repo.
    let v05 = PerfSnapshot {
        header: sample_header("v0.5.0", "Apple Metal", "1440x900@2"),
        lines: vec![
            line("air", Some(2000.0), Some(16.0), Some(0.100)),
            line("walk", Some(1000.0), Some(16.0), Some(0.080)),
        ],
    };
    fs::write(dir.join("site/status/history/v0.5.0.jsonl"), v05.to_jsonl()).unwrap();
    let mut idx = vec![
        "next".to_string(),
        "v0.5.0".to_string(),
        "v0.3.0".to_string(),
    ];
    upsert_release_entry(&mut idx, "v0.4.0");
    assert_eq!(idx, vec!["v0.3.0", "v0.4.0", "v0.5.0", "next"]);
    write_releases_index(&dir.join("site/status/history"), &["v0.5.0".to_string()]).unwrap();
    assert_eq!(
        read_releases_index(&dir.join("site/status/history")).unwrap(),
        vec!["v0.5.0"]
    );

    // Write demo-health.json and report.json where air load regressed 2.0s -> 2.6s.
    let health_path = dir.join("site/status/demo-health.json");
    let report_path = dir.join("site/status/report.json");
    fs::write(
        &health_path,
        r#"{
          "commit": "1234567890abcdef",
          "recordedAt": "2026-12-22T00:00:00Z",
          "adapter": { "description": "Apple Metal" },
          "config": { "viewport": { "width": 1440, "height": 900, "dpr": 2 } },
          "demos": [
            { "slug": "air", "loadMs": 2600, "interactionP95Ms": 16.5 },
            { "slug": "walk", "loadMs": 1050, "interactionP95Ms": 16.2 }
          ]
        }"#,
    )
    .unwrap();
    fs::write(
        &report_path,
        r#"{ "realism": [ { "slug": "walk", "flip": 0.082 } ] }"#,
    )
    .unwrap();

    let out = snapshot(&dir, None).expect("default snapshot writes next.jsonl");
    assert!(out.ends_with("next.jsonl"));
    let parsed = PerfSnapshot::from_jsonl(&fs::read_to_string(&out).unwrap()).unwrap();
    let air = parsed.lines.iter().find(|l| l.demo == "air").unwrap();
    assert_eq!(air.regressions, vec![Axis::Load]);
    let walk = parsed.lines.iter().find(|l| l.demo == "walk").unwrap();
    assert!(walk.regressions.is_empty());
    assert_eq!(walk.flip, Some(0.082));

    // Explicit --release via run CLI writes v0.6.0.jsonl and sorts before next.
    let cli_args: Vec<String> = [
        "snapshot",
        "--release",
        "v0.6.0",
        "--health",
        "site/status/demo-health.json",
        "--report",
        "site/status/report.json",
        "--runs",
        "3",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    run(&dir, &cli_args).expect("run snapshot cli");
    assert_eq!(
        read_releases_index(&dir.join("site/status/history")).unwrap(),
        vec!["v0.5.0", "v0.6.0", "next"]
    );

    // Explicit require_report refuses a missing report path, and unknown subcommand errors.
    assert!(
        snapshot_with_inputs(&dir, None, &health_path, &dir.join("missing.json"), true, 3).is_err()
    );
    assert!(run(&dir, &["unknown".to_string()]).is_err());

    let _ = fs::remove_dir_all(&dir);
}

/// `median_f64` ignores non-finite values and computes exact odd/even medians,
/// while `backfill` and `backfill_with_options` reject zero runs or unknown tags
/// before touching worktrees.
#[test]
fn median_and_backfill_validation() {
    assert_eq!(median_f64(&[]), None);
    assert_eq!(median_f64(&[f64::NAN, f64::INFINITY]), None);
    assert_eq!(median_f64(&[30.0, 10.0, 20.0]), Some(20.0));
    assert_eq!(median_f64(&[40.0, 10.0, 30.0, 20.0]), Some(25.0));

    let tmp = std::env::temp_dir();
    let zero_err = backfill_with_options(&tmp, "v0.5.0", 0, false).unwrap_err();
    assert!(zero_err.contains("--runs must be >= 1"), "{zero_err}");
    assert!(backfill(&tmp, "definitely-not-a-tag").is_err());
}
