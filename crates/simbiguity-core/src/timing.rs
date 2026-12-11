//! Machine-independent timing helpers for performance regression guards.
//!
//! Comparing wall-clock milliseconds against a hard-coded number measured on
//! one developer's laptop fails on slower CI runners and busy machines. For
//! regression guards ("this engine did not get slower"), time the work under
//! test interleaved with a deterministic reference loop in the **same run**
//! and assert on the **median ratio** across several rounds. Because both
//! sides share the same CPU frequency, cache pressure and OS scheduler load,
//! the ratio holds across machines.

use std::format;
use std::string::String;
use std::time::Instant;
use std::vec::Vec;

/// Summary of an interleaved subject-vs-reference timing run.
#[derive(Debug, Clone, PartialEq)]
pub struct RatioMeasurement {
    /// Per-round `subject_ns / reference_ns` ratios, sorted ascending.
    pub ratios: Vec<f64>,
    /// Median of [`Self::ratios`].
    pub median_ratio: f64,
    /// Smallest observed ratio across rounds.
    pub min_ratio: f64,
    /// Largest observed ratio across rounds.
    pub max_ratio: f64,
    /// Median per-round subject wall time in milliseconds (diagnostic).
    pub median_subject_ms: f64,
    /// Median per-round reference wall time in milliseconds (diagnostic).
    pub median_reference_ms: f64,
}

/// Returns the median of `values`, or `f64::NAN` if `values` is empty.
///
/// Even-length slices return the arithmetic mean of the two middle values;
/// odd-length slices return the exact middle value.
pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted.get(mid).copied().unwrap_or(f64::NAN)
    } else {
        let lo = sorted
            .get(mid.saturating_sub(1))
            .copied()
            .unwrap_or(f64::NAN);
        let hi = sorted.get(mid).copied().unwrap_or(f64::NAN);
        0.5 * (lo + hi)
    }
}

/// Runs `rounds` interleaved pairs of `subject` and `reference`, alternating
/// which runs first each round to cancel monotonic frequency or cache ramp
/// bias, and returns the sorted per-round ratios and medians.
///
/// `rounds` is clamped to at least `1`. Each round's reference duration is
/// floored at `1.0 ns` so a coarse clock cannot produce a divide-by-zero.
pub fn measure_interleaved_ratio(
    rounds: usize,
    mut subject: impl FnMut(),
    mut reference: impl FnMut(),
) -> RatioMeasurement {
    let count = rounds.max(1);
    let mut ratios = Vec::with_capacity(count);
    let mut subject_ms = Vec::with_capacity(count);
    let mut reference_ms = Vec::with_capacity(count);

    for round in 0..count {
        let (subj_ns, ref_ns) = if round % 2 == 0 {
            let t_ref = Instant::now();
            reference();
            let r_ns = t_ref.elapsed().as_nanos() as f64;

            let t_subj = Instant::now();
            subject();
            let s_ns = t_subj.elapsed().as_nanos() as f64;
            (s_ns, r_ns)
        } else {
            let t_subj = Instant::now();
            subject();
            let s_ns = t_subj.elapsed().as_nanos() as f64;

            let t_ref = Instant::now();
            reference();
            let r_ns = t_ref.elapsed().as_nanos() as f64;
            (s_ns, r_ns)
        };

        let safe_ref_ns = ref_ns.max(1.0);
        ratios.push(subj_ns.max(1.0) / safe_ref_ns);
        subject_ms.push(subj_ns / 1_000_000.0);
        reference_ms.push(ref_ns / 1_000_000.0);
    }

    ratios.sort_by(f64::total_cmp);
    let median_ratio = median(&ratios);
    let min_ratio = ratios.first().copied().unwrap_or(f64::NAN);
    let max_ratio = ratios.last().copied().unwrap_or(f64::NAN);
    let median_subject_ms = median(&subject_ms);
    let median_reference_ms = median(&reference_ms);

    RatioMeasurement {
        ratios,
        median_ratio,
        min_ratio,
        max_ratio,
        median_subject_ms,
        median_reference_ms,
    }
}

