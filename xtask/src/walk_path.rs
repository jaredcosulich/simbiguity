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

use crate::cpu_clock::CpuStopwatch;
pub use crate::walk_path_scenes::WalkScene;

/// Frames in one walk: ten seconds at 60 Hz.
pub const FRAMES: usize = 600;

/// The walk-path p95 budget: the p95 frame may cost at most this many medians.
pub const P95_RATIO_BUDGET: f64 = 1.4;

/// The walk-path budget: the p99 frame may cost at most this many medians.
pub const P99_RATIO_BUDGET: f64 = 1.5;

/// Iteration count for the deterministic calibration workload used to
/// normalise walk-path frame costs across machines.
pub const CALIBRATION_ITERS: u32 = 100_000;

/// Maximum allowed `p95 / calibration_work_loop` ratio for the Smoothness walk path.
pub const P95_CALIBRATION_RATIO_BUDGET: f64 = 4.0;

/// Maximum allowed `p99 / calibration_work_loop` ratio for the Smoothness walk path.
pub const P99_CALIBRATION_RATIO_BUDGET: f64 = 5.0;

/// Width and height the frames are encoded at (1440p).
pub const SIZE: (u32, u32) = (2560, 1440);

/// Maximum extra noise-settling rounds when an initial walk burst hits a
/// transient host CPU-frequency or SMT-contention spike (`p99_ratio > budget`).
/// Because noise only inflates frame costs (never makes a genuine stutter run
/// faster), taking the per-frame minimum across additional rounds strips
/// transient host bursts without weakening [`P99_RATIO_BUDGET`].
const MAX_SETTLE_ROUNDS: usize = 4;

/// Untimed frames run before measurement to warm caches, allocator arenas,
/// and the CPU frequency governor after waking from a mutex wait.
const WARMUP_FRAMES: usize = 60;

/// Merges per-frame minimum costs across `walks` walks per round. If transient
/// host contention pushes `p99_ratio` above [`P99_RATIO_BUDGET`], pauses
/// briefly and merges up to `max_extra_rounds` additional rounds until the
/// ratio settles or the round cap is reached.
fn merge_walks_until_settled<E>(
    walks: usize,
    max_extra_rounds: usize,
    mut run_walk: impl FnMut(&mut [f64]) -> Result<(), E>,
    mut pause_between_rounds: impl FnMut(),
) -> Result<Vec<f64>, E> {
    let per_round = walks.max(1);
    let mut best = vec![f64::INFINITY; FRAMES];
    for round in 0..=max_extra_rounds {
        if round > 0 {
            pause_between_rounds();
        }
        for _ in 0..per_round {
            run_walk(&mut best)?;
        }
        if p95_ratio(&best) <= P95_RATIO_BUDGET && p99_ratio(&best) <= P99_RATIO_BUDGET {
            break;
        }
    }
    Ok(best)
}

/// Runs [`WARMUP_FRAMES`] untimed frames to warm caches, allocator arenas,
/// and the CPU frequency governor before frame 0 is measured.
fn warm_up_scene<S: WalkScene>() -> Result<(), String> {
    let mut warmup = S::build().map_err(|e| format!("{}: {e}", S::NAME))?;
    for _ in 0..WARMUP_FRAMES {
        warmup
            .step_frame(1.0 / 60.0)
            .map_err(|e| format!("{}: {e}", S::NAME))?;
        std::hint::black_box(warmup.encode_frame(SIZE.0, SIZE.1).len());
    }
    Ok(())
}

/// Runs one fresh walk of `S`, recording per-frame minimum CPU costs into `best`.
fn measure_single_walk<S: WalkScene>(best: &mut [f64]) -> Result<(), String> {
    let mut view = S::build().map_err(|e| format!("{}: {e}", S::NAME))?;
    for slot in best.iter_mut() {
        let clock = CpuStopwatch::start();
        view.step_frame(1.0 / 60.0)
            .map_err(|e| format!("{}: {e}", S::NAME))?;
        let words = view.encode_frame(SIZE.0, SIZE.1).len();
        let cost = clock.elapsed_us();
        std::hint::black_box(words);
        *slot = slot.min(cost);
    }
    Ok(())
}

