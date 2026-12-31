use std::path::PathBuf;

use super::*;
use crate::browser_bench_cli::DEFAULT_PARTIAL_BENCH_OUT;
use crate::browser_bench_gate::{has_full_catalog_browser_rows, missing_demo_slugs};
use crate::browser_bench_load::{
    merge_cold_load_rows_into_bench, merge_load_json_into_bench_file, parse_load_report_rows,
};

fn s(v: &str) -> String {
    v.to_string()
}

fn sample_row(slug: &str, variant: &str, ratio: f64) -> DemoTimingRow {
    let name = if variant == "simd" {
        format!("{slug} (SIMD)")
    } else {
        slug.to_string()
    };
    DemoTimingRow {
        name,
        slug: slug.to_string(),
        variant: variant.to_string(),
        step_p50: 1.5,
        encode_p50: 0.9,
        frame_p50: 4.2,
        ratio,
        partial: false,
    }
}

/// `parse_args` applies defaults, parses repeatable `--demo` and numeric flags,
/// and rejects unknown or malformed CLI arguments.
#[test]
fn parse_args_handles_defaults_flags_and_errors() {
    let def = parse_args(&[]).unwrap();
    assert_eq!(def.frames, 30);
    assert_eq!(def.rounds, 5);
    assert_eq!(def.variants, vec!["scalar", "simd"]);
    assert!(def.demos.is_empty());

    let custom = parse_args(&[
        s("--out"),
        s("tmp/bench.json"),
        s("--budget"),
        s("tmp/budget.txt"),
        s("--manifest"),
        s("tmp/manifest.json"),
        s("--demo"),
        s("sea"),
        s("--demo"),
        s("flagship-room"),
        s("--frames"),
        s("12"),
        s("--rounds"),
        s("3"),
        s("--simd-only"),
        s("--repeatability-runs"),
        s("3"),
        s("--slow-demo"),
        s("sea"),
        s("--slow-ms"),
        s("25.5"),
    ])
    .unwrap();
    assert_eq!(custom.out, PathBuf::from("tmp/bench.json"));
    assert_eq!(custom.budget, PathBuf::from("tmp/budget.txt"));
    assert_eq!(custom.manifest, PathBuf::from("tmp/manifest.json"));
    assert_eq!(custom.demos, vec!["sea", "flagship-room"]);
    assert_eq!(custom.frames, 12);
    assert_eq!(custom.rounds, 3);
    assert_eq!(custom.variants, vec!["simd"]);
    assert_eq!(custom.repeatability_runs, 3);
    assert_eq!(custom.slow_demo.as_deref(), Some("sea"));
    assert_eq!(custom.slow_ms, 25.5);

    assert!(parse_args(&[s("--bogus")]).is_err());
    assert!(parse_args(&[s("--frames"), s("0")]).is_err());
    assert!(parse_args(&[s("--rounds"), s("abc")]).is_err());
    assert!(parse_args(&[s("--repeatability-runs"), s("0")]).is_err());
    assert!(parse_args(&[s("--slow-ms"), s("-1")]).is_err());
    assert!(parse_args(&[s("--demo"), s("   ")]).is_err());
    assert!(parse_args(&[s("--out")]).is_err());
}