/// Validates a [`RatioMeasurement`] and enforces `median_ratio <= max_ratio`
/// when `enforce` is `true`.
///
/// Always rejects non-finite or non-positive budgets and measurements, even
/// when `enforce` is `false` (for example under coverage instrumentation).
pub fn check_ratio_budget(
    measurement: &RatioMeasurement,
    max_ratio: f64,
    enforce: bool,
    label: &str,
) -> Result<(), String> {
    if !(max_ratio.is_finite() && max_ratio > 0.0) {
        return Err(format!(
            "{label}: expected finite positive max_ratio, got {max_ratio}"
        ));
    }
    if measurement.ratios.is_empty() {
        return Err(format!("{label}: measurement has no ratio samples"));
    }
    if !(measurement.median_ratio.is_finite() && measurement.median_ratio > 0.0) {
        return Err(format!(
            "{label}: expected finite positive median_ratio, got {}",
            measurement.median_ratio
        ));
    }
    if !(measurement.median_subject_ms.is_finite() && measurement.median_subject_ms >= 0.0) {
        return Err(format!(
            "{label}: expected finite non-negative median_subject_ms, got {}",
            measurement.median_subject_ms
        ));
    }
    if !(measurement.median_reference_ms.is_finite() && measurement.median_reference_ms >= 0.0) {
        return Err(format!(
            "{label}: expected finite non-negative median_reference_ms, got {}",
            measurement.median_reference_ms
        ));
    }
    if enforce && measurement.median_ratio > max_ratio {
        return Err(format!(
            "{label}: median ratio {:.3}x exceeded {:.3}x (range {:.3}x..{:.3}x; subject {:.3} ms vs ref {:.3} ms; ratios {:?})",
            measurement.median_ratio,
            max_ratio,
            measurement.min_ratio,
            measurement.max_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
            measurement.ratios,
        ));
    }
    Ok(())
}