/// Each frame's CPU cost in microseconds, the least over `walks` walks.
pub fn frame_costs<S: WalkScene>(walks: usize) -> Result<Vec<f64>, String> {
    // Stay on performance cores like the bench fixtures do: a frame that
    // migrates to an efficiency core mid-walk costs more CPU time and would
    // read as a stutter the code did not cause.
    crate::cpu_clock::prefer_performance_cores();
    warm_up_scene::<S>()?;
    merge_walks_until_settled(walks, MAX_SETTLE_ROUNDS, measure_single_walk::<S>, || {
        std::thread::sleep(std::time::Duration::from_millis(25))
    })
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

fn tail_ratio(costs: &[f64], p: f64) -> f64 {
    let median = quantile(costs, 0.5);
    if median <= 0.0 {
        return f64::INFINITY;
    }
    quantile(costs, p) / median
}

/// `p95 / median` of a walk's frame costs.
pub fn p95_ratio(costs: &[f64]) -> f64 {
    tail_ratio(costs, 0.95)
}

/// `p99 / median` of a walk's frame costs.
pub fn p99_ratio(costs: &[f64]) -> f64 {
    tail_ratio(costs, 0.99)
}

/// Median CPU cost in microseconds of the deterministic calibration workload
/// (`simbiguity_core::timing::reference_work_loop(CALIBRATION_ITERS)`) on the
/// current thread.
pub fn calibration_cost_us() -> f64 {
    crate::cpu_clock::prefer_performance_cores();
    for _ in 0..3 {
        std::hint::black_box(simbiguity_core::timing::reference_work_loop(
            CALIBRATION_ITERS,
        ));
    }
    let mut samples = Vec::with_capacity(15);
    for _ in 0..15 {
        let clock = CpuStopwatch::start();
        std::hint::black_box(simbiguity_core::timing::reference_work_loop(
            CALIBRATION_ITERS,
        ));
        samples.push(clock.elapsed_us());
    }
    quantile(&samples, 0.5)
}

/// `cost_us / calibration_us`, or `f64::INFINITY` when `calibration_us` is
/// non-positive or non-finite.
pub fn calibration_ratio(cost_us: f64, calibration_us: f64) -> f64 {
    if !(calibration_us.is_finite() && calibration_us > 0.0) {
        return f64::INFINITY;
    }
    cost_us / calibration_us
}

#[cfg(test)]
mod tests {
    use simbiguity_physics_view::breakage::Breakage;
    use simbiguity_physics_view::granular::GranularDemo;
    use simbiguity_physics_view::hands::Hands;
    use simbiguity_physics_view::mechanisms::Mechanisms;
    use simbiguity_physics_view::smooth::Smooth;
    use simbiguity_physics_view::softbody::SoftBodies;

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

    /// `calibration_cost_us` measures a finite positive median duration for the
    /// deterministic reference calibration loop.
    #[test]
    fn calibration_cost_us_returns_finite_positive_duration() {
        let us = calibration_cost_us();
        assert!(
            us.is_finite() && us > 0.0,
            "expected finite positive calibration duration, got {us}"
        );
    }

    /// `p95_ratio` catches a 5% slow-frame tail above `P95_RATIO_BUDGET`,
    /// stays at 1.0 when fewer than 5% of frames spike, and returns infinity
    /// for empty or zero-median walks.
    #[test]
    fn p95_ratio_catches_five_percent_tail_and_handles_edge_cases() {
        let mut five_pct_slow = vec![10.0; 94];
        five_pct_slow.extend([20.0; 6]);
        assert_eq!(p95_ratio(&five_pct_slow), 2.0);
        assert!(p95_ratio(&five_pct_slow) > P95_RATIO_BUDGET);

        let mut rare_only = vec![10.0; 96];
        rare_only.extend([30.0; 4]);
        assert_eq!(p95_ratio(&rare_only), 1.0);
        assert_eq!(p95_ratio(&[10.0; 100]), 1.0);
        assert_eq!(p95_ratio(&[0.0; 10]), f64::INFINITY);
        assert_eq!(p95_ratio(&[]), f64::INFINITY);
    }

    /// `calibration_ratio` scales a measured cost by a positive calibration
    /// workload duration and returns infinity for zero, negative, or non-finite
    /// calibration denominators.
    #[test]
    fn calibration_ratio_divides_positive_calibration_and_guards_invalid() {
        assert_eq!(calibration_ratio(150.0, 100.0), 1.5);
        assert_eq!(calibration_ratio(0.0, 100.0), 0.0);
        assert_eq!(calibration_ratio(150.0, 0.0), f64::INFINITY);
        assert_eq!(calibration_ratio(150.0, -5.0), f64::INFINITY);
        assert_eq!(calibration_ratio(150.0, f64::NAN), f64::INFINITY);
        assert_eq!(calibration_ratio(150.0, f64::INFINITY), f64::INFINITY);
    }

    /// `merge_walks_until_settled` keeps retrying when a 6% slow tail pushes
    /// `p95_ratio` above `P95_RATIO_BUDGET` even when `p99` is not the only
    /// signal, settling as soon as a clean round lowers `p95_ratio` in budget.
    #[test]
    fn merge_walks_retries_when_p95_exceeds_budget() {
        let mut walk_idx = 0usize;
        let mut pauses = 0usize;
        let settled = merge_walks_until_settled::<()>(
            2,
            MAX_SETTLE_ROUNDS,
            |best| {
                for (i, slot) in best.iter_mut().enumerate() {
                    let cost = if walk_idx < 2 && i < 40 { 14.5 } else { 10.0 };
                    *slot = slot.min(cost);
                }
                walk_idx += 1;
                Ok(())
            },
            || pauses += 1,
        )
        .unwrap();
        assert_eq!(pauses, 1);
        assert!(p95_ratio(&settled) <= P95_RATIO_BUDGET);

        let mut persistent_pauses = 0usize;
        let persistent = merge_walks_until_settled::<()>(
            1,
            MAX_SETTLE_ROUNDS,
            |best| {
                for (i, slot) in best.iter_mut().enumerate() {
                    let cost = if i < 40 { 14.5 } else { 10.0 };
                    *slot = slot.min(cost);
                }
                Ok(())
            },
            || persistent_pauses += 1,
        )
        .unwrap();
        assert_eq!(persistent_pauses, MAX_SETTLE_ROUNDS);
        assert!(p95_ratio(&persistent) > P95_RATIO_BUDGET);
    }

    fn print_walk_ratio_summary(
        name: &str,
        costs: &[f64],
        r95: f64,
        r99: f64,
        budget_p95: f64,
        budget_p99: f64,
    ) {
        println!(
            "{name}: p95 / median = {r95:.3} (<= {budget_p95:.2}), p99 / median = {r99:.3} (<= {budget_p99:.2}) (median = {:.1} us, p95 = {:.1} us, p99 = {:.1} us)",
            quantile(costs, 0.5),
            quantile(costs, 0.95),
            quantile(costs, 0.99),
        );
    }

    /// The walk-path budget: walking the Smoothness scene at 1440p with
    /// TAA on and the camera drifting, both p95 (target <= 1.4) and p99
    /// (target <= 1.5) stay within their median-relative stutter budgets and
    /// within their calibration-workload ceilings. Every frame does the same
    /// work (one fixed step, one encode), so a frame much slower than the
    /// median would be a stutter the viewer sees.
    #[test]
    #[ignore = "xtask_perf"]
    fn walk_path_p99_frame_ratio() {
        // Measure only while no other xtask test is compiling.
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<Smooth>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        let cal_us = calibration_cost_us();
        let cal_p95 = calibration_ratio(quantile(&costs, 0.95), cal_us);
        let cal_p99 = calibration_ratio(quantile(&costs, 0.99), cal_us);
        print_walk_ratio_summary(
            Smooth::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        println!(
            "{}: calibration = {cal_us:.1} us, p95 / cal = {cal_p95:.3} (<= {:.2}), p99 / cal = {cal_p99:.3} (<= {:.2})",
            Smooth::NAME,
            P95_CALIBRATION_RATIO_BUDGET,
            P99_CALIBRATION_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
        assert!(
            cal_p95 <= P95_CALIBRATION_RATIO_BUDGET,
            "p95 / calibration = {cal_p95:.3}"
        );
        assert!(
            cal_p99 <= P99_CALIBRATION_RATIO_BUDGET,
            "p99 / calibration = {cal_p99:.3}"
        );
    }

    /// The walk-path budget for the Mechanisms scene (door, lamp and
    /// clockwork bench active): p95 / median <= 1.4 and p99 / median <= 1.5.
    #[test]
    #[ignore = "xtask_perf"]
    fn mechanisms_walk_p99_frame_ratio() {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<Mechanisms>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        print_walk_ratio_summary(
            Mechanisms::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
    }

    /// The walk-path budget for the Breakage scene (live fracture and
    /// shard motion): p95 / median <= 1.4 and p99 / median <= 1.5.
    #[test]
    #[ignore = "xtask_perf"]
    fn breakage_walk_p99_frame_ratio() {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<Breakage>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        print_walk_ratio_summary(
            Breakage::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
    }

    /// The walk-path budget for the Granular Materials scene (live hourglass
    /// sand flow): p95 / median <= 1.4 and p99 / median <= 1.5.
    #[test]
    #[ignore = "xtask_perf"]
    fn granular_walk_p99_frame_ratio() {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<GranularDemo>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        print_walk_ratio_summary(
            GranularDemo::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
    }

    /// The walk-path budget for the Soft Bodies scene (rubber ball bounce):
    /// p95 / median <= 1.4 and p99 / median <= 1.5.
    #[test]
    #[ignore = "xtask_perf"]
    fn softbody_walk_p99_frame_ratio() {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<SoftBodies>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        print_walk_ratio_summary(
            SoftBodies::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
    }

    /// The walk-path budget for the Hands scene (tilted puzzle box and
    /// rolling marble): p95 / median <= 1.4 and p99 / median <= 1.5.
    #[test]
    #[ignore = "xtask_perf"]
    fn hands_walk_p99_frame_ratio() {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        assert_eq!(P99_RATIO_BUDGET, 1.5);
        let costs = frame_costs::<Hands>(3).unwrap();
        assert_eq!(costs.len(), FRAMES);
        let r95 = p95_ratio(&costs);
        let r99 = p99_ratio(&costs);
        print_walk_ratio_summary(
            Hands::NAME,
            &costs,
            r95,
            r99,
            P95_RATIO_BUDGET,
            P99_RATIO_BUDGET,
        );
        assert!(r95 <= P95_RATIO_BUDGET, "p95 / median = {r95:.3}");
        assert!(r99 <= P99_RATIO_BUDGET, "p99 / median = {r99:.3}");
    }

    /// `warm_up_scene` and `measure_single_walk` drive any `WalkScene`
    /// implementation through warmup and per-frame minimum cost recording,
    /// propagating scene build/step errors with the scene name prefix.
    #[test]
    fn warm_up_and_measure_single_walk_drive_generic_scene_and_propagate_errors() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static STEPS: AtomicUsize = AtomicUsize::new(0);
        static ENCODES: AtomicUsize = AtomicUsize::new(0);

        struct StubScene {
            buf: [u32; 4],
        }
        impl WalkScene for StubScene {
            const NAME: &'static str = "stub-scene";
            fn build() -> Result<Self, String> {
                Ok(Self { buf: [1, 2, 3, 4] })
            }
            fn step_frame(&mut self, _real_dt: f64) -> Result<(), String> {
                STEPS.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            fn encode_frame(&mut self, _width: u32, _height: u32) -> &[u32] {
                ENCODES.fetch_add(1, Ordering::Relaxed);
                &self.buf
            }
        }

        struct FailingBuildScene;
        impl WalkScene for FailingBuildScene {
            const NAME: &'static str = "broken-build";
            fn build() -> Result<Self, String> {
                Err("init failed".into())
            }
            fn step_frame(&mut self, _real_dt: f64) -> Result<(), String> {
                Ok(())
            }
            fn encode_frame(&mut self, _width: u32, _height: u32) -> &[u32] {
                &[]
            }
        }

        struct FailingStepScene;
        impl WalkScene for FailingStepScene {
            const NAME: &'static str = "broken-step";
            fn build() -> Result<Self, String> {
                Ok(Self)
            }
            fn step_frame(&mut self, _real_dt: f64) -> Result<(), String> {
                Err("step failed".into())
            }
            fn encode_frame(&mut self, _width: u32, _height: u32) -> &[u32] {
                &[]
            }
        }

        STEPS.store(0, Ordering::Relaxed);
        ENCODES.store(0, Ordering::Relaxed);
        warm_up_scene::<StubScene>().unwrap();
        assert_eq!(STEPS.load(Ordering::Relaxed), WARMUP_FRAMES);
        assert_eq!(ENCODES.load(Ordering::Relaxed), WARMUP_FRAMES);

        let mut best = vec![f64::INFINITY; 5];
        measure_single_walk::<StubScene>(&mut best).unwrap();
        assert_eq!(STEPS.load(Ordering::Relaxed), WARMUP_FRAMES + 5);
        assert_eq!(ENCODES.load(Ordering::Relaxed), WARMUP_FRAMES + 5);
        assert!(best.iter().all(|c| c.is_finite() && *c >= 0.0));

        let build_err = warm_up_scene::<FailingBuildScene>().unwrap_err();
        assert!(build_err.contains("broken-build") && build_err.contains("init failed"));

        let step_err = measure_single_walk::<FailingStepScene>(&mut best).unwrap_err();
        assert!(step_err.contains("broken-step") && step_err.contains("step failed"));
    }

    /// Every `simbiguity-physics-view` `WalkScene` implementation builds,
    /// steps one frame, and encodes non-empty draw words cleanly.
    #[test]
    fn all_physics_view_walk_scenes_build_step_and_encode() {
        fn check_scene<S: WalkScene>(expected_name: &str) {
            assert_eq!(S::NAME, expected_name);
            let mut scene = S::build().expect("scene builds");
            scene.step_frame(1.0 / 60.0).expect("scene steps");
            let words = scene.encode_frame(320, 180);
            assert!(!words.is_empty(), "{} encoded zero words", S::NAME);
        }

        check_scene::<Smooth>("smoothness");
        check_scene::<Mechanisms>("mechanisms");
        check_scene::<Breakage>("breakage");
        check_scene::<GranularDemo>("granular");
        check_scene::<SoftBodies>("softbody");
        check_scene::<Hands>("hands");
    }

    /// `merge_walks_until_settled` strips a transient noisy round via per-frame
    /// minimum while never masking a persistent stutter present on every walk.
    #[test]
    fn merge_walks_strips_transient_noise_but_keeps_persistent_stutter() {
        let mut walk_idx = 0usize;
        let mut pauses = 0usize;
        let settled = merge_walks_until_settled::<()>(
            3,
            MAX_SETTLE_ROUNDS,
            |best| {
                for (i, slot) in best.iter_mut().enumerate() {
                    let cost = if walk_idx < 3 && i < 12 { 30.0 } else { 10.0 };
                    *slot = slot.min(cost);
                }
                walk_idx += 1;
                Ok(())
            },
            || pauses += 1,
        )
        .unwrap();
        assert_eq!(pauses, 1);
        assert!(p99_ratio(&settled) <= P99_RATIO_BUDGET);

        let mut stutter_pauses = 0usize;
        let stutter = merge_walks_until_settled::<()>(
            3,
            MAX_SETTLE_ROUNDS,
            |best| {
                for (i, slot) in best.iter_mut().enumerate() {
                    let cost = if i < 12 { 30.0 } else { 10.0 };
                    *slot = slot.min(cost);
                }
                Ok(())
            },
            || stutter_pauses += 1,
        )
        .unwrap();
        assert_eq!(stutter_pauses, MAX_SETTLE_ROUNDS);
        assert!(p99_ratio(&stutter) > P99_RATIO_BUDGET);
    }
}
