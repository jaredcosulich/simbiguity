//! Exact finite Markov-chain stationary distribution solver for `D`-down 1-up
//! linear-lattice adaptive staircases.
//!
//! For a `D`-down 1-up [`StaircaseRule`] on a linear stimulus lattice
//! `[lattice_min, lattice_min + step, ..., <= lattice_max]`, the joint process
//! `(level_index, correct_streak)` is a finite Markov chain of size
//! `n_levels × down`. Solving its stationary distribution directly avoids
//! Levitt's (1971) small-step approximation and yields exact long-run level
//! occupancy, mean stimulus, spread, and trial-averaged proportion correct.

use alloc::{vec, vec::Vec};
use simbiguity_math::{clamp_f64, float};

use crate::error::{check_finite, check_positive, PerceptionError};
use crate::psychometric::{PsychometricFunction, StaircaseRule};

const MAX_LATTICE_STEPS: f64 = 1_000_000.0;
const MAX_POWER_ITERS: usize = 200_000;
const CONVERGENCE_TOL: f64 = 1e-15;

impl StaircaseRule {
    /// Computes the exact stationary distribution over linear lattice levels
    /// `[lattice_min, lattice_min + step, ..., <= lattice_max]` for a `D`-down
    /// 1-up staircase observing `observer`.
    ///
    /// Models the `(level, correct_streak)` Markov chain of size
    /// `n_levels × down` matching [`crate::Staircase::record_response`] with
    /// clamping at the lattice walls, and solves for its stationary vector by
    /// damped (lazy) power iteration (`P_lazy = (I + P) / 2`) so near-periodic
    /// birth–death chains such as 1-down 1-up converge rapidly. Returns
    /// `(stimulus_level, stationary_probability)` pairs in ascending level order.
    ///
    /// Rejects rules with `down == 0` or `up != 1`, non-finite or inverted
    /// bounds (`lattice_min >= lattice_max`), and non-positive `step`.
    pub fn stationary_levels(
        self,
        observer: PsychometricFunction,
        lattice_min: f64,
        lattice_max: f64,
        step: f64,
    ) -> Result<Vec<(f64, f64)>, PerceptionError> {
        if self.down == 0 || self.up != 1 {
            return Err(PerceptionError::InvalidStaircaseRule {
                down: self.down,
                up: self.up,
            });
        }
        let levels = build_linear_lattice(lattice_min, lattice_max, step)?;
        if levels.len() == 1 {
            return Ok(vec![(levels[0], 1.0)]);
        }

        let down = self.down as usize;
        let n_states =
            levels
                .len()
                .checked_mul(down)
                .ok_or(PerceptionError::InvalidStaircaseRule {
                    down: self.down,
                    up: self.up,
                })?;

        let probs: Vec<f64> = levels
            .iter()
            .map(|&x| clamp_f64(observer.eval(x), 0.0, 1.0))
            .collect();

        let mut dist = vec![1.0 / n_states as f64; n_states];
        let mut next = vec![0.0; n_states];

        for _ in 0..MAX_POWER_ITERS {
            staircase_chain_step(&probs, down, &dist, &mut next);
            if damp_and_normalize(&mut dist, &next) <= CONVERGENCE_TOL {
                break;
            }
        }

        Ok(marginalize_levels(&levels, down, &dist))
    }
}

/// Validates `[lattice_min, lattice_max]` and `step`, returning the ascending
/// linear stimulus lattice clamped to `lattice_max`.
fn build_linear_lattice(
    lattice_min: f64,
    lattice_max: f64,
    step: f64,
) -> Result<Vec<f64>, PerceptionError> {
    let lo = check_finite("lattice_min", lattice_min)?;
    let hi = check_finite("lattice_max", lattice_max)?;
    if lo >= hi {
        return Err(PerceptionError::InvalidRange { lo, hi });
    }
    let step = check_positive("step", step)?;

    let raw_steps = (hi - lo) / step;
    if !raw_steps.is_finite() || raw_steps < 0.0 || raw_steps > MAX_LATTICE_STEPS {
        return Err(PerceptionError::InvalidRange { lo, hi });
    }
    let n_steps = float::floor(raw_steps + 1e-9) as usize;
    let n_levels = n_steps + 1;
    let levels = (0..n_levels)
        .map(|k| (lo + k as f64 * step).min(hi))
        .collect();
    Ok(levels)
}