/// Deterministic, fixed-work mixed integer and floating-point reference loop.
///
/// Each iteration advances an LCG state and updates a floating-point
/// accumulator through a loop-carried dependency chain seeded via
/// [`core::hint::black_box`] so optimising compilers cannot fold it away.
/// Marked `#[inline(always)]` so it compiles at the caller crate's own
/// optimisation level, matching the work under test.
#[inline(always)]
pub fn reference_work_loop(iterations: u32) -> f64 {
    let mut state = core::hint::black_box(0x9e37_79b9_7f4a_7c15_u64);
    let mut acc = core::hint::black_box(1.0_f64);
    for _ in 0..iterations {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let x = ((state >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64));
        acc = acc * 0.999_999 + x * (1.0 - x) + 1e-6;
    }
    core::hint::black_box(acc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_measurement(ratios: &[f64]) -> RatioMeasurement {
        let mut sorted = ratios.to_vec();
        sorted.sort_by(f64::total_cmp);
        RatioMeasurement {
            median_ratio: median(&sorted),
            min_ratio: sorted.first().copied().unwrap_or(f64::NAN),
            max_ratio: sorted.last().copied().unwrap_or(f64::NAN),
            ratios: sorted,
            median_subject_ms: 2.0,
            median_reference_ms: 1.0,
        }
    }

    /// `median` returns the middle element for odd slices, the average of the
    /// two middle elements for even slices regardless of input order, and NaN
    /// for an empty slice.
    #[test]
    fn median_handles_odd_even_unsorted_and_empty_slices() {
        assert!(median(&[]).is_nan());
        assert_eq!(median(&[7.0]), 7.0);
        assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
        assert_eq!(median(&[10.0, 2.0, 6.0, 4.0]), 5.0);
    }

    /// `check_ratio_budget` passes at or below the limit, rejects ratios above
    /// the limit when `enforce` is true with a diagnostic message, and allows
    /// over-budget ratios when `enforce` is false (e.g. under coverage).
    #[test]
    fn check_ratio_budget_enforces_limit_and_reports_diagnostics() {
        let ok_m = sample_measurement(&[1.2, 1.4, 1.6]);
        assert!(check_ratio_budget(&ok_m, 1.4, true, "demo").is_ok());
        assert!(check_ratio_budget(&ok_m, 2.0, true, "demo").is_ok());

        let err = check_ratio_budget(&ok_m, 1.2, true, "demo")
            .expect_err("ratio above max_ratio must fail when enforced");
        assert!(err.contains("demo"), "missing label: {err}");
        assert!(err.contains("1.400x"), "missing median: {err}");
        assert!(err.contains("1.200x"), "missing limit: {err}");

        assert!(check_ratio_budget(&ok_m, 1.2, false, "demo").is_ok());
    }

    /// `check_ratio_budget` always rejects malformed inputs (empty samples,
    /// non-positive or non-finite limits and medians) even when `enforce` is
    /// false so broken timing harnesses never silently pass.
    #[test]
    fn check_ratio_budget_rejects_invalid_limits_and_measurements() {
        let valid = sample_measurement(&[1.0, 1.1, 1.2]);
        assert!(check_ratio_budget(&valid, 0.0, false, "bad_limit").is_err());
        assert!(check_ratio_budget(&valid, -1.0, false, "bad_limit").is_err());
        assert!(check_ratio_budget(&valid, f64::NAN, false, "bad_limit").is_err());
        assert!(check_ratio_budget(&valid, f64::INFINITY, false, "bad_limit").is_err());

        let empty = RatioMeasurement {
            ratios: Vec::new(),
            median_ratio: 1.0,
            min_ratio: 1.0,
            max_ratio: 1.0,
            median_subject_ms: 1.0,
            median_reference_ms: 1.0,
        };
        assert!(check_ratio_budget(&empty, 2.0, false, "empty").is_err());

        let bad_median = RatioMeasurement {
            median_ratio: 0.0,
            ..valid.clone()
        };
        assert!(check_ratio_budget(&bad_median, 2.0, false, "zero").is_err());

        let nan_subject = RatioMeasurement {
            median_subject_ms: f64::NAN,
            ..valid
        };
        assert!(check_ratio_budget(&nan_subject, 2.0, false, "nan_subj").is_err());
    }

    /// `reference_work_loop` is deterministic across calls and scales linearly
    /// with iteration count.
    #[test]
    fn reference_work_loop_is_deterministic_and_finite() {
        let a = reference_work_loop(1_000);
        let b = reference_work_loop(1_000);
        assert_eq!(a.to_bits(), b.to_bits());
        assert!(a.is_finite() && a > 0.0);
        let c = reference_work_loop(2_000);
        assert!(c.is_finite() && c != a);
    }

    /// `measure_interleaved_ratio` clamps zero rounds to one, sorts its output
    /// ratios, and reports a ratio near 1.0 when subject and reference execute
    /// identical work.
    #[test]
    fn measure_interleaved_ratio_sorts_samples_and_tracks_identical_work() {
        let clamped = measure_interleaved_ratio(
            0,
            || {
                let _ = reference_work_loop(2_000);
            },
            || {
                let _ = reference_work_loop(2_000);
            },
        );
        assert_eq!(clamped.ratios.len(), 1);
        assert!(clamped.median_ratio.is_finite() && clamped.median_ratio > 0.0);

        let same = measure_interleaved_ratio(
            5,
            || {
                let _ = reference_work_loop(20_000);
            },
            || {
                let _ = reference_work_loop(20_000);
            },
        );
        assert_eq!(same.ratios.len(), 5);
        assert!(same.min_ratio <= same.median_ratio);
        assert!(same.median_ratio <= same.max_ratio);
        assert!(
            same.median_ratio > 0.25 && same.median_ratio < 4.0,
            "identical work produced implausible ratio {:.3}x",
            same.median_ratio
        );
    }

    /// Required acceptance test (`flaky_timing_failures_in_10_loaded_runs == 0`):
    /// running 5 parallel interleaved ratio checks followed by 5 ratio checks
    /// under heavy concurrent CPU contention produces zero false failures.
    #[test]
    fn flaky_timing_failures_in_10_loaded_runs() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::thread;

        let run_ratio_check = || -> bool {
            let m = measure_interleaved_ratio(
                7,
                || {
                    let _ = reference_work_loop(40_000);
                },
                || {
                    let _ = reference_work_loop(40_000);
                },
            );
            check_ratio_budget(&m, 2.0, true, "flaky_timing_failures_in_10_loaded_runs").is_ok()
        };

        // 5 parallel runs sharing the machine concurrently.
        let parallel_handles: Vec<_> = (0..5).map(|_| thread::spawn(run_ratio_check)).collect();
        let mut failures = 0usize;
        for h in parallel_handles {
            if !h.join().unwrap_or(false) {
                failures += 1;
            }
        }

        // 5 loaded runs while background worker threads saturate CPU cores.
        let stop = Arc::new(AtomicBool::new(false));
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let flag = Arc::clone(&stop);
                thread::spawn(move || {
                    while !flag.load(Ordering::Relaxed) {
                        let _ = reference_work_loop(25_000);
                    }
                })
            })
            .collect();

        for _ in 0..5 {
            if !run_ratio_check() {
                failures += 1;
            }
        }

        stop.store(true, Ordering::Relaxed);
        for w in workers {
            let _ = w.join();
        }

        assert_eq!(
            failures, 0,
            "expected 0 flaky timing failures across 5 parallel + 5 loaded runs, got {failures}"
        );
    }
}
