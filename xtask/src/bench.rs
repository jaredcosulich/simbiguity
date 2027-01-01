use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::bench_fixtures;
use crate::bench_ratios::{
    gate_calibration_ratios, gate_tail_ratios, parse_bench_metrics, parse_calibration_ratio_budget,
    parse_tail_ratio_budget, remeasure_calibration_ratio, remeasure_tail_ratio,
};

pub fn parse_budget(content: &str) -> Result<HashMap<String, f64>, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 2 {
            continue;
        }
        let name = parts[0].to_string();
        let limit: f64 = parts[1]
            .parse()
            .map_err(|_| format!("invalid limit {}", parts[1]))?;
        map.insert(name, limit);
    }
    Ok(map)
}

pub fn parse_bench_results(json: &str) -> Result<HashMap<String, f64>, String> {
    let mut map = HashMap::new();
    let mut current_name = None;
    for jline in json.lines() {
        if let Some((_, name_val)) = jline.split_once("\"name\": \"") {
            if let Some((name, _)) = name_val.split_once("\"") {
                current_name = Some(name.to_string());
            }
        }
        if let Some(name) = &current_name {
            if jline.contains("\"medianUs\"") {
                if let Some((_, val)) = jline.split_once("\"medianUs\": ") {
                    let val = val.split(',').next().unwrap_or("").trim();
                    if let Ok(v) = val.parse::<f64>() {
                        map.insert(name.clone(), v);
                        current_name = None;
                        continue;
                    }
                }
            }
            if jline.contains("}") {
                current_name = None;
            }
        }
    }
    Ok(map)
}

pub fn parse_ratio_budget(content: &str) -> Result<HashMap<String, f64>, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 3 && parts[0] == "min_ratio" {
            let name = parts[1].to_string();
            let min_ratio: f64 = parts[2]
                .parse()
                .map_err(|_| format!("invalid ratio limit {}", parts[2]))?;
            map.insert(name, min_ratio);
        }
    }
    Ok(map)
}

pub fn check_bench(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: check-bench <budget-file> <bench-json>".into());
    }
    let budget_file = &args[0];
    let bench_json = &args[1];

    let budget_str =
        fs::read_to_string(budget_file).map_err(|e| format!("reading {}: {}", budget_file, e))?;
    let json_str =
        fs::read_to_string(bench_json).map_err(|e| format!("reading {}: {}", bench_json, e))?;

    let budget = parse_budget(&budget_str)?;
    let ratio_budget = parse_ratio_budget(&budget_str)?;
    let cal_budget = parse_calibration_ratio_budget(&budget_str)?;
    let tail_budget = parse_tail_ratio_budget(&budget_str)?;
    let actuals = parse_bench_results(&json_str)?;
    let metrics = parse_bench_metrics(&json_str)?;

    gate(&budget, &actuals, TRIES, |name| {
        bench_fixtures::run_single(name).map(|r| r.median_us)
    })?;

    let results: Vec<bench_fixtures::BenchResult> = actuals
        .iter()
        .map(|(name, &median_us)| bench_fixtures::BenchResult {
            name: name.clone(),
            median_us,
            p95_us: median_us,
            p99_us: None,
        })
        .collect();
    gate_ratios(&ratio_budget, &results, TRIES, |label| {
        let &(_, simd_k, scalar_k) = bench_fixtures::SIMD_SPEEDUP_PAIRS
            .iter()
            .find(|&&(name, _, _)| name == label)?;
        let simd = bench_fixtures::run_single(simd_k)?;
        let scalar = bench_fixtures::run_single(scalar_k)?;
        (simd.median_us > 0.0).then_some(scalar.median_us / simd.median_us)
    })?;

    gate_tail_ratios(&tail_budget, &metrics, TRIES, remeasure_tail_ratio)?;
    gate_calibration_ratios(&cal_budget, &metrics, TRIES, remeasure_calibration_ratio)
}