/// Applies one transition of the `D`-down 1-up `(level, correct_streak)` chain
/// from `dist` into `next`, clamping transitions at the lower and upper walls.
fn staircase_chain_step(probs: &[f64], down: usize, dist: &[f64], next: &mut [f64]) {
    let n_levels = probs.len();
    next.fill(0.0);
    for (k, &p) in probs.iter().enumerate() {
        let q = 1.0 - p;
        let k_down = k.saturating_sub(1);
        let k_up = if k + 1 < n_levels {
            k + 1
        } else {
            n_levels - 1
        };
        let base = k * down;
        for streak in 0..down {
            let mass = dist[base + streak];
            if mass == 0.0 {
                continue;
            }
            if streak + 1 < down {
                next[base + streak + 1] += mass * p;
            } else {
                next[k_down * down] += mass * p;
            }
            next[k_up * down] += mass * q;
        }
    }
}

/// Applies lazy damping `dist <- 0.5 * (dist + next)`, renormalizes `dist` to
/// unit probability mass, and returns the L-infinity update delta.
fn damp_and_normalize(dist: &mut [f64], next: &[f64]) -> f64 {
    let mut max_diff = 0.0_f64;
    let mut total = 0.0_f64;
    for (cur, nxt) in dist.iter_mut().zip(next.iter()) {
        let damped = 0.5 * (*cur + *nxt);
        let diff = float::abs(damped - *cur);
        if diff > max_diff {
            max_diff = diff;
        }
        *cur = damped;
        total += damped;
    }
    if total > 0.0 {
        let inv = 1.0 / total;
        for cur in dist.iter_mut() {
            *cur *= inv;
        }
    }
    max_diff
}

