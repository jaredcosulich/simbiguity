//! Metric-specific tail (`max_tail_ratio`) and calibration-workload
//! (`max_cal_ratio`) budget parsing and gating for `xtask check-bench`.

use std::collections::HashMap;

use crate::bench_fixtures;
use crate::browser_bench_parse::{json_f64_field, json_string_field, split_json_objects};

/// Timing statistic targeted by a ratio budget directive (`median`, `p95`, or `p99`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BenchMetric {
    Median,
    P95,
    P99,
}

impl BenchMetric {
    /// Parses a metric name (`median`, `p95`, or `p99`).
    pub fn parse(token: &str) -> Result<Self, String> {
        match token {
            "median" => Ok(Self::Median),
            "p95" => Ok(Self::P95),
            "p99" => Ok(Self::P99),
            other => Err(format!("invalid bench metric `{other}`")),
        }
    }

    /// Canonical label used in budget files and error messages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Median => "median",
            Self::P95 => "p95",
            Self::P99 => "p99",
        }
    }
}

/// Measured timing metrics extracted for one benchmark entry from `bench.json`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BenchMetrics {
    pub median_us: f64,
    pub p95_us: Option<f64>,
    pub p99_us: Option<f64>,
}

impl BenchMetrics {
    /// Returns the measured duration in microseconds for `metric`, if present.
    pub fn get(self, metric: BenchMetric) -> Option<f64> {
        match metric {
            BenchMetric::Median => Some(self.median_us),
            BenchMetric::P95 => self.p95_us,
            BenchMetric::P99 => self.p99_us,
        }
    }

    /// Converts a freshly executed [`bench_fixtures::BenchResult`] into [`BenchMetrics`].
    pub fn from_result(r: &bench_fixtures::BenchResult) -> Self {
        Self {
            median_us: r.median_us,
            p95_us: Some(r.p95_us),
            p99_us: r.p99_us,
        }
    }
}

/// One metric-specific ratio ceiling parsed from `site/bench-budget.txt`.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricRatioBudget {
    pub name: String,
    pub metric: BenchMetric,
    pub limit: f64,
}

/// Extracts `medianUs`, optional `p95Us`, and optional `p99Us` for every
/// non-browser benchmark object in `json`.
pub fn parse_bench_metrics(json: &str) -> Result<HashMap<String, BenchMetrics>, String> {
    let mut map = HashMap::new();
    for obj in split_json_objects(json) {
        if json_string_field(obj, "kind").is_some() {
            continue;
        }
        let Some(name) = json_string_field(obj, "name") else {
            continue;
        };
        let Some(median_us) = json_f64_field(obj, "medianUs") else {
            continue;
        };
        let p95_us = json_f64_field(obj, "p95Us");
        let p99_us = json_f64_field(obj, "p99Us");
        map.insert(
            name,
            BenchMetrics {
                median_us,
                p95_us,
                p99_us,
            },
        );
    }
    Ok(map)
}

fn parse_metric_ratio_lines(
    content: &str,
    directive: &str,
    allow_median: bool,
) -> Result<Vec<MetricRatioBudget>, String> {
    let mut budgets = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.first().copied() != Some(directive) {
            continue;
        }
        if parts.len() != 4 {
            return Err(format!("malformed {directive} line: `{trimmed}`"));
        }
        let metric = BenchMetric::parse(parts[2])?;
        if !allow_median && metric == BenchMetric::Median {
            return Err(format!(
                "{directive} requires tail metric `p95` or `p99`, got `median` for {}",
                parts[1]
            ));
        }
        let limit: f64 = parts[3]
            .parse()
            .map_err(|_| format!("invalid {directive} limit `{}` for {}", parts[3], parts[1]))?;
        if !(limit.is_finite() && limit > 0.0) {
            return Err(format!(
                "{directive} limit for {} must be finite and positive, got {limit}",
                parts[1]
            ));
        }
        budgets.push(MetricRatioBudget {
            name: parts[1].to_string(),
            metric,
            limit,
        });
    }
    budgets.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.metric.cmp(&b.metric)));
    Ok(budgets)
}