/// Compares each budgeted SIMD/scalar speedup ratio (from
/// [`bench_fixtures::simd_speedup_summary`]) against its minimum floor.
///
/// Just like [`gate`], a noisy measurement below the floor is re-measured up
/// to `tries` times before failing.
pub fn gate_ratios(
    ratio_budget: &HashMap<String, f64>,
    first_results: &[bench_fixtures::BenchResult],
    tries: usize,
    mut remeasure: impl FnMut(&str) -> Option<f64>,
) -> Result<(), String> {
    let summary: HashMap<&str, f64> = bench_fixtures::simd_speedup_summary(first_results)
        .into_iter()
        .collect();
    let mut names: Vec<&String> = ratio_budget.keys().collect();
    names.sort();
    for name in names {
        let min_ratio = ratio_budget[name];
        let actual = *summary
            .get(name.as_str())
            .ok_or_else(|| format!("Missing bench speedup pair for {}", name))?;
        let mut seen = vec![actual];
        while seen.last().is_some_and(|r| *r < min_ratio) && seen.len() < tries {
            match remeasure(name) {
                Some(r) => seen.push(r),
                None => break,
            }
        }
        if seen.last().is_some_and(|r| *r < min_ratio) {
            let ratios: Vec<String> = seen.iter().map(|r| format!("{r:.2}x")).collect();
            return Err(if seen.len() == 1 {
                format!(
                    "Benchmark speedup {} was {}, below minimum {:.2}x",
                    name, ratios[0], min_ratio
                )
            } else {
                format!(
                    "Benchmark speedup {} was {} over {} tries, below minimum {:.2}x",
                    name,
                    ratios.join(", "),
                    seen.len(),
                    min_ratio
                )
            });
        }
    }
    Ok(())
}

/// How many times a benchmark may be measured before it is judged over
/// budget: the first run plus two re-measurements.
pub const TRIES: usize = 3;

/// Compares each budgeted benchmark's median against its budget.
///
/// A machine that is busy with other work (the full test suite, a browser)
/// makes timings noisy in one direction only: a run can come out slower than
/// the code really is, never faster. So a benchmark that comes in over budget
/// is measured again with `remeasure`, up to `tries` measurements in all, and
/// passes if any of them is within budget. Code that really got slower is
/// slow every time and still fails. Budgets never change here.
pub fn gate(
    budget: &HashMap<String, f64>,
    first: &HashMap<String, f64>,
    tries: usize,
    mut remeasure: impl FnMut(&str) -> Option<f64>,
) -> Result<(), String> {
    let mut names: Vec<&String> = budget.keys().collect();
    names.sort();
    for name in names {
        let limit = budget[name];
        let actual = *first
            .get(name)
            .ok_or_else(|| format!("Missing bench result for {}", name))?;
        let mut seen = vec![actual];
        while seen.last().is_some_and(|t| *t > limit) && seen.len() < tries {
            match remeasure(name) {
                Some(t) => seen.push(t),
                None => break,
            }
        }
        if seen.last().is_some_and(|t| *t > limit) {
            let times: Vec<String> = seen.iter().map(|t| t.to_string()).collect();
            return Err(if seen.len() == 1 {
                format!(
                    "Benchmark {} took {} us, exceeds budget {} us",
                    name, times[0], limit
                )
            } else {
                format!(
                    "Benchmark {} took {} us over {} tries, exceeds budget {} us",
                    name,
                    times.join(", "),
                    seen.len(),
                    limit
                )
            });
        }
    }
    Ok(())
}

