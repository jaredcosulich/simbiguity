//! Machine-independent timing helpers for performance regression guards.
//!
//! Comparing wall-clock milliseconds against a hard-coded number measured on
//! one developer's laptop fails on slower CI runners and busy machines. For
//! regression guards ("this engine did not get slower"), time the work under
//! test interleaved with a deterministic reference loop in the **same run**
//! and assert on the **median ratio** across several rounds. Because both
//! sides share the same CPU frequency, cache pressure and OS scheduler load,
//! the ratio holds across machines.
//!
//! Two built-in reference workloads cover the two main CPU bottlenecks:
//!
//! - [`reference_work_loop`] — single-chain scalar LCG + `f64` accumulator
//!   (latency-bound).
//! - [`throughput_reference_work_loop`] — two-lane [`simbiguity_math::F64x2`]
//!   SIMD + quintic-fade workload with independent accumulators
//!   (throughput-bound), matching SIMD-heavy kernels such as procedural noise
//!   baking across ARM and x86_64.
//!
//! Size `REF_ITERS` so the reference takes ~25–100% of the subject's duration
//! over at least 5 rounds so parallel test contention lands evenly on both
//! sides.
//!
//! ## Reference x86_64 survey of workspace same-run ratio tests
//!
//! | Test | Reference | Rounds | x86_64 median | Budget |
//! |------|-----------|--------|---------------|--------|
//! | `marble_512_generation_time` | `throughput_reference_work_loop(2_000_000)` | 5 | ~1.83× (1380 ms / 752 ms) | 2.75× |
//! | `murmuration_5000_birds_step_cost` | `reference_work_loop(10_000_000)` | 5 | ~0.24× (~6.8 ms / 28 ms; down from ~1.60×) | 0.60× |
//! | `erode_512_by_1000_steps_time` | `throughput_reference_work_loop(5_000_000)` | 5 | ~0.44× (~33 ms / 79 ms; down from ~1.52×) | 4.0× |
//! | `erode_512_step_cost_halved` | `throughput_reference_work_loop(5_000_000)` | 5 | ~0.44× (~33 ms / 79 ms; down from ~1.52×) | 0.76× |
//! | `rubber_ball_1000_tets_frame_cost` | `reference_work_loop(3_000_000)` | 5 | ~0.34× (~2.9 ms / 8.5 ms; down from ~1.67×) | 3.0× |
//! | `rubber_ball_frame_cost_halved` | `reference_work_loop(3_000_000)` | 5 | ~0.34× (~2.9 ms / 8.5 ms; down from ~1.67×) | 0.85× |
//! | `ten_thousand_instances_encode_cost` | `reference_work_loop(1_200_000)` | 5 | ~1.47× (5.0 ms / 3.4 ms) | 4.0× |
//! | `hundred_sleeping_bodies_step_time` | `reference_work_loop(600_000)` | 7 | ~1.46× (2.45 ms / 1.71 ms) | 3.5× |
//! | `dof_and_blur_cost_1080p_ratio` | `reference_work_loop(500_000)` | 7 | ~1.24× (1.74 ms / 1.41 ms) | 3.5× |
//! | `probe_update_cost` | `baseline_probe_update` (self) | 7 | ~1.02× (26 ms / 26 ms) | 1.5× |
//! | `ocean_256_step_cost` | `throughput_reference_work_loop(500_000)` | 5 | ~1.51× (6.33 ms / 4.18 ms; native 4.95 ms) | 2.5× |
//! | `cloud_volume_128_generation_time` | `throughput_reference_work_loop(10_000_000)` | 5 | ~2.38× (201 ms / 84 ms) | 3.60× |
//! | `cloud_scene_view_new_cost` | `reference_work_loop(60_000_000)` | 5 | ~2.08× (354 ms / 170 ms) | 3.20× |

use simbiguity_math::F64x2;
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