/// Parses `max_cal_ratio <name> <median|p95|p99> <limit>` ceilings against
/// [`bench_fixtures::CALIBRATION_WORK_LOOP_NAME`].
pub fn parse_calibration_ratio_budget(content: &str) -> Result<Vec<MetricRatioBudget>, String> {
    parse_metric_ratio_lines(content, "max_cal_ratio", true)
}

/// Parses `max_tail_ratio <name> <p95|p99> <limit>` ceilings measuring
/// `<metric> / median` within the same benchmark.
pub fn parse_tail_ratio_budget(content: &str) -> Result<Vec<MetricRatioBudget>, String> {
    parse_metric_ratio_lines(content, "max_tail_ratio", false)
}

fn lookup_metric_value<'a>(
    metrics: &'a HashMap<String, BenchMetrics>,
    entry: &MetricRatioBudget,
) -> Result<(&'a BenchMetrics, f64), String> {
    let actual_metrics = metrics
        .get(&entry.name)
        .ok_or_else(|| format!("Missing bench result for {}", entry.name))?;
    let value = actual_metrics.get(entry.metric).ok_or_else(|| {
        format!(
            "Missing {} metric for bench result {}",
            entry.metric.as_str(),
            entry.name
        )
    })?;
    Ok((actual_metrics, value))
}

fn enforce_max_ratio_entry(
    entry: &MetricRatioBudget,
    initial_ratio: f64,
    denominator_label: &str,
    directive: &str,
    attempts: usize,
    remeasure: &mut impl FnMut(&str, BenchMetric) -> Option<f64>,
) -> Result<(), String> {
    let mut seen = vec![initial_ratio];
    while seen.last().is_some_and(|r| *r > entry.limit) && seen.len() < attempts {
        match remeasure(&entry.name, entry.metric) {
            Some(r) if r.is_finite() && r > 0.0 => seen.push(r),
            _ => break,
        }
    }
    if seen.last().is_some_and(|r| *r > entry.limit) {
        let formatted: Vec<String> = seen.iter().map(|r| format!("{r:.3}x")).collect();
        return Err(if seen.len() == 1 {
            format!(
                "Benchmark {} {} / {} was {}, exceeds {} budget {:.3}x",
                entry.name,
                entry.metric.as_str(),
                denominator_label,
                formatted[0],
                directive,
                entry.limit
            )
        } else {
            format!(
                "Benchmark {} {} / {} was {} over {} tries, exceeds {} budget {:.3}x",
                entry.name,
                entry.metric.as_str(),
                denominator_label,
                formatted.join(", "),
                seen.len(),
                directive,
                entry.limit
            )
        });
    }
    Ok(())
}

/// Compares each budgeted `<metric> / median` tail ratio (`max_tail_ratio`)
/// against its ceiling, retrying noisy measurements up to `tries` times.
pub fn gate_tail_ratios(
    tail_budgets: &[MetricRatioBudget],
    metrics: &HashMap<String, BenchMetrics>,
    tries: usize,
    mut remeasure: impl FnMut(&str, BenchMetric) -> Option<f64>,
) -> Result<(), String> {
    let attempts = tries.max(1);
    for entry in tail_budgets {
        let (actual_metrics, value) = lookup_metric_value(metrics, entry)?;
        if !(actual_metrics.median_us.is_finite() && actual_metrics.median_us > 0.0) {
            return Err(format!(
                "Invalid medianUs {} for bench result {}",
                actual_metrics.median_us, entry.name
            ));
        }
        let initial_ratio = value / actual_metrics.median_us;
        enforce_max_ratio_entry(
            entry,
            initial_ratio,
            "median",
            "max_tail_ratio",
            attempts,
            &mut remeasure,
        )?;
    }
    Ok(())
}

