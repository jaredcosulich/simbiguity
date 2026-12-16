//! The walk-path frame budget: smoothness as a number CI can check.
//!
//! An average frame time hides exactly what a viewer notices: the one frame
//! in a hundred that takes twice as long. So this benchmark walks a fixed
//! camera path through the Smoothness scene (the staircase and the swinging
//! pendulum, TAA on, the camera drifting) and records the CPU cost of every
//! frame: the fixed physics steps plus encoding the frame's draw commands.
//! The heavy moment is left out on purpose: it is a step up in work for
//! the rest of the session, not a stutter, and absorbing it is the frame
//! pacer's dynamic resolution's job (`site/js/frame-pacer.js`).
//!
//! The budget is a **ratio**, `p99 / median`, so it holds on any machine: a
//! fast laptop and a slow CI runner disagree about milliseconds but agree
//! about whether the worst frames are much worse than the typical one. Each
//! frame's cost is the least of several walks of the same deterministic
//! path, which strips out the moments the operating system took the core
//! away (noise only ever makes a frame slower, never faster).

use simbiguity_physics_view::smooth::Smooth;

use crate::cpu_clock::CpuStopwatch;

/// Frames in one walk: ten seconds at 60 Hz.
pub const FRAMES: usize = 600;

/// The walk-path budget: the p99 frame may cost at most this many medians.
pub const P99_RATIO_BUDGET: f64 = 1.5;

/// Width and height the frames are encoded at (1440p).
pub const SIZE: (u32, u32) = (2560, 1440);

/// Each frame's CPU cost in microseconds, the least over `walks` walks.
pub fn frame_costs(walks: usize) -> Result<Vec<f64>, String> {
    // Stay on performance cores like the bench fixtures do: a frame that
    // migrates to an efficiency core mid-walk costs more CPU time and would
    // read as a stutter the code did not cause.
    crate::cpu_clock::prefer_performance_cores();
    let mut best = vec![f64::INFINITY; FRAMES];
    for _ in 0..walks.max(1) {
        let mut view = Smooth::new().map_err(|e| format!("smoothness scene: {e:?}"))?;
        for slot in best.iter_mut() {
            let clock = CpuStopwatch::start();
            view.frame(1.0 / 60.0)
                .map_err(|e| format!("physics step: {e:?}"))?;
            let words = view.encode(SIZE.0, SIZE.1).len();
            let cost = clock.elapsed_us();
            std::hint::black_box(words);
            *slot = slot.min(cost);
        }
    }
    Ok(best)
}

/// The `p`-quantile (0..=1) of `values`, nearest rank.
pub fn quantile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let rank = ((p * v.len() as f64).ceil() as usize).clamp(1, v.len());
    v[rank - 1]
}

/// `p99 / median` of a walk's frame costs.
pub fn p99_ratio(costs: &[f64]) -> f64 {
    let median = quantile(costs, 0.5);
    if median <= 0.0 {
        return f64::INFINITY;
    }
    quantile(costs, 0.99) / median
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nearest-rank quantile of 1..=100 is the value at that rank:
    /// the median (p = 0.5) is 50, p95 is 95 and p99 is 99, whatever order
    /// the frames arrived in.
    #[test]
    fn quantile_picks_the_nearest_rank() {
        let mut v: Vec<f64> = (1..=100).map(f64::from).collect();
        v.reverse();
        assert_eq!(quantile(&v, 0.5), 50.0);
        assert_eq!(quantile(&v, 0.95), 95.0);
        assert_eq!(quantile(&v, 0.99), 99.0);
        assert_eq!(quantile(&v, 1.0), 100.0);
        assert_eq!(quantile(&v, 0.0), 1.0);
    }

    /// No frames have no quantiles: 0 rather than a panic.
    #[test]
    fn quantile_of_nothing_is_zero() {
        assert_eq!(quantile(&[], 0.5), 0.0);
    }

    /// One slow frame in a hundred is exactly what an average hides and
    /// p99 catches: 98 frames of 10 µs and two of 30 µs average 10.4 µs,
    /// but p99 / median = 30 / 10 = 3, twice the 1.5 budget.
    #[test]
    fn p99_ratio_catches_the_rare_slow_frame() {
        let mut costs = vec![10.0; 98];
        costs.extend([30.0, 30.0]);
        assert_eq!(p99_ratio(&costs), 3.0);
        assert!(p99_ratio(&costs) > P99_RATIO_BUDGET);
        assert_eq!(p99_ratio(&[10.0; 100]), 1.0);
    }

    /// A walk that measured nothing (median 0) cannot pass the budget by
    /// accident: its ratio is infinite.
    #[test]
    fn p99_ratio_of_free_frames_is_infinite() {
        assert_eq!(p99_ratio(&[0.0; 10]), f64::INFINITY);
        assert_eq!(p99_ratio(&[]), f64::INFINITY);
    }

    /// The walk-path budget: walking the Smoothness scene at 1440p with
    /// TAA on and the camera drifting, the slowest frame in a hundred
    /// costs at most 1.5 typical frames (target ≤ 1.5). Every frame does
    /// the same work (one fixed step, one encode), so a frame much slower
    /// than the median would be a stutter the viewer sees.
    #[test]
    fn walk_path_p99_frame_ratio() {
        // Measure only while no other xtask test is compiling.
        let _quiet = crate::acceptance_tests::tests::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let ratio = p99_ratio(&costs);
        assert!(ratio <= P99_RATIO_BUDGET, "p99 / median = {ratio:.3}");
    }
}