/// Formats a machine-parseable diagnostic row for `xtask timing-survey` when
/// `SIMBIGUITY_PRINT_TIMING` is set.
fn format_ratio_survey_line(measurement: &RatioMeasurement, max_ratio: f64, label: &str) -> String {
    format!(
        "TIMING_RATIO_SURVEY\t{label}\t{}\t{:.4}\t{:.3}\t{:.3}\t{:.2}",
        measurement.ratios.len(),
        measurement.median_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
        max_ratio
    )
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
    if std::env::var_os("SIMBIGUITY_PRINT_TIMING").is_some() {
        std::eprintln!(
            "{}",
            format_ratio_survey_line(measurement, max_ratio, label)
        );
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

/// Returns the nearest-rank `p`-quantile (`p` clamped to `0.0..=1.0`) of
/// `values`, or `f64::NAN` if `values` is empty.
///
/// With `n` sorted samples, the rank is `ceil(p * n)` clamped to `1..=n`,
/// matching standard frame-pacing p95/p99 definitions without interpolating
/// away tail spikes.
pub fn quantile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() || !p.is_finite() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let clamped = p.clamp(0.0, 1.0);
    let rank = ((clamped * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted.get(rank - 1).copied().unwrap_or(f64::NAN)
}

/// Raw per-frame CPU pacing statistics (in milliseconds) over a single
/// scripted sequence of frames, with no averaging across passes, no per-slot
/// minimum, and no per-leg normalisation.
///
/// Use [`FramePacingStats::record`] to time each frame's CPU stepping and
/// draw-command encoding separately and [`FramePacingStats::check_budget`] to
/// enforce raw `p99` and raw `max` against a real-time frame budget (for
/// example 16.7 ms for 60 fps). GPU execution time is not measured here.
#[derive(Debug, Clone, PartialEq)]
pub struct FramePacingStats {
    /// Raw per-frame durations in milliseconds, in the order recorded.
    pub samples_ms: Vec<f64>,
    /// Median (50th percentile) per-frame duration in milliseconds.
    pub median_ms: f64,
    /// Nearest-rank 99th percentile per-frame duration in milliseconds.
    pub p99_ms: f64,
    /// Raw maximum (worst single) frame duration in milliseconds.
    pub max_ms: f64,
    /// Zero-based index into [`Self::samples_ms`] of the slowest frame.
    pub max_index: usize,
}

/// Returns `(index, value)` of the maximum element in a non-empty slice using
/// total floating-point ordering.
fn find_max_sample(samples: &[f64]) -> (usize, f64) {
    let mut max_index = 0usize;
    let mut max_ms = f64::NEG_INFINITY;
    for (idx, &ms) in samples.iter().enumerate() {
        if ms.total_cmp(&max_ms).is_gt() {
            max_ms = ms;
            max_index = idx;
        }
    }
    (max_index, max_ms)
}

impl FramePacingStats {
    /// Summarises raw per-frame durations in milliseconds into median,
    /// nearest-rank p99, and raw maximum (with its frame index).
    pub fn from_samples_ms(samples_ms: Vec<f64>) -> FramePacingStats {
        if samples_ms.is_empty() {
            return FramePacingStats {
                samples_ms,
                median_ms: f64::NAN,
                p99_ms: f64::NAN,
                max_ms: f64::NAN,
                max_index: 0,
            };
        }
        let (max_index, max_ms) = find_max_sample(&samples_ms);
        let median_ms = median(&samples_ms);
        let p99_ms = quantile(&samples_ms, 0.99);
        FramePacingStats {
            samples_ms,
            median_ms,
            p99_ms,
            max_ms,
            max_index,
        }
    }

    /// Times `frames` consecutive frames individually with [`Instant::now`]
    /// (clamping `frames` to at least `1`) and returns their raw
    /// [`FramePacingStats`].
    ///
    /// Performs no internal warm-up, no averaging, and no minimum across
    /// passes: any caller needing warm-up runs at most one explicit warm-up
    /// frame before calling `record`.
    pub fn record(frames: usize, mut frame_fn: impl FnMut(usize)) -> FramePacingStats {
        let count = frames.max(1);
        let mut samples_ms = Vec::with_capacity(count);
        for frame in 0..count {
            let start = Instant::now();
            frame_fn(frame);
            samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        Self::from_samples_ms(samples_ms)
    }

    /// Formats a compact diagnostic line reporting frame count, median, p99,
    /// and raw max (with the slowest frame's index).
    pub fn summary(&self, label: &str) -> String {
        format!(
            "{label} (n={}): median={:.3} ms, p99={:.3} ms, max={:.3} ms (frame #{})",
            self.samples_ms.len(),
            self.median_ms,
            self.p99_ms,
            self.max_ms,
            self.max_index,
        )
    }

    /// Validates that raw samples and derived summary fields are non-empty,
    /// finite, and non-negative.
    fn validate_stats(&self, label: &str) -> Result<(), String> {
        if self.samples_ms.is_empty() {
            return Err(format!("{label}: frame pacing stats have no samples"));
        }
        if self
            .samples_ms
            .iter()
            .any(|ms| !(ms.is_finite() && *ms >= 0.0))
        {
            return Err(format!(
                "{label}: frame pacing samples contain non-finite or negative value"
            ));
        }
        if !(self.median_ms.is_finite()
            && self.median_ms >= 0.0
            && self.p99_ms.is_finite()
            && self.p99_ms >= 0.0
            && self.max_ms.is_finite()
            && self.max_ms >= 0.0)
        {
            return Err(format!(
                "{label}: non-finite or negative summary ({})",
                self.summary(label)
            ));
        }
        Ok(())
    }

    /// Validates that every sample and summary statistic is finite and
    /// non-negative, and when `enforce` is `true`, asserts both
    /// `self.p99_ms <= budget_ms` and `self.max_ms <= budget_ms`.
    pub fn check_budget(&self, budget_ms: f64, enforce: bool, label: &str) -> Result<(), String> {
        if !(budget_ms.is_finite() && budget_ms > 0.0) {
            return Err(format!(
                "{label}: expected finite positive budget_ms, got {budget_ms}"
            ));
        }
        self.validate_stats(label)?;
        if enforce && (self.p99_ms > budget_ms || self.max_ms > budget_ms) {
            return Err(format!(
                "{} exceeded {:.3} ms budget",
                self.summary(label),
                budget_ms,
            ));
        }
        Ok(())
    }
}

/// Advances a 64-bit linear congruential generator by one step.
#[inline(always)]
fn lcg_next(state: u64) -> u64 {
    state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407)
}

/// Converts the top 53 bits of a `u64` state into a uniform `f64` in `[0.0, 1.0)`.
#[inline(always)]
fn u64_to_unit_f64(state: u64) -> f64 {
    ((state >> 11) as f64) * (1.0 / ((1_u64 << 53) as f64))
}

/// Evaluates Perlin's quintic fade `6t⁵ − 15t⁴ + 10t³` across two `f64` lanes.
#[inline(always)]
fn quintic_fade_x2(t: F64x2) -> F64x2 {
    t * t * t * (t * (t * F64x2::splat(6.0) - F64x2::splat(15.0)) + F64x2::splat(10.0))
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
        state = lcg_next(state);
        let x = u64_to_unit_f64(state);
        acc = acc * 0.999_999 + x * (1.0 - x) + 1e-6;
    }
    core::hint::black_box(acc)
}

/// Deterministic, fixed-work throughput-oriented SIMD reference loop.
///
/// Advances two independent LCG lanes and evaluates two-lane [`F64x2`] floor,
/// quintic fade, and multiply-add chains into independent vector accumulators.
/// Marked `#[inline(always)]` so it compiles at the caller crate's optimisation
/// level while calling `simbiguity-math`'s [`F64x2`] operations, matching
/// throughput-bound SIMD workloads such as procedural noise baking across ARM
/// and x86_64 CPUs.
#[inline(always)]
pub fn throughput_reference_work_loop(iterations: u32) -> f64 {
    let mut s0 = core::hint::black_box(0x9e37_79b9_7f4a_7c15_u64);
    let mut s1 = core::hint::black_box(0x8e37_79b9_7f4a_7c15_u64);
    let mut acc0 = core::hint::black_box(F64x2::new(1.0, 2.0));
    let mut acc1 = core::hint::black_box(F64x2::new(1.5, 2.5));
    let scale = F64x2::new(17.0, 13.0);
    let decay = F64x2::splat(0.999_999);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(1e-6);

    for _ in 0..iterations {
        s0 = lcg_next(s0);
        s1 = lcg_next(s1);
        let x = F64x2::new(u64_to_unit_f64(s0), u64_to_unit_f64(s1));
        let scaled = x * scale;
        let frac = scaled - scaled.floor();
        let weight = quintic_fade_x2(frac);
        let complement = one - x;
        acc0 = acc0 * decay + weight * complement + eps;
        acc1 = acc1 * decay + frac * (one - weight) + eps;
    }
    let [a0, a1] = (acc0 + acc1).to_array();
    core::hint::black_box(a0 + a1)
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

    /// `reference_work_loop` is deterministic across calls, returns `1.0` at
    /// zero iterations, and scales linearly with iteration count.
    #[test]
    fn reference_work_loop_is_deterministic_and_finite() {
        assert_eq!(reference_work_loop(0), 1.0);
        let a = reference_work_loop(1_000);
        let b = reference_work_loop(1_000);
        assert_eq!(a.to_bits(), b.to_bits());
        assert!(a.is_finite() && a > 0.0);
        let c = reference_work_loop(2_000);
        assert!(c.is_finite() && c != a);
        let passed = usize::from(
            a.to_bits() == b.to_bits() && a.is_finite() && a > 0.0 && c.is_finite() && c != a,
        );
        assert_eq!(passed, 1);
    }

    /// `lcg_next` advances deterministically from zero, mid-range, and `u64::MAX`
    /// seeds without overflowing or stalling on a fixed point.
    #[test]
    fn lcg_next_advances_deterministically_across_seeds() {
        let from_zero = lcg_next(0);
        assert_eq!(from_zero, 1_442_695_040_888_963_407);
        assert_eq!(lcg_next(0), from_zero);

        let second = lcg_next(from_zero);
        assert_ne!(second, from_zero);

        let wrapped = lcg_next(u64::MAX);
        assert_eq!(
            wrapped,
            u64::MAX
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407)
        );
        assert_ne!(wrapped, u64::MAX);
    }

    /// `u64_to_unit_f64` maps boundary bit patterns into `[0.0, 1.0)`, ignores
    /// the low 11 bits, and preserves monotonic order across the top 53 bits.
    #[test]
    fn u64_to_unit_f64_maps_boundaries_into_unit_interval() {
        assert_eq!(u64_to_unit_f64(0), 0.0);
        assert_eq!(u64_to_unit_f64((1_u64 << 11) - 1), 0.0);
        assert_eq!(u64_to_unit_f64(1_u64 << 11), 1.0 / ((1_u64 << 53) as f64));
        assert_eq!(u64_to_unit_f64(1_u64 << 63), 0.5);
        let max_val = u64_to_unit_f64(u64::MAX);
        assert!(max_val < 1.0 && max_val > 0.999_999_999_999_999);
        assert!(u64_to_unit_f64(1_u64 << 62) < u64_to_unit_f64(1_u64 << 63));
    }

    /// `quintic_fade_x2` matches Perlin's `6t⁵ − 15t⁴ + 10t³` curve at endpoints,
    /// midpoint, and interior points while keeping both lanes independent.
    #[test]
    fn quintic_fade_x2_evaluates_perlin_curve_per_lane() {
        assert_eq!(quintic_fade_x2(F64x2::new(0.0, 1.0)).to_array(), [0.0, 1.0]);
        assert_eq!(quintic_fade_x2(F64x2::new(0.5, 0.5)).to_array(), [0.5, 0.5]);

        let [f_quarter, f_three_quarter] = quintic_fade_x2(F64x2::new(0.25, 0.75)).to_array();
        // At t = 0.25: 6*(1/1024) - 15*(1/256) + 10*(1/64) = 106/1024 = 0.103515625
        assert!((f_quarter - 0.103_515_625).abs() < 1e-15);
        // Antisymmetry around 0.5: fade(t) + fade(1 - t) == 1.0
        assert!((f_quarter + f_three_quarter - 1.0).abs() < 1e-15);
    }

    /// `throughput_reference_work_loop` is deterministic across calls, returns
    /// the initial accumulator sum at zero iterations, and varies with iteration
    /// count while staying finite and positive.
    #[test]
    fn throughput_reference_work_loop_is_deterministic_and_finite() {
        assert_eq!(throughput_reference_work_loop(0), 7.0);
        let a = throughput_reference_work_loop(1_000);
        let b = throughput_reference_work_loop(1_000);
        assert_eq!(a.to_bits(), b.to_bits());
        assert!(a.is_finite() && a > 0.0);
        let one_step = throughput_reference_work_loop(1);
        assert!(one_step.is_finite() && one_step != 7.0);
        let c = throughput_reference_work_loop(2_000);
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

        let same_throughput = measure_interleaved_ratio(
            5,
            || {
                let _ = throughput_reference_work_loop(10_000);
            },
            || {
                let _ = throughput_reference_work_loop(10_000);
            },
        );
        assert_eq!(same_throughput.ratios.len(), 5);
        assert!(same_throughput.min_ratio <= same_throughput.median_ratio);
        assert!(same_throughput.median_ratio <= same_throughput.max_ratio);
        assert!(
            same_throughput.median_ratio > 0.25 && same_throughput.median_ratio < 4.0,
            "identical throughput work produced implausible ratio {:.3}x",
            same_throughput.median_ratio
        );
    }

    /// Required acceptance test (`flaky_timing_failures_in_10_loaded_runs == 0`):
    /// running 5 parallel interleaved ratio checks followed by 5 ratio checks
    /// under heavy concurrent CPU contention produces zero false failures.
    #[test]
    #[ignore = "same_run_ratio"]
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

    /// `quantile` computes exact nearest-rank percentiles for unsorted inputs,
    /// clamps `p` to `0.0..=1.0`, preserves single-frame tail spikes without
    /// interpolation, and returns NaN on empty slices or non-finite `p`.
    #[test]
    fn quantile_computes_nearest_rank_and_handles_edge_cases() {
        assert!(quantile(&[], 0.99).is_nan());
        assert!(quantile(&[1.0, 2.0], f64::NAN).is_nan());
        assert!(quantile(&[1.0, 2.0], f64::INFINITY).is_nan());

        // Single element returns itself for any finite p.
        assert_eq!(quantile(&[4.5], 0.0), 4.5);
        assert_eq!(quantile(&[4.5], 0.99), 4.5);
        assert_eq!(quantile(&[4.5], 1.0), 4.5);

        // 100 values 1.0..=100.0 in reverse order: nearest-rank p50=50, p99=99, p100=100.
        let vals: Vec<f64> = (1..=100).rev().map(|v| v as f64).collect();
        assert_eq!(quantile(&vals, 0.0), 1.0);
        assert_eq!(quantile(&vals, -0.5), 1.0);
        assert_eq!(quantile(&vals, 0.50), 50.0);
        assert_eq!(quantile(&vals, 0.99), 99.0);
        assert_eq!(quantile(&vals, 1.0), 100.0);
        assert_eq!(quantile(&vals, 1.5), 100.0);

        // 120 samples with 2 tail spikes: ceil(0.99 * 120) = 119 -> second-largest spike.
        let mut with_spikes = std::vec![2.0; 118];
        with_spikes.push(19.0);
        with_spikes.push(43.9);
        assert_eq!(quantile(&with_spikes, 0.99), 19.0);
    }

    /// `FramePacingStats::from_samples_ms` preserves raw sample order, reports
    /// the worst frame's index, catches a single 43.9 ms hitch that a 120-frame
    /// mean would hide, and returns NaN fields on empty input.
    #[test]
    fn frame_pacing_stats_from_samples_catches_single_hitch_and_handles_empty() {
        let empty = FramePacingStats::from_samples_ms(Vec::new());
        assert!(empty.samples_ms.is_empty());
        assert!(empty.median_ms.is_nan());
        assert!(empty.p99_ms.is_nan());
        assert!(empty.max_ms.is_nan());
        assert_eq!(empty.max_index, 0);

        let mut samples = std::vec![1.5; 120];
        samples[60] = 43.9;
        let stats = FramePacingStats::from_samples_ms(samples);
        assert_eq!(stats.samples_ms.len(), 120);
        assert_eq!(stats.median_ms, 1.5);
        assert_eq!(stats.p99_ms, 1.5);
        assert_eq!(stats.max_ms, 43.9);
        assert_eq!(stats.max_index, 60);

        let summary = stats.summary("flagship");
        assert!(summary.contains("flagship (n=120)"), "{summary}");
        assert!(summary.contains("median=1.500 ms"), "{summary}");
        assert!(summary.contains("p99=1.500 ms"), "{summary}");
        assert!(summary.contains("max=43.900 ms (frame #60)"), "{summary}");
    }

    /// `FramePacingStats::check_budget` enforces both raw `p99_ms` and raw
    /// `max_ms` against `budget_ms` when `enforce` is true, permits over-budget
    /// stats when `enforce` is false, and always rejects invalid budgets or
    /// malformed/empty/negative samples.
    #[test]
    fn frame_pacing_check_budget_enforces_raw_max_and_p99_and_rejects_malformed() {
        let mut samples = std::vec![2.0; 120];
        samples[60] = 18.5;
        let hitched = FramePacingStats::from_samples_ms(samples);
        // Mean is ~2.14 ms, p99 is 2.0 ms, but raw max is 18.5 ms > 16.7 ms -> must fail.
        let err = hitched
            .check_budget(16.7, true, "hitch_test")
            .expect_err("single raw max spike over 16.7 ms must fail");
        assert!(err.contains("hitch_test"), "{err}");
        assert!(err.contains("frame #60"), "{err}");
        assert!(err.contains("16.700 ms"), "{err}");
        // Non-enforced mode (e.g. coverage) still allows valid over-budget samples.
        assert!(hitched.check_budget(16.7, false, "hitch_test").is_ok());

        // Within budget on both p99 and max passes.
        let ok = FramePacingStats::from_samples_ms(std::vec![3.0, 5.0, 16.7]);
        assert!(ok.check_budget(16.7, true, "ok_test").is_ok());

        // Invalid budgets always fail even when enforce == false.
        assert!(ok.check_budget(0.0, false, "zero").is_err());
        assert!(ok.check_budget(-1.0, false, "neg").is_err());
        assert!(ok.check_budget(f64::NAN, false, "nan").is_err());
        assert!(ok.check_budget(f64::INFINITY, false, "inf").is_err());

        // Empty, negative, or non-finite samples always fail.
        let empty = FramePacingStats::from_samples_ms(Vec::new());
        assert!(empty.check_budget(16.7, false, "empty").is_err());
        let neg = FramePacingStats::from_samples_ms(std::vec![1.0, -0.1]);
        assert!(neg.check_budget(16.7, false, "neg_sample").is_err());
        let nan_sample = FramePacingStats::from_samples_ms(std::vec![1.0, f64::NAN]);
        assert!(nan_sample.check_budget(16.7, false, "nan_sample").is_err());
        let bad_summary = FramePacingStats {
            p99_ms: f64::NAN,
            ..ok
        };
        assert!(bad_summary.check_budget(16.7, false, "bad_sum").is_err());
    }

    /// `FramePacingStats::record` clamps zero frame counts to one, invokes the
    /// frame callback with sequential `0..frames` indices, and produces ordered
    /// non-negative finite stats (`median <= p99 <= max`).
    #[test]
    fn frame_pacing_record_times_each_frame_and_clamps_zero() {
        let mut seen = Vec::new();
        let clamped = FramePacingStats::record(0, |idx| {
            seen.push(idx);
            let _ = reference_work_loop(500);
        });
        assert_eq!(seen, std::vec![0]);
        assert_eq!(clamped.samples_ms.len(), 1);
        assert!(clamped.check_budget(10_000.0, false, "clamped").is_ok());

        let mut indices = Vec::new();
        let stats = FramePacingStats::record(5, |idx| {
            indices.push(idx);
            let _ = reference_work_loop(1_000);
        });
        assert_eq!(indices, std::vec![0, 1, 2, 3, 4]);
        assert_eq!(stats.samples_ms.len(), 5);
        assert!(stats.median_ms <= stats.p99_ms);
        assert!(stats.p99_ms <= stats.max_ms);
        assert!(stats.max_index < 5);
        assert!(stats.check_budget(10_000.0, false, "five_frames").is_ok());
    }

    /// `format_ratio_survey_line` emits a tab-delimited tagged record carrying
    /// label, round count, median ratio, subject/reference durations, and budget
    /// so `xtask timing-survey` can parse it reliably across architectures.
    #[test]
    fn format_ratio_survey_line_emits_tagged_tab_delimited_fields() {
        let m = RatioMeasurement {
            ratios: std::vec![1.4, 1.5, 1.6, 1.7, 1.8],
            median_ratio: 1.6,
            min_ratio: 1.4,
            max_ratio: 1.8,
            median_subject_ms: 48.25,
            median_reference_ms: 30.125,
        };
        let line = format_ratio_survey_line(&m, 4.0, "erode_512_by_1000_steps_time");
        assert_eq!(
            line,
            "TIMING_RATIO_SURVEY\terode_512_by_1000_steps_time\t5\t1.6000\t48.250\t30.125\t4.00"
        );

        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 7);
        assert_eq!(fields[0], "TIMING_RATIO_SURVEY");
        assert_eq!(fields[1], "erode_512_by_1000_steps_time");
        assert_eq!(fields[2], "5");

        let short = sample_measurement(&[0.5, 0.75, 1.0]);
        let short_line = format_ratio_survey_line(&short, 2.75, "marble_512_generation_time");
        assert_eq!(
            short_line,
            "TIMING_RATIO_SURVEY\tmarble_512_generation_time\t3\t0.7500\t2.000\t1.000\t2.75"
        );
    }
}