/// Compares each budgeted `<metric> / calibration_work_loop` ratio
/// (`max_cal_ratio`) against its machine-independent ceiling, retrying noisy
/// spikes up to `tries` times using same-run re-measurements.
pub fn gate_calibration_ratios(
    cal_budgets: &[MetricRatioBudget],
    metrics: &HashMap<String, BenchMetrics>,
    tries: usize,
    mut remeasure: impl FnMut(&str, BenchMetric) -> Option<f64>,
) -> Result<(), String> {
    if cal_budgets.is_empty() {
        return Ok(());
    }
    let cal_metrics = metrics
        .get(bench_fixtures::CALIBRATION_WORK_LOOP_NAME)
        .ok_or_else(|| {
            format!(
                "Missing calibration workload result `{}`",
                bench_fixtures::CALIBRATION_WORK_LOOP_NAME
            )
        })?;
    if !(cal_metrics.median_us.is_finite() && cal_metrics.median_us > 0.0) {
        return Err(format!(
            "Invalid calibration workload medianUs: {}",
            cal_metrics.median_us
        ));
    }
    let attempts = tries.max(1);
    for entry in cal_budgets {
        let (_, value) = lookup_metric_value(metrics, entry)?;
        let initial_ratio = crate::walk_path::calibration_ratio(value, cal_metrics.median_us);
        enforce_max_ratio_entry(
            entry,
            initial_ratio,
            "calibration",
            "max_cal_ratio",
            attempts,
            &mut remeasure,
        )?;
    }
    Ok(())
}

/// Re-runs one fixture and returns its `<metric> / median` ratio for
/// [`gate_tail_ratios`] retries.
pub fn remeasure_tail_ratio(name: &str, metric: BenchMetric) -> Option<f64> {
    let res = bench_fixtures::run_single(name)?;
    let m = BenchMetrics::from_result(&res);
    let value = m.get(metric)?;
    (m.median_us > 0.0).then_some(value / m.median_us)
}