/// `parse_args` and `is_subset_run` route partial subset runs to
/// `DEFAULT_PARTIAL_BENCH_OUT` unless `--out`, `--check-only`, or `--load-json`
/// is provided, while keeping full-catalog runs on `site/status/bench.json`.
#[test]
fn parse_args_routes_subset_runs_to_partial_output_path() {
    let full = parse_args(&[]).unwrap();
    assert_eq!(full.out, PathBuf::from("site/status/bench.json"));
    assert!(!is_subset_run(&full));

    let demo_subset = parse_args(&[s("--demo"), s("sea")]).unwrap();
    assert_eq!(demo_subset.out, PathBuf::from(DEFAULT_PARTIAL_BENCH_OUT));
    assert!(is_subset_run(&demo_subset));

    let scalar_only = parse_args(&[s("--scalar-only")]).unwrap();
    assert_eq!(scalar_only.out, PathBuf::from(DEFAULT_PARTIAL_BENCH_OUT));
    assert!(is_subset_run(&scalar_only));

    let simd_only = parse_args(&[s("--simd-only")]).unwrap();
    assert_eq!(simd_only.out, PathBuf::from(DEFAULT_PARTIAL_BENCH_OUT));
    assert!(is_subset_run(&simd_only));

    let explicit = parse_args(&[s("--demo"), s("sea"), s("--out"), s("tmp/custom.json")]).unwrap();
    assert_eq!(explicit.out, PathBuf::from("tmp/custom.json"));
    assert!(is_subset_run(&explicit));

    let check_only = parse_args(&[
        s("--scalar-only"),
        s("--check-only"),
        s("site/status/bench.json"),
    ])
    .unwrap();
    assert_eq!(check_only.out, PathBuf::from("site/status/bench.json"));

    let load_only = parse_args(&[
        s("--demo"),
        s("glaciers"),
        s("--load-json"),
        s("tmp/load.json"),
    ])
    .unwrap();
    assert_eq!(load_only.out, PathBuf::from("site/status/bench.json"));
}

/// `discover_manifest_demos` reads every unique demo slug in order from
/// `site/demos/manifest.json` and rejects manifests containing no slugs.
#[test]
fn discover_manifest_demos_parses_slugs_and_rejects_empty() {
    let sample = r#"[
      { "slug": "flagship-room", "title": "Flagship" },
      { "slug": "sea", "title": "Sea" },
      { "slug": "sea", "title": "Duplicate" }
    ]"#;
    assert_eq!(
        discover_manifest_demos(sample).unwrap(),
        vec!["flagship-room", "sea"]
    );
    assert!(discover_manifest_demos("[]").is_err());
}

/// `parse_max_ratio_budgets` reads `max_ratio <key> <limit>` ceilings, ignores
/// native time budgets and `min_ratio` SIMD speedup floors, and rejects
/// malformed or non-positive limits.
#[test]
fn parse_max_ratio_budgets_reads_ceilings_and_ignores_native_entries() {
    let text = "\
# native budgets
ladder_1000_dc 60000
min_ratio wood_512_simd_speedup 1.6
# browser demo ratio ceilings
max_ratio flagship-room 4.5
max_ratio flagship-room_simd 3.0
";
    let map = parse_max_ratio_budgets(text).unwrap();
    assert_eq!(map.len(), 2);
    assert_eq!(map.get("flagship-room"), Some(&4.5));
    assert_eq!(map.get("flagship-room_simd"), Some(&3.0));

    assert!(parse_max_ratio_budgets("max_ratio sea nope").is_err());
    assert!(parse_max_ratio_budgets("max_ratio sea 0").is_err());
    assert!(parse_max_ratio_budgets("max_ratio sea -2.0").is_err());
    assert!(parse_max_ratio_budgets("max_ratio only_two").is_err());
}

/// `parse_demo_rows_json` extracts browser-demo entries while skipping plain
/// native benchmark rows, and fails loudly on malformed browser entries.
#[test]
fn parse_demo_rows_json_parses_browser_rows_and_skips_native() {
    let json = r#"[
      { "name": "hello circuit solve", "medianUs": 2.68, "p95Us": 3.89 },
      {
        "kind": "browser-demo",
        "slug": "sea",
        "variant": "scalar",
        "name": "sea",
        "medianUs": 5200,
        "p95Us": 7400,
        "stepP50": 1.2,
        "encodeP50": 0.8,
        "frameP50": 5.2,
        "ratio": 1.35
      },
      {
        "name": "sea (SIMD)",
        "medianUs": 3600,
        "p95Us": 5000,
        "stepP50": 0.7,
        "encodeP50": 0.6,
        "p50": 3.6,
        "ratio": 0.92
      }
    ]"#;
    let rows = parse_demo_rows_json(json).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].slug, "sea");
    assert_eq!(rows[0].variant, "scalar");
    assert_eq!(rows[0].ratio, 1.35);
    assert_eq!(rows[1].slug, "sea");
    assert_eq!(rows[1].variant, "simd");
    assert_eq!(rows[1].frame_p50, 3.6);

    let raw_browser = crate::browser_bench_parse::extract_browser_demo_json_objects(json);
    assert_eq!(raw_browser.len(), 1);
    assert!(raw_browser[0].contains("\"slug\": \"sea\""));

    let broken = r#"[{ "kind": "browser-demo", "name": "bad", "stepP50": 1.0 }]"#;
    assert!(parse_demo_rows_json(broken).is_err());
}