/// Marginalizes a `(level, correct_streak)` state distribution over streaks,
/// returning `(stimulus_level, probability)` pairs in ascending level order.
fn marginalize_levels(levels: &[f64], down: usize, dist: &[f64]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(levels.len());
    for (k, &x) in levels.iter().enumerate() {
        let base = k * down;
        let mut level_prob = 0.0;
        for streak in 0..down {
            level_prob += dist[base + streak];
        }
        out.push((x, level_prob));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `build_linear_lattice` constructs exact grid points for typical and single-step lattices and rejects invalid bounds or steps.
    #[test]
    fn build_linear_lattice_handles_valid_and_invalid_inputs() {
        let grid = build_linear_lattice(0.10, 0.50, 0.01).expect("valid 41-point lattice");
        assert_eq!(grid.len(), 41);
        assert!((grid[0] - 0.10).abs() <= 1e-15);
        assert!((grid[20] - 0.30).abs() <= 1e-15);
        assert!((grid[40] - 0.50).abs() <= 1e-15);

        // Step larger than span produces a 1-point lattice at lattice_min.
        let single = build_linear_lattice(0.20, 0.25, 0.10).expect("single-point lattice");
        assert_eq!(single, vec![0.20]);

        // Validation error branches
        assert!(matches!(
            build_linear_lattice(0.50, 0.10, 0.01),
            Err(PerceptionError::InvalidRange { .. })
        ));
        assert!(matches!(
            build_linear_lattice(0.30, 0.30, 0.01),
            Err(PerceptionError::InvalidRange { .. })
        ));
        assert!(matches!(
            build_linear_lattice(f64::NAN, 0.50, 0.01),
            Err(PerceptionError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            build_linear_lattice(0.10, f64::INFINITY, 0.01),
            Err(PerceptionError::NonFiniteInput { .. })
        ));
        assert!(matches!(
            build_linear_lattice(0.10, 0.50, 0.0),
            Err(PerceptionError::NonPositiveValue { .. })
        ));
        assert!(matches!(
            build_linear_lattice(0.10, 0.50, -0.01),
            Err(PerceptionError::NonPositiveValue { .. })
        ));
        assert!(matches!(
            build_linear_lattice(0.0, 1e9, 0.1),
            Err(PerceptionError::InvalidRange { .. })
        ));
    }

    /// Verifies `staircase_chain_step` moves streak and level mass accurately including clamping at both lattice boundaries.
    #[test]
    fn staircase_chain_step_preserves_mass_and_clamps_walls() {
        // 3 levels, 2-down 1-up -> 6 states: (k=0,s=0), (0,1), (1,0), (1,1), (2,0), (2,1)
        let probs = [0.2, 0.5, 0.8];
        let mut next = vec![0.0; 6];

        // Start all mass at (k=1, s=0): correct -> (1,1) with p=0.5; incorrect -> (2,0) with q=0.5
        let dist_mid = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        staircase_chain_step(&probs, 2, &dist_mid, &mut next);
        assert!((next[3] - 0.5).abs() <= 1e-15);
        assert!((next[4] - 0.5).abs() <= 1e-15);
        assert!((next.iter().sum::<f64>() - 1.0).abs() <= 1e-15);

        // Start all mass at (k=0, s=1): correct clamps at (0,0) with p=0.2; incorrect -> (1,0) with q=0.8
        let dist_lo = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        staircase_chain_step(&probs, 2, &dist_lo, &mut next);
        assert!((next[0] - 0.2).abs() <= 1e-15);
        assert!((next[2] - 0.8).abs() <= 1e-15);

        // Start all mass at (k=2, s=1): correct -> (1,0) with p=0.8; incorrect clamps at (2,0) with q=0.2
        let dist_hi = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        staircase_chain_step(&probs, 2, &dist_hi, &mut next);
        assert!((next[2] - 0.8).abs() <= 1e-15);
        assert!((next[4] - 0.2).abs() <= 1e-15);
    }

    /// Verifies `damp_and_normalize` averages distributions, reports exact L-infinity delta, and renormalizes total mass to one.
    #[test]
    fn damp_and_normalize_converges_and_renormalizes() {
        let mut dist = [1.0, 0.0];
        let next = [0.0, 1.0];
        let delta = damp_and_normalize(&mut dist, &next);
        assert!((delta - 0.5).abs() <= 1e-15);
        assert!((dist[0] - 0.5).abs() <= 1e-15);
        assert!((dist[1] - 0.5).abs() <= 1e-15);

        // Fixed point returns zero delta
        let fixed_next = [0.5, 0.5];
        let zero_delta = damp_and_normalize(&mut dist, &fixed_next);
        assert!(zero_delta <= 1e-15);

        // Slight drift in total mass is renormalized back to 1.0
        let mut drifted = [0.500_001, 0.500_001];
        let target = [0.500_001, 0.500_001];
        let _ = damp_and_normalize(&mut drifted, &target);
        assert!((drifted.iter().sum::<f64>() - 1.0).abs() <= 1e-15);
    }

    /// Verifies `marginalize_levels` sums all streak probabilities at each level and preserves ascending level order.
    #[test]
    fn marginalize_levels_sums_streaks_per_level() {
        let levels = [0.1, 0.2, 0.3];
        let dist = [0.05, 0.15, 0.10, 0.20, 0.30, 0.20];
        let marg = marginalize_levels(&levels, 2, &dist);
        assert_eq!(marg.len(), 3);
        assert!((marg[0].0 - 0.1).abs() <= 1e-15 && (marg[0].1 - 0.20).abs() <= 1e-15);
        assert!((marg[1].0 - 0.2).abs() <= 1e-15 && (marg[1].1 - 0.30).abs() <= 1e-15);
        assert!((marg[2].0 - 0.3).abs() <= 1e-15 && (marg[2].1 - 0.50).abs() <= 1e-15);
    }

    /// Verifies `StaircaseRule::stationary_levels` rejects invalid rules (`down == 0` or `up != 1`) and handles a single-level lattice.
    #[test]
    fn stationary_levels_rejects_unsupported_rules_and_handles_degenerate_lattice() {
        let observer =
            PsychometricFunction::try_cumulative_normal(0.30, 0.05, 0.0, 0.0).expect("valid");
        let zero_down = StaircaseRule { down: 0, up: 1 };
        assert!(matches!(
            zero_down.stationary_levels(observer, 0.10, 0.50, 0.01),
            Err(PerceptionError::InvalidStaircaseRule { down: 0, up: 1 })
        ));
        let two_up = StaircaseRule::try_new(2, 2).expect("valid rule");
        assert!(matches!(
            two_up.stationary_levels(observer, 0.10, 0.50, 0.01),
            Err(PerceptionError::InvalidStaircaseRule { down: 2, up: 2 })
        ));

        // Single-point lattice returns probability 1.0 at lattice_min
        let single = StaircaseRule::one_down_one_up()
            .stationary_levels(observer, 0.30, 0.305, 0.01)
            .expect("single-point lattice");
        assert_eq!(single, vec![(0.30, 1.0)]);
    }
}