/// Re-runs one fixture and the calibration workload in the same pass, returning
/// `<metric> / calibration_median` for [`gate_calibration_ratios`] retries.
pub fn remeasure_calibration_ratio(name: &str, metric: BenchMetric) -> Option<f64> {
    let res = bench_fixtures::run_single(name)?;
    let cal = bench_fixtures::run_single(bench_fixtures::CALIBRATION_WORK_LOOP_NAME)?;
    let m = BenchMetrics::from_result(&res);
    let value = m.get(metric)?;
    (cal.median_us > 0.0).then_some(value / cal.median_us)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_metrics(
        entries: &[(&str, f64, Option<f64>, Option<f64>)],
    ) -> HashMap<String, BenchMetrics> {
        entries
            .iter()
            .map(|&(name, median_us, p95_us, p99_us)| {
                (
                    name.to_string(),
                    BenchMetrics {
                        median_us,
                        p95_us,
                        p99_us,
                    },
                )
            })
            .collect()
    }

    /// Verifies `BenchMetric::parse` and `as_str` round-trip all supported
    /// metric names and reject unknown tokens with a clear error.
    #[test]
    fn bench_metric_parse_and_as_str_round_trip() {
        for (token, expected) in [
            ("median", BenchMetric::Median),
            ("p95", BenchMetric::P95),
            ("p99", BenchMetric::P99),
        ] {
            let parsed = BenchMetric::parse(token).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), token);
        }
        let err = BenchMetric::parse("p90").unwrap_err();
        assert!(err.contains("p90"), "{err}");
        assert!(BenchMetric::parse("").is_err());
    }

    /// Verifies `BenchMetrics::get` and `from_result` preserve median, p95, and
    /// optional p99 durations without fabricating missing percentiles.
    #[test]
    fn bench_metrics_get_and_from_result_map_fields() {
        let with_p99 = bench_fixtures::BenchResult {
            name: "smooth".into(),
            median_us: 80.0,
            p95_us: 90.0,
            p99_us: Some(100.0),
        };
        let m = BenchMetrics::from_result(&with_p99);
        assert_eq!(m.get(BenchMetric::Median), Some(80.0));
        assert_eq!(m.get(BenchMetric::P95), Some(90.0));
        assert_eq!(m.get(BenchMetric::P99), Some(100.0));

        let without_p99 = bench_fixtures::BenchResult {
            name: "plain".into(),
            median_us: 50.0,
            p95_us: 55.0,
            p99_us: None,
        };
        let m2 = BenchMetrics::from_result(&without_p99);
        assert_eq!(m2.get(BenchMetric::P99), None);
        assert_eq!(m2.get(BenchMetric::P95), Some(55.0));
    }

    /// Verifies `parse_bench_metrics` extracts medianUs, p95Us, and optional
    /// p99Us from native rows while skipping browser-demo and incomplete rows.
    #[test]
    fn parse_bench_metrics_extracts_native_entries_and_skips_browser_rows() {
        let json = r#"[
  { "name": "calibration_work_loop", "medianUs": 250.5, "p95Us": 260.0 },
  { "name": "smoothness_walk_path_frame", "medianUs": 86.6, "p95Us": 88.1, "p99Us": 91.9 },
  { "kind": "browser-demo", "slug": "smoothness", "name": "smoothness", "medianUs": 1000.0, "p95Us": 1200.0 },
  { "name": "incomplete_entry" },
  { "medianUs": 12.0 }
]"#;
        let map = parse_bench_metrics(json).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get("calibration_work_loop"),
            Some(&BenchMetrics {
                median_us: 250.5,
                p95_us: Some(260.0),
                p99_us: None,
            })
        );
        assert_eq!(
            map.get("smoothness_walk_path_frame"),
            Some(&BenchMetrics {
                median_us: 86.6,
                p95_us: Some(88.1),
                p99_us: Some(91.9),
            })
        );
        assert!(!map.contains_key("smoothness"));
        assert!(parse_bench_metrics("[]").unwrap().is_empty());
    }

    /// Verifies `parse_tail_ratio_budget` parses sorted `max_tail_ratio` lines,
    /// ignores unrelated directives, and rejects `median`, bad arity, and
    /// non-positive limits.
    #[test]
    fn parse_tail_ratio_budget_validates_directives_metrics_and_limits() {
        let content = "\
# comment
ladder_1000_dc 60000
min_ratio wood_512_simd_speedup 1.6
max_cal_ratio smoothness_walk_path_frame p95 1.5
max_tail_ratio smoothness_walk_path_frame p99 1.5
max_tail_ratio smoothness_walk_path_frame p95 1.4
";
        let budgets = parse_tail_ratio_budget(content).unwrap();
        assert_eq!(
            budgets,
            vec![
                MetricRatioBudget {
                    name: "smoothness_walk_path_frame".into(),
                    metric: BenchMetric::P95,
                    limit: 1.4,
                },
                MetricRatioBudget {
                    name: "smoothness_walk_path_frame".into(),
                    metric: BenchMetric::P99,
                    limit: 1.5,
                },
            ]
        );
        assert!(parse_tail_ratio_budget("max_tail_ratio foo median 1.4")
            .unwrap_err()
            .contains("tail metric"));
        assert!(parse_tail_ratio_budget("max_tail_ratio foo p95")
            .unwrap_err()
            .contains("malformed"));
        assert!(parse_tail_ratio_budget("max_tail_ratio foo p95 nope")
            .unwrap_err()
            .contains("invalid"));
        assert!(parse_tail_ratio_budget("max_tail_ratio foo p95 0.0")
            .unwrap_err()
            .contains("finite and positive"));
        assert!(parse_tail_ratio_budget("max_tail_ratio foo p95 -1.2").is_err());
        assert!(parse_tail_ratio_budget("max_tail_ratio foo p95 NaN").is_err());
    }

    /// Verifies `parse_calibration_ratio_budget` accepts `median`, `p95`, and
    /// `p99` ceilings sorted deterministically and rejects malformed lines.
    #[test]
    fn parse_calibration_ratio_budget_validates_directives_metrics_and_limits() {
        let content = "\
max_tail_ratio smoothness_walk_path_frame p95 1.4
max_cal_ratio smoothness_walk_path_frame p99 2.0
max_cal_ratio smoothness_walk_path_frame median 1.0
max_cal_ratio smoothness_walk_path_frame p95 1.5
";
        let budgets = parse_calibration_ratio_budget(content).unwrap();
        assert_eq!(budgets.len(), 3);
        assert_eq!(budgets[0].metric, BenchMetric::Median);
        assert_eq!(budgets[1].metric, BenchMetric::P95);
        assert_eq!(budgets[2].metric, BenchMetric::P99);

        assert!(parse_calibration_ratio_budget("max_cal_ratio foo p50 1.5").is_err());
        assert!(parse_calibration_ratio_budget("max_cal_ratio foo p95 1.5 extra").is_err());
        assert!(parse_calibration_ratio_budget("max_cal_ratio foo p95 -0.5").is_err());
        assert!(parse_calibration_ratio_budget("max_cal_ratio foo p95 inf").is_err());
    }

    /// Verifies `gate_tail_ratios` passes within budget, recovers on retry,
    /// reports persistent failures across tries, and rejects missing or
    /// non-positive metrics.
    #[test]
    fn gate_tail_ratios_enforces_ceilings_retries_and_errors() {
        let budgets = vec![
            MetricRatioBudget {
                name: "smooth".into(),
                metric: BenchMetric::P95,
                limit: 1.4,
            },
            MetricRatioBudget {
                name: "smooth".into(),
                metric: BenchMetric::P99,
                limit: 1.5,
            },
        ];
        let good = sample_metrics(&[("smooth", 100.0, Some(120.0), Some(140.0))]);
        assert_eq!(gate_tail_ratios(&budgets, &good, 3, |_, _| None), Ok(()));

        // Recovers on retry when the initial p99 tail spiked.
        let spiky = sample_metrics(&[("smooth", 100.0, Some(120.0), Some(180.0))]);
        let mut called = Vec::new();
        assert_eq!(
            gate_tail_ratios(&budgets, &spiky, 3, |name, metric| {
                called.push((name.to_string(), metric));
                Some(1.25)
            }),
            Ok(())
        );
        assert_eq!(called, vec![("smooth".to_string(), BenchMetric::P99)]);

        // Persistent regression formats every try cleanly.
        let mut retries = [1.7, 1.65].into_iter();
        let err = gate_tail_ratios(&budgets, &spiky, 3, |_, _| retries.next()).unwrap_err();
        assert_eq!(
            err,
            "Benchmark smooth p99 / median was 1.800x, 1.700x, 1.650x over 3 tries, exceeds max_tail_ratio budget 1.500x"
        );

        // Single-try failure (tries=1) uses the singular message.
        let single_err = gate_tail_ratios(&budgets, &spiky, 1, |_, _| Some(1.0)).unwrap_err();
        assert_eq!(
            single_err,
            "Benchmark smooth p99 / median was 1.800x, exceeds max_tail_ratio budget 1.500x"
        );

        // Missing benchmark, missing p99 metric, and non-positive median error cleanly.
        let empty = sample_metrics(&[]);
        assert!(gate_tail_ratios(&budgets, &empty, 3, |_, _| None)
            .unwrap_err()
            .contains("Missing bench result"));
        let no_p99 = sample_metrics(&[("smooth", 100.0, Some(120.0), None)]);
        assert!(gate_tail_ratios(&budgets, &no_p99, 3, |_, _| None)
            .unwrap_err()
            .contains("Missing p99 metric"));
        let zero_med = sample_metrics(&[("smooth", 0.0, Some(120.0), Some(140.0))]);
        assert!(gate_tail_ratios(&budgets, &zero_med, 3, |_, _| None)
            .unwrap_err()
            .contains("Invalid medianUs"));
    }

    /// Verifies `gate_calibration_ratios` enforces machine-independent ceilings
    /// against `calibration_work_loop`, supports retries, and handles missing or
    /// invalid calibration entries.
    #[test]
    fn gate_calibration_ratios_enforces_ceilings_retries_and_errors() {
        // Empty budget list passes even if no calibration row is present.
        let empty = sample_metrics(&[]);
        assert_eq!(gate_calibration_ratios(&[], &empty, 3, |_, _| None), Ok(()));

        let budgets = vec![
            MetricRatioBudget {
                name: "smooth".into(),
                metric: BenchMetric::P95,
                limit: 1.5,
            },
            MetricRatioBudget {
                name: "smooth".into(),
                metric: BenchMetric::P99,
                limit: 2.0,
            },
        ];

        // Missing calibration row errors immediately.
        let no_cal = sample_metrics(&[("smooth", 100.0, Some(120.0), Some(140.0))]);
        assert!(gate_calibration_ratios(&budgets, &no_cal, 3, |_, _| None)
            .unwrap_err()
            .contains(bench_fixtures::CALIBRATION_WORK_LOOP_NAME));

        // Zero calibration median errors immediately.
        let bad_cal = sample_metrics(&[
            (
                bench_fixtures::CALIBRATION_WORK_LOOP_NAME,
                0.0,
                Some(0.0),
                None,
            ),
            ("smooth", 100.0, Some(120.0), Some(140.0)),
        ]);
        assert!(gate_calibration_ratios(&budgets, &bad_cal, 3, |_, _| None)
            .unwrap_err()
            .contains("Invalid calibration workload medianUs"));

        // Passing metrics succeed without invoking remeasure.
        let ok = sample_metrics(&[
            (
                bench_fixtures::CALIBRATION_WORK_LOOP_NAME,
                200.0,
                Some(210.0),
                None,
            ),
            ("smooth", 80.0, Some(100.0), Some(120.0)),
        ]);
        assert_eq!(
            gate_calibration_ratios(&budgets, &ok, 3, |_, _| panic!("should not remeasure")),
            Ok(())
        );

        // Noisy spike recovers on retry.
        let slow = sample_metrics(&[
            (
                bench_fixtures::CALIBRATION_WORK_LOOP_NAME,
                100.0,
                Some(105.0),
                None,
            ),
            ("smooth", 100.0, Some(180.0), Some(190.0)),
        ]);
        assert_eq!(
            gate_calibration_ratios(&budgets, &slow, 3, |_, _| Some(1.2)),
            Ok(())
        );

        // Persistent failure lists every try; invalid retry stops retrying.
        let mut retries = [1.75, f64::NAN].into_iter();
        let err = gate_calibration_ratios(&budgets, &slow, 3, |_, _| retries.next()).unwrap_err();
        assert_eq!(
            err,
            "Benchmark smooth p95 / calibration was 1.800x, 1.750x over 2 tries, exceeds max_cal_ratio budget 1.500x"
        );
    }

    /// Verifies `remeasure_tail_ratio` and `remeasure_calibration_ratio` return
    /// `None` for unknown benchmark fixture names instead of panicking.
    #[test]
    fn remeasure_helpers_return_none_for_unknown_fixture() {
        assert_eq!(
            remeasure_tail_ratio("nonexistent_fixture", BenchMetric::P95),
            None
        );
        assert_eq!(
            remeasure_calibration_ratio("nonexistent_fixture", BenchMetric::P99),
            None
        );
    }
}