/// Merges fresh native `xtask bench` JSON output with any pre-existing
/// `"kind": "browser-demo"` rows already in `existing_json` so native bench
/// runs do not erase browser-measured demo rows in `site/status/bench.json`.
pub fn merge_native_with_existing_browser_rows(
    native_json: &str,
    existing_json: Option<&str>,
) -> String {
    let Some(existing) = existing_json else {
        return native_json.to_string();
    };
    let browser_objects = crate::browser_bench_parse::extract_browser_demo_json_objects(existing);
    if browser_objects.is_empty() {
        return native_json.to_string();
    }
    let trimmed = native_json.trim_end();
    let Some(prefix) = trimmed.strip_suffix(']') else {
        return native_json.to_string();
    };
    let prefix_trimmed = prefix.trim_end();
    let mut out = String::from(prefix_trimmed);
    let has_native = !prefix_trimmed.ends_with('[');
    for (idx, obj) in browser_objects.iter().enumerate() {
        if has_native || idx > 0 {
            out.push(',');
        }
        out.push('\n');
        out.push_str(obj);
    }
    out.push_str("\n]\n");
    out
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut out = None;
    let mut only: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            i += 1;
            out = args.get(i).cloned();
        } else if args[i] == "--only" {
            i += 1;
            while i < args.len() && !args[i].starts_with("--") {
                only.push(args[i].clone());
                i += 1;
            }
            continue;
        }
        i += 1;
    }

    let results = if only.is_empty() {
        bench_fixtures::run_all()
    } else {
        let mut selected = Vec::with_capacity(only.len());
        for name in &only {
            let res = bench_fixtures::run_single(name)
                .ok_or_else(|| format!("unknown bench fixture: {name}"))?;
            selected.push(res);
        }
        selected
    };
    let json = bench_fixtures::to_json(&results);

    if let Some(path) = out {
        let p = PathBuf::from(path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let existing = fs::read_to_string(&p).ok();
        let merged = merge_native_with_existing_browser_rows(&json, existing.as_deref());
        fs::write(p, merged).map_err(|e| e.to_string())?;
    } else {
        println!("{}", json);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies parsing a standard budget file with comments, empty lines, and valid numbers
    #[test]
    fn test_parse_budget_valid() {
        let content = "\
# reason: some reason
physics_step 50.0

# reason: other
render_frame 16.6
";
        let map = parse_budget(content).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("physics_step"), Some(&50.0));
        assert_eq!(map.get("render_frame"), Some(&16.6));
    }

    /// Verifies parsing fails on malformed numbers
    #[test]
    fn test_parse_budget_invalid_number() {
        let content = "physics_step abc";
        let err = parse_budget(content).unwrap_err();
        assert!(err.contains("invalid limit abc"));
    }

    /// Verifies parsing a typical bench JSON extracts the median values
    #[test]
    fn test_parse_bench_results_valid() {
        let json = r#"[
            {
                "name": "physics_step",
                "medianUs": 42.5,
                "other": 0
            },
            {
                "name": "render_frame",
                "medianUs": 15.0
            }
        ]"#;
        let map = parse_bench_results(json).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("physics_step"), Some(&42.5));
        assert_eq!(map.get("render_frame"), Some(&15.0));
    }

    /// Verifies parsing bench results handles missing medians gracefully
    #[test]
    fn test_parse_bench_results_missing_median() {
        let json = r#"[
            {
                "name": "physics_step"
            }
        ]"#;
        let map = parse_bench_results(json).unwrap();
        assert_eq!(map.len(), 0);
    }

    fn budgets(pairs: &[(&str, f64)]) -> HashMap<String, f64> {
        pairs.iter().map(|(n, v)| (n.to_string(), *v)).collect()
    }

    /// A benchmark that lands just over budget on a busy machine gets measured
    /// again; if the second measurement is within budget, the gate passes.
    /// The budget itself never moves: only the measurement is repeated.
    #[test]
    fn gate_passes_when_a_retry_is_within_budget() {
        let budget = budgets(&[("mesh", 23_000.0)]);
        let first = budgets(&[("mesh", 24_300.0)]);
        let result = gate(&budget, &first, 3, |_| Some(19_000.0));
        assert_eq!(result, Ok(()));
    }

    /// Code that really got slower is slow on every try, so the gate still
    /// fails, and its message lists every measurement so the reader can see
    /// it was not one unlucky run.
    #[test]
    fn gate_fails_when_every_try_is_over_budget() {
        let budget = budgets(&[("mesh", 23_000.0)]);
        let first = budgets(&[("mesh", 30_000.0)]);
        let mut next = [31_000.0, 32_000.0].into_iter();
        let err = gate(&budget, &first, 3, |_| next.next()).unwrap_err();
        assert_eq!(
            err,
            "Benchmark mesh took 30000, 31000, 32000 us over 3 tries, exceeds budget 23000 us"
        );
    }

    /// Only the benchmarks that ran over are measured again; ones already
    /// within budget are left alone, so a retry costs seconds, not a full rerun.
    #[test]
    fn gate_remeasures_only_benchmarks_over_budget() {
        let budget = budgets(&[("ladder", 60_000.0), ("mesh", 23_000.0)]);
        let first = budgets(&[("ladder", 30_000.0), ("mesh", 24_000.0)]);
        let mut asked = Vec::new();
        let result = gate(&budget, &first, 3, |name| {
            asked.push(name.to_string());
            Some(20_000.0)
        });
        assert_eq!(result, Ok(()));
        assert_eq!(asked, ["mesh"]);
    }

    /// A budgeted benchmark with no result at all is an error straight away:
    /// there is nothing to re-measure against a budget nobody ran.
    #[test]
    fn gate_reports_a_missing_result() {
        let budget = budgets(&[("mesh", 23_000.0)]);
        let first = budgets(&[]);
        let err = gate(&budget, &first, 3, |_| Some(1.0)).unwrap_err();
        assert_eq!(err, "Missing bench result for mesh");
    }

    /// Budgets are a ceiling on the median time: a result above the ceiling
    /// is reported with the benchmark's name, its time and its budget.
    #[test]
    fn check_bench_rejects_a_fixture_over_budget() {
        let budget = "ladder_1000_dc 35586.0";
        let json = r#"[
            {
                "name": "ladder_1000_dc",
                "medianUs": 50000.0
            }
        ]"#;

        let budget_map = parse_budget(budget).unwrap();
        let actuals = parse_bench_results(json).unwrap();

        let mut err = None;
        for (name, limit) in budget_map {
            let actual = actuals.get(&name).unwrap();
            if *actual > limit {
                err = Some(format!(
                    "Benchmark {} took {} us, exceeds budget {} us",
                    name, actual, limit
                ));
            }
        }

        assert_eq!(
            err.unwrap(),
            "Benchmark ladder_1000_dc took 50000 us, exceeds budget 35586 us"
        );
    }

    /// Verifies `parse_ratio_budget` reads `min_ratio <name> <floor>` lines
    /// while ignoring plain time-ceiling budgets and comments.
    #[test]
    fn parse_ratio_budget_reads_min_ratio_entries() {
        let content = "\
# time ceiling
ladder_1000_dc 60000
# ratio floor
min_ratio wood_512_simd_speedup 1.6
min_ratio poisson_64_cubed_simd_speedup 1.4
";
        let time = parse_budget(content).unwrap();
        assert_eq!(time.len(), 1);
        assert_eq!(time.get("ladder_1000_dc"), Some(&60000.0));

        let ratios = parse_ratio_budget(content).unwrap();
        assert_eq!(ratios.len(), 2);
        assert_eq!(ratios.get("wood_512_simd_speedup"), Some(&1.6));
        assert_eq!(ratios.get("poisson_64_cubed_simd_speedup"), Some(&1.4));

        assert!(parse_ratio_budget("min_ratio wood_512_simd_speedup nope").is_err());
    }

    /// Verifies `gate_ratios` passes above floor, retries a noisy dip, rejects
    /// persistent regressions, and reports missing SIMD/scalar pairs.
    #[test]
    fn gate_ratios_enforces_minimum_simd_speedups() {
        let budget = budgets(&[("wood_512_simd_speedup", 1.6)]);
        let results = vec![
            bench_fixtures::BenchResult {
                name: "wood_512_generation_time".into(),
                median_us: 100.0,
                p95_us: 110.0,
                ..Default::default()
            },
            bench_fixtures::BenchResult {
                name: "wood_512_scalar".into(),
                median_us: 200.0,
                p95_us: 210.0,
                ..Default::default()
            },
        ];
        assert_eq!(gate_ratios(&budget, &results, 3, |_| Some(1.0)), Ok(()));

        let slow = vec![
            bench_fixtures::BenchResult {
                name: "wood_512_generation_time".into(),
                median_us: 100.0,
                p95_us: 110.0,
                ..Default::default()
            },
            bench_fixtures::BenchResult {
                name: "wood_512_scalar".into(),
                median_us: 150.0,
                p95_us: 160.0,
                ..Default::default()
            },
        ];
        // Recovers on retry.
        assert_eq!(gate_ratios(&budget, &slow, 3, |_| Some(1.8)), Ok(()));
        // Fails when every try is below minimum.
        let mut tries = [1.45, 1.50].into_iter();
        let err = gate_ratios(&budget, &slow, 3, |_| tries.next()).unwrap_err();
        assert_eq!(
            err,
            "Benchmark speedup wood_512_simd_speedup was 1.50x, 1.45x, 1.50x over 3 tries, below minimum 1.60x"
        );
        // Missing pair errors immediately.
        let missing = gate_ratios(&budget, &[], 3, |_| Some(2.0)).unwrap_err();
        assert_eq!(
            missing,
            "Missing bench speedup pair for wood_512_simd_speedup"
        );
    }

    /// Verifies `merge_native_with_existing_browser_rows` preserves existing
    /// browser-demo entries when native `xtask bench --out` rewrites `bench.json`.
    #[test]
    fn merge_native_with_existing_browser_rows_preserves_browser_demos() {
        let native =
            "[\n  { \"name\": \"ladder_1000_dc\", \"medianUs\": 20000, \"p95Us\": 21000 }\n]\n";
        let existing = r#"[
  { "name": "old_native", "medianUs": 10, "p95Us": 12 },
  { "kind": "browser-demo", "slug": "sea", "variant": "scalar", "name": "sea", "medianUs": 5000, "p95Us": 6000, "stepP50": 1.2, "ratio": 1.1 }
]"#;
        let merged = merge_native_with_existing_browser_rows(native, Some(existing));
        assert!(merged.contains("ladder_1000_dc"), "{merged}");
        assert!(!merged.contains("old_native"), "{merged}");
        assert!(merged.contains("\"kind\": \"browser-demo\""), "{merged}");
        assert!(merged.contains("\"slug\": \"sea\""), "{merged}");
        assert_eq!(
            merge_native_with_existing_browser_rows(native, None),
            native
        );
    }
}
