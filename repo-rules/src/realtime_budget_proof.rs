//! Parser and verifier for the 10-run real-time budget proof report
//! (`docs/realtime-budget-10-run-proof.md`), pinning the acceptance metric
//! `timing_failures_in_10_runs == 0` against the six unloosened real-time
//! frame/step budgets.

/// Repo-relative path to the recorded 10-run proof report.
pub const TEN_RUN_PROOF_PATH: &str = "docs/realtime-budget-10-run-proof.md";

/// Unloosened real-time millisecond budgets for every
/// `#[ignore = "realtime_budget"]` test in the workspace.
pub const REALTIME_BUDGET_LIMITS_MS: &[(&str, f64)] = &[
    ("flagship_room_frame_time", 16.7),
    ("flagship_room_frame_time_with_new_props", 16.7),
    ("gi_frame_cost", 250.0),
    ("ten_room_house_frame_time", 10.0),
    ("realistic_house_frame_time", 16.7),
    ("photo_step_respects_time_budget", 16.0),
];

/// Parses the per-run table rows (`| Run N | parallel/loaded | PASS/FAIL | PASS/FAIL |`)
/// from a proof report, returning `(parallel_runs, loaded_runs, failed_runs)`.
pub fn parse_run_outcomes(report: &str) -> Result<(usize, usize, usize), String> {
    let mut parallel_runs = 0;
    let mut loaded_runs = 0;
    let mut failed_runs = 0;

    for raw in report.lines() {
        let line = raw.trim();
        if !line.starts_with("| Run ") {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.get(1) == Some(&"Run") {
            continue;
        }
        if cols.len() < 6 {
            return Err(format!("malformed run row: {line}"));
        }
        let mode = cols[2];
        let suite = cols[3];
        let serial = cols[4];
        match mode {
            "parallel" => parallel_runs += 1,
            "loaded" => loaded_runs += 1,
            other => return Err(format!("unknown run mode '{other}' in row: {line}")),
        }
        let suite_ok = parse_pass_fail(suite, line)?;
        let serial_ok = parse_pass_fail(serial, line)?;
        if !suite_ok || !serial_ok {
            failed_runs += 1;
        }
    }

    Ok((parallel_runs, loaded_runs, failed_runs))
}

fn parse_pass_fail(token: &str, line: &str) -> Result<bool, String> {
    match token {
        "PASS" => Ok(true),
        "FAIL" => Ok(false),
        other => Err(format!(
            "expected PASS or FAIL, got '{other}' in row: {line}"
        )),
    }
}

/// Parses worst-measured budget rows of the form
/// ``| `test_name` | 0.477 ms | <= 16.7 ms |`` from a proof report.
pub fn parse_worst_budgets(report: &str) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    for raw in report.lines() {
        let line = raw.trim();
        if !line.starts_with("| `") {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.len() < 4 {
            continue;
        }
        let Some(name) = cols[1].strip_prefix('`').and_then(|s| s.strip_suffix('`')) else {
            continue;
        };
        let Some(ms_str) = cols[2].strip_suffix(" ms") else {
            continue;
        };
        let ms: f64 = ms_str
            .trim()
            .parse()
            .map_err(|e| format!("invalid ms value '{}' for '{name}': {e}", cols[2]))?;
        if !ms.is_finite() || ms <= 0.0 {
            return Err(format!(
                "non-positive or non-finite ms value for '{name}': {ms}"
            ));
        }
        out.push((name.to_string(), ms));
    }
    Ok(out)
}

/// Verifies that `report` records at least 5 parallel runs, at least 5 loaded
/// runs, and a measured worst value for every entry in
/// [`REALTIME_BUDGET_LIMITS_MS`], returning the total count of failed runs plus
/// over-budget worst measurements.
pub fn count_timing_failures_in_ten_run_proof(report: &str) -> Result<usize, String> {
    let (parallel_runs, loaded_runs, failed_runs) = parse_run_outcomes(report)?;
    if parallel_runs < 5 || loaded_runs < 5 {
        return Err(format!(
            "proof report must record at least 5 parallel and 5 loaded runs (found {parallel_runs} parallel, {loaded_runs} loaded)"
        ));
    }

    let measured = parse_worst_budgets(report)?;
    let mut over_budget = 0;
    for &(name, limit_ms) in REALTIME_BUDGET_LIMITS_MS {
        let Some((_, worst_ms)) = measured.iter().find(|(n, _)| n == name) else {
            return Err(format!(
                "proof report is missing worst measured value for '{name}'"
            ));
        };
        if *worst_ms > limit_ms {
            over_budget += 1;
        }
    }

    Ok(failed_runs + over_budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_passing_report() -> String {
        let mut s = String::from("| Run | Mode | Suite | Serial |\n|---|---|---|---|\n");
        for i in 1..=5 {
            s.push_str(&format!("| Run {i} | parallel | PASS | PASS |\n"));
        }
        for i in 6..=10 {
            s.push_str(&format!("| Run {i} | loaded | PASS | PASS |\n"));
        }
        s.push_str("| `flagship_room_frame_time` | 0.500 ms | <= 16.7 ms |\n");
        s.push_str("| `flagship_room_frame_time_with_new_props` | 0.600 ms | <= 16.7 ms |\n");
        s.push_str("| `gi_frame_cost` | 9.000 ms | < 250.0 ms |\n");
        s.push_str("| `ten_room_house_frame_time` | 0.550 ms | <= 10.0 ms |\n");
        s.push_str("| `realistic_house_frame_time` | 0.520 ms | <= 16.7 ms |\n");
        s.push_str("| `photo_step_respects_time_budget` | 8.200 ms | <= 16.0 ms |\n");
        s
    }

    /// `parse_run_outcomes` tallies parallel, loaded, and failed runs and
    /// rejects unknown modes or non-PASS/FAIL statuses.
    #[test]
    fn parse_run_outcomes_tallies_modes_and_rejects_malformed_rows() {
        let report = sample_passing_report();
        assert_eq!(parse_run_outcomes(&report), Ok((5, 5, 0)));

        let with_fail = report.replace(
            "| Run 7 | loaded | PASS | PASS |",
            "| Run 7 | loaded | PASS | FAIL |",
        );
        assert_eq!(parse_run_outcomes(&with_fail), Ok((5, 5, 1)));

        assert!(parse_run_outcomes("| Run 1 | unknown | PASS | PASS |\n").is_err());
        assert!(parse_run_outcomes("| Run 1 | parallel | MAYBE | PASS |\n").is_err());
        assert!(parse_run_outcomes("| Run 1 | parallel |\n").is_err());
    }

    /// `parse_worst_budgets` extracts positive millisecond measurements and
    /// rejects invalid or non-positive values.
    #[test]
    fn parse_worst_budgets_parses_ms_rows_and_rejects_bad_numbers() {
        let parsed = parse_worst_budgets(&sample_passing_report()).unwrap();
        assert_eq!(parsed.len(), 6);
        assert_eq!(parsed[0], ("flagship_room_frame_time".to_string(), 0.5));
        assert!(parse_worst_budgets("| `gi_frame_cost` | 0.0 ms | < 250.0 ms |\n").is_err());
        assert!(parse_worst_budgets("| `gi_frame_cost` | nope ms | < 250.0 ms |\n").is_err());
    }

    /// `count_timing_failures_in_ten_run_proof` returns 0 only when all 10
    /// runs pass and all 6 budgets stay within their unloosened limits,
    /// returning nonzero on run failures or budget overruns and `Err` on
    /// incomplete reports.
    #[test]
    fn count_timing_failures_detects_run_failures_overruns_and_missing_data() {
        let ok = sample_passing_report();
        assert_eq!(count_timing_failures_in_ten_run_proof(&ok), Ok(0));

        let failed_run = ok.replace(
            "| Run 3 | parallel | PASS | PASS |",
            "| Run 3 | parallel | FAIL | PASS |",
        );
        assert_eq!(count_timing_failures_in_ten_run_proof(&failed_run), Ok(1));

        let over_budget = ok.replace(
            "| `ten_room_house_frame_time` | 0.550 ms |",
            "| `ten_room_house_frame_time` | 10.500 ms |",
        );
        assert_eq!(count_timing_failures_in_ten_run_proof(&over_budget), Ok(1));

        let missing_budget = ok.replace("| `gi_frame_cost` | 9.000 ms | < 250.0 ms |\n", "");
        assert!(count_timing_failures_in_ten_run_proof(&missing_budget).is_err());

        let too_few_runs = ok.replace("| Run 10 | loaded | PASS | PASS |\n", "");
        assert!(count_timing_failures_in_ten_run_proof(&too_few_runs).is_err());
    }
}