/// `json_bool_field`, `parse_demo_rows_json`, `has_full_catalog_browser_rows`,
/// and `validate_catalog_coverage` parse `partial` flags accurately, reject
/// partial-only files when full catalog coverage is required, and still flag
/// missing manifest demos on unmarked full-catalog snapshots.
#[test]
fn partial_rows_parse_and_gate_catalog_coverage() {
    assert_eq!(
        crate::browser_bench_parse::json_bool_field(r#"{"partial": true}"#, "partial"),
        Some(true)
    );
    assert_eq!(
        crate::browser_bench_parse::json_bool_field(r#"{"partial": false}"#, "partial"),
        Some(false)
    );
    assert_eq!(
        crate::browser_bench_parse::json_bool_field(r#"{"partial": trueish}"#, "partial"),
        None
    );
    assert_eq!(
        crate::browser_bench_parse::json_bool_field(r#"{"name": "sea"}"#, "partial"),
        None
    );

    let json = r#"[
      { "kind": "browser-demo", "partial": true, "slug": "sea", "variant": "scalar", "name": "sea", "stepP50": 1.0, "encodeP50": 0.5, "frameP50": 3.0, "ratio": 1.2 },
      { "kind": "browser-demo", "partial": false, "slug": "caustics", "variant": "scalar", "name": "caustics", "stepP50": 1.0, "encodeP50": 0.5, "frameP50": 3.0, "ratio": 1.1 }
    ]"#;
    let parsed = parse_demo_rows_json(json).unwrap();
    assert_eq!(parsed.len(), 2);
    assert!(parsed[0].partial);
    assert!(!parsed[1].partial);

    let partial_only = vec![parsed[0].clone()];
    assert!(!has_full_catalog_browser_rows(&[]));
    assert!(!has_full_catalog_browser_rows(&partial_only));
    assert!(has_full_catalog_browser_rows(&parsed));

    let slugs = vec![s("sea"), s("caustics")];
    let partial_err = validate_catalog_coverage(&partial_only, &slugs, true).unwrap_err();
    assert!(
        partial_err.contains("only partial browser-demo rows"),
        "{partial_err}"
    );

    // Live single-variant runs produce partial-tagged rows for every slug and
    // pass coverage when require_full_catalog is false.
    let single_variant_all = vec![
        parsed[0].clone(),
        DemoTimingRow {
            partial: true,
            ..parsed[1].clone()
        },
    ];
    assert_eq!(
        validate_catalog_coverage(&single_variant_all, &slugs, false),
        Ok(())
    );

    // An unmarked full-catalog snapshot missing a newly added manifest demo still fails.
    let unmarked_incomplete = vec![parsed[1].clone()];
    let missing_err = validate_catalog_coverage(&unmarked_incomplete, &slugs, true).unwrap_err();
    assert!(missing_err.contains("1 demo(s) missing"), "{missing_err}");
    assert!(missing_err.contains("sea"), "{missing_err}");
}

/// Acceptance invariant `browser_bench_covers_every_demo`: verifies every demo
/// in `site/demos/manifest.json` has scalar and SIMD `max_ratio` budgets in
/// `site/bench-budget.txt`, an HTML entry page on disk, and (when populated)
/// real scalar and SIMD timing rows in `site/status/bench.json` with 0 missing
/// demos.
#[test]
fn browser_bench_covers_every_demo() {
    let root = crate::paths::repo_root();
    let manifest = fs::read_to_string(root.join("site/demos/manifest.json"))
        .expect("site/demos/manifest.json is readable");
    let slugs = discover_manifest_demos(&manifest).expect("manifest parses");
    assert!(
        slugs.len() >= 70,
        "expected full demo catalog, got {}",
        slugs.len()
    );

    for slug in &slugs {
        assert!(
            root.join("site/demos")
                .join(slug)
                .join("index.html")
                .exists(),
            "missing HTML page for demo {slug}"
        );
    }

    let budget_text = fs::read_to_string(root.join("site/bench-budget.txt"))
        .expect("site/bench-budget.txt is readable");
    let budgets = parse_max_ratio_budgets(&budget_text).expect("max_ratio budgets parse");
    let missing_budgets: Vec<&String> = slugs
        .iter()
        .filter(|slug| {
            !budgets.contains_key(slug.as_str()) || !budgets.contains_key(&format!("{slug}_simd"))
        })
        .collect();
    assert_eq!(
        missing_budgets.len(),
        0,
        "missing max_ratio budgets: {missing_budgets:?}"
    );

    let bench_path = root.join("site/status/bench.json");
    if bench_path.exists() {
        let bench_text = fs::read_to_string(&bench_path).expect("bench.json readable");
        let rows = parse_demo_rows_json(&bench_text).expect("bench.json browser rows parse");
        if has_full_catalog_browser_rows(&rows) {
            assert_eq!(missing_demo_slugs(&slugs, &rows).len(), 0);
            let scalar_rows: Vec<DemoTimingRow> = rows
                .iter()
                .filter(|r| r.variant == "scalar")
                .cloned()
                .collect();
            let simd_rows: Vec<DemoTimingRow> = rows
                .iter()
                .filter(|r| r.variant == "simd")
                .cloned()
                .collect();
            assert_eq!(missing_demo_slugs(&slugs, &scalar_rows).len(), 0);
            assert_eq!(missing_demo_slugs(&slugs, &simd_rows).len(), 0);
            assert_eq!(gate_browser_ratios(&budgets, &rows, 1, |_| None), Ok(()));

            let without_first: Vec<DemoTimingRow> =
                rows.into_iter().filter(|r| r.slug != slugs[0]).collect();
            assert_eq!(
                missing_demo_slugs(&slugs, &without_first),
                vec![slugs[0].clone()]
            );
        }
    }
}

/// Acceptance invariant `browser_bench_repeatability`: drives 3 real headless
/// Chromium runs of a deterministic demo via `xtask::browser_bench::run` and
/// asserts p50 spread stays `<= 10%` while rejecting noisy spreads or invalid
/// inputs.
#[test]
#[ignore = "xtask_browser"]
fn browser_bench_repeatability() {
    let _quiet = crate::test_support::one_heavy_test_at_a_time();
    let root = crate::paths::repo_root();
    let dir =
        std::env::temp_dir().join(format!("xtask-browser-bench-repeat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let out_path = dir.join("bench.json");

    let run_result = run(
        &root,
        &[
            s("--demo"),
            s("caustics"),
            s("--frames"),
            s("10"),
            s("--rounds"),
            s("3"),
            s("--scalar-only"),
            s("--repeatability-runs"),
            s("3"),
            s("--out"),
            out_path.to_string_lossy().into_owned(),
        ],
    );
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(run_result, Ok(()));

    let err = check_repeatability(&[4.0, 4.1, 5.2], MAX_REPEATABILITY_SPREAD_PCT).unwrap_err();
    assert!(err.contains("exceeded 10.00%"), "{err}");

    assert!(p50_spread_pct(&[4.0]).is_err());
    assert!(p50_spread_pct(&[0.0, 1.0, 2.0]).is_err());
    assert!(p50_spread_pct(&[1.0, f64::NAN, 1.0]).is_err());
}

/// `gate_browser_ratios` passes within budget, recovers on a noisy spike when
/// re-measurement lands within budget, rejects a deliberately slowed demo that
/// stays above its ratio budget, and flags missing rows or invalid ratios.
#[test]
fn gate_browser_ratios_enforces_ceilings_and_catches_slowed_demo() {
    let mut budgets = BTreeMap::new();
    budgets.insert(s("flagship-room"), 2.0);
    budgets.insert(s("flagship-room_simd"), 1.5);

    let ok_rows = vec![
        sample_row("flagship-room", "scalar", 1.4),
        sample_row("flagship-room", "simd", 1.1),
    ];
    assert_eq!(row_budget_key(&ok_rows[0]), "flagship-room");
    assert_eq!(row_budget_key(&ok_rows[1]), "flagship-room_simd");
    assert_eq!(gate_browser_ratios(&budgets, &ok_rows, 3, |_| None), Ok(()));

    // A noisy single spike recovers when re-measured within budget.
    let noisy = vec![
        sample_row("flagship-room", "scalar", 2.4),
        sample_row("flagship-room", "simd", 1.1),
    ];
    assert_eq!(
        gate_browser_ratios(&budgets, &noisy, 3, |_| Some(1.6)),
        Ok(())
    );

    // A deliberately slowed demo exceeds its ratio budget on every try and fails.
    let slowed = vec![
        sample_row("flagship-room", "scalar", 6.5),
        sample_row("flagship-room", "simd", 1.1),
    ];
    let mut retries = [6.4, 6.6].into_iter();
    let err = gate_browser_ratios(&budgets, &slowed, 3, |_| retries.next()).unwrap_err();
    assert!(err.contains("flagship-room"), "{err}");
    assert!(err.contains("exceeds max_ratio budget 2.000x"), "{err}");
    assert!(err.contains("over 3 tries"), "{err}");

    // Missing result and invalid non-positive ratio both fail immediately.
    assert!(gate_browser_ratios(&budgets, &[], 3, |_| None).is_err());
    let invalid = vec![sample_row("flagship-room", "scalar", 0.0)];
    assert!(gate_browser_ratios(&budgets, &invalid, 3, |_| None).is_err());
}

/// `build_runner_args` builds complete absolute paths and CLI flags for the
/// Node Playwright harness, and `run --check-only` validates a bench JSON file
/// against manifest coverage and ratio budgets without launching Chrome.
#[test]
fn build_runner_args_and_check_only_verify_end_to_end() {
    let root = PathBuf::from("/tmp/simbiguity-test-root");
    let cfg = parse_args(&[
        s("--demo"),
        s("sea"),
        s("--frames"),
        s("10"),
        s("--rounds"),
        s("3"),
        s("--scalar-only"),
        s("--slow-demo"),
        s("sea"),
        s("--slow-ms"),
        s("15"),
    ])
    .unwrap();
    let args = build_runner_args(&root, &cfg);
    assert!(args[0].ends_with("scripts/browser-bench-runner.js"));
    assert!(args.contains(&s("--demo")));
    assert!(args.contains(&s("sea")));
    assert!(args.contains(&s("--slow-demo")));
    assert!(args.contains(&s("--slow-ms")));

    let retry_out = PathBuf::from("/tmp/simbiguity-retry.json");
    let retry_scalar = build_remeasure_args(&root, &cfg, "sea", &retry_out);
    assert!(retry_scalar.contains(&s("--no-gate")));
    assert!(retry_scalar.contains(&s("scalar")));
    let retry_simd = build_remeasure_args(&root, &cfg, "sea_simd", &retry_out);
    assert!(retry_simd.contains(&s("simd")));
    assert!(retry_simd.contains(&s("sea")));

    let mut all_budgets = BTreeMap::new();
    all_budgets.insert(s("sea"), 75.0);
    all_budgets.insert(s("sea_simd"), 75.0);
    all_budgets.insert(s("fluids"), 225.0);
    let filtered = filter_budgets_for_cfg(&all_budgets, &cfg);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered.get("sea"), Some(&75.0));

    let full_cfg = parse_args(&[]).unwrap();
    assert_eq!(filter_budgets_for_cfg(&all_budgets, &full_cfg).len(), 3);

    let dir = std::env::temp_dir().join(format!("xtask-browser-bench-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let manifest = dir.join("manifest.json");
    let budget = dir.join("budget.txt");
    let bench = dir.join("bench.json");
    fs::write(&manifest, r#"[{ "slug": "sea", "title": "Sea" }]"#).unwrap();
    fs::write(&budget, "max_ratio sea 2.0\n").unwrap();
    fs::write(
        &bench,
        r#"[{ "kind": "browser-demo", "slug": "sea", "variant": "scalar", "name": "sea", "medianUs": 4000, "p95Us": 6000, "stepP50": 1.0, "encodeP50": 0.5, "frameP50": 4.0, "ratio": 1.2 }]"#,
    )
    .unwrap();

    assert_eq!(
        run(
            &dir,
            &[
                s("--manifest"),
                manifest.to_string_lossy().into_owned(),
                s("--budget"),
                budget.to_string_lossy().into_owned(),
                s("--check-only"),
                bench.to_string_lossy().into_owned(),
            ]
        ),
        Ok(())
    );

    // Slowed demo exceeds max_ratio and fails `--check-only`.
    fs::write(
        &bench,
        r#"[{ "kind": "browser-demo", "slug": "sea", "variant": "scalar", "name": "sea", "medianUs": 40000, "p95Us": 60000, "stepP50": 20.0, "encodeP50": 0.5, "frameP50": 40.0, "ratio": 9.5 }]"#,
    )
    .unwrap();
    let err = run(
        &dir,
        &[
            s("--manifest"),
            manifest.to_string_lossy().into_owned(),
            s("--budget"),
            budget.to_string_lossy().into_owned(),
            s("--check-only"),
            bench.to_string_lossy().into_owned(),
        ],
    )
    .unwrap_err();
    assert!(err.contains("exceeds max_ratio budget"), "{err}");

    // Partial-only bench file is rejected explicitly by `--check-only`.
    fs::write(
        &bench,
        r#"[{ "kind": "browser-demo", "partial": true, "slug": "sea", "variant": "scalar", "name": "sea", "medianUs": 4000, "p95Us": 6000, "stepP50": 1.0, "encodeP50": 0.5, "frameP50": 4.0, "ratio": 1.2 }]"#,
    )
    .unwrap();
    let partial_err = run(
        &dir,
        &[
            s("--manifest"),
            manifest.to_string_lossy().into_owned(),
            s("--budget"),
            budget.to_string_lossy().into_owned(),
            s("--check-only"),
            bench.to_string_lossy().into_owned(),
        ],
    )
    .unwrap_err();
    assert!(
        partial_err.contains("only partial browser-demo rows"),
        "{partial_err}"
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Live headless-Chromium re-measurement returns a finite positive ratio for
/// `hello-circuit`, verifying `remeasure_demo_ratio` end-to-end.
#[test]
#[ignore = "xtask_browser"]
fn remeasure_demo_ratio_measures_live_demo_in_chromium() {
    let _quiet = crate::test_support::one_heavy_test_at_a_time();
    let live_cfg = parse_args(&[s("--frames"), s("4"), s("--rounds"), s("2")]).unwrap();
    let fresh = remeasure_demo_ratio(&crate::paths::repo_root(), &live_cfg, "hello-circuit");
    assert!(
        fresh.is_some_and(|r| r.is_finite() && r > 0.0),
        "expected positive live remeasure ratio, got {fresh:?}"
    );
}

/// Pure repeatability math (`p50_spread_pct`, `check_repeatability`) and
/// subprocess runner helpers (`run_runner_once`, `measure_with_repeatability`,
/// `remeasure_demo_ratio`) behave deterministically without launching Chromium.
#[test]
fn repeatability_and_mock_runner_cover_spread_and_retries() {
    let spread = p50_spread_pct(&[4.0, 4.1, 4.2]).expect("valid spread");
    assert!((spread - (0.2 / 4.1) * 100.0).abs() < 1e-9);
    assert!(check_repeatability(&[4.0, 4.1, 4.2], MAX_REPEATABILITY_SPREAD_PCT).is_ok());
    assert!(check_repeatability(&[4.0, 4.1, 5.2], MAX_REPEATABILITY_SPREAD_PCT).is_err());
    assert!(check_repeatability(&[4.0, 4.1], 0.0).is_err());
    assert!(p50_spread_pct(&[4.0]).is_err());
    assert!(p50_spread_pct(&[0.0, 1.0]).is_err());

    let dir = std::env::temp_dir().join(format!(
        "simbiguity-browser-bench-mock-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create mock dir");
    let bench_path = dir.join("bench.json");
    let script = format!(
        "require('fs').writeFileSync({:?}, JSON.stringify([{{kind:'browser-demo',name:'demo',slug:'demo',variant:'scalar',stepP50:1.0,encodeP50:0.5,frameP50:2.0,ratio:1.1}}]))",
        bench_path.to_string_lossy()
    );
    let ok_args = vec![s("-e"), script];
    let rows = run_runner_once(&dir, &ok_args, &bench_path).expect("mock runner succeeds");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slug, "demo");

    let rep_rows =
        measure_with_repeatability(&dir, &ok_args, &bench_path, 2).expect("repeatability passes");
    assert_eq!(rep_rows.len(), 1);

    let fail_args = vec![s("-e"), s("process.exit(1)")];
    assert!(run_runner_once(&dir, &fail_args, &bench_path).is_err());

    let cfg = parse_args(&[]).expect("default cfg");
    assert!(remeasure_demo_ratio(&dir, &cfg, "demo").is_none());

    let _ = fs::remove_dir_all(&dir);
}

/// `parse_load_report_rows`, `merge_cold_load_rows_into_bench`, and
/// `run --load-json` extract median and named cold-load first-picture rows,
/// replace prior cold-load entries cleanly, and reject empty reports.
#[test]
fn cold_load_report_rows_parse_and_merge_into_bench_json() {
    let load_json = r#"{
      "kind": "cold-load",
      "config": { "latencyMs": 40 },
      "summary": {
        "latencyMs": 40,
        "medianBeforeMs": 1200.0,
        "medianAfterMs": 800.0,
        "named": {
          "glaciers": { "beforeMs": 1109.0, "afterMs": 740.0 },
          "dunes": { "beforeMs": 994.0, "afterMs": 680.0 }
        }
      },
      "demos": [
        { "slug": "walk", "before": { "firstPicture": 1325.0 }, "after": { "firstPicture": 880.0 } }
      ]
    }"#;

    let rows = parse_load_report_rows(load_json).expect("cold-load rows parse");
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].slug, "all-demos-median");
    assert_eq!(rows[0].latency_ms, 40.0);
    assert!((rows[0].reduction_pct - 33.333333333333336).abs() < 1e-6);
    assert_eq!(rows[1].slug, "glaciers");
    assert_eq!(rows[2].slug, "dunes");
    assert_eq!(rows[3].slug, "walk");

    assert!(parse_load_report_rows(r#"{"kind":"cold-load","summary":{},"demos":[]}"#).is_err());

    let existing = r#"[
  { "name": "hello circuit solve", "medianUs": 1.39, "p95Us": 2.1 },
  { "kind": "cold-load", "name": "Stale", "slug": "stale", "latencyMs": 40, "beforeMs": 100, "afterMs": 90 }
]"#;
    let merged = merge_cold_load_rows_into_bench(existing, &rows);
    assert!(merged.contains("hello circuit solve"));
    assert!(!merged.contains("Stale"));
    assert!(merged.contains("\"slug\": \"all-demos-median\""));
    assert!(merged.contains("\"slug\": \"glaciers\""));

    let dir = std::env::temp_dir().join(format!(
        "simbiguity-browser-bench-load-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let load_path = dir.join("load.json");
    let bench_path = dir.join("bench.json");
    fs::write(&load_path, load_json).unwrap();
    fs::write(&bench_path, existing).unwrap();
    let count = merge_load_json_into_bench_file(&load_path, &bench_path).expect("direct merge");
    assert_eq!(count, 4);
    assert_eq!(
        run(
            &dir,
            &[
                s("--load-json"),
                load_path.to_string_lossy().into_owned(),
                s("--out"),
                bench_path.to_string_lossy().into_owned(),
            ]
        ),
        Ok(())
    );
    let written = fs::read_to_string(&bench_path).unwrap();
    assert!(written.contains("All demos (median)"));
    assert!(!written.contains("Stale"));
    let _ = fs::remove_dir_all(&dir);
}
