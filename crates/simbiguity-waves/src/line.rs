//! A one-dimensional wave medium on a fixed grid: the shared solver behind
//! [`crate::WaveString`] and [`crate::Pipe`].
//!
//! ## The equation
//!
//! A taut string and the air in a pipe obey the same **wave equation**:
//!
//! ```text
//! ∂²y/∂t² = c² ∂²y/∂x²  −  κ² ∂⁴y/∂x⁴  −  2σ ∂y/∂t
//! ```
//!
//! `y` is the string's sideways displacement (or the air's pressure), `c` is
//! the wave speed, `κ` adds bending stiffness (which makes high harmonics
//! run slightly sharp, the "inharmonicity" of a piano), and `σ` is a damping
//! rate that makes the sound die away.
//!
//! ## The scheme
//!
//! The line is cut into `segments` equal pieces of width `dx`, giving
//! `segments + 1` nodes. Time moves in steps of `dt`. Each second derivative
//! is replaced by a centred difference (second-order accurate in both time
//! and space), which gives the classic explicit **leapfrog** update:
//!
//! ```text
//! y⁺ = (2y − (1 − σdt)·y⁻ + C²·(y[i+1] − 2y[i] + y[i−1]) − μ²·Δ⁴y) / (1 + σdt)
//! ```
//!
//! with Courant number `C = c·dt/dx` and stiffness number `μ = κ·dt/dx²`.
//!
//! ## Stability
//!
//! The scheme is stable only when `C² + 4μ² ≤ 1` (for a plain wave, simply
//! `C ≤ 1`): a wave may not cross more than one cell per step. That is the
//! **Courant–Friedrichs–Lewy (CFL) condition**, and breaking it is reported
//! as [`WaveError::CflViolated`] rather than left to blow up. At exactly
//! `C = 1` (and no stiffness) the scheme is not just stable but exact.
//!
//! ## Ends
//!
//! A [`End::Fixed`] end is held at zero (a string tied to a bridge, or the
//! pressure at an open pipe end). A [`End::Free`] end has zero slope (a
//! pressure maximum at a closed pipe end). Both are applied with a mirror
//! "ghost" node beyond the end: odd for fixed, even for free.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{FixedClock, Seconds};

use crate::error::{non_negative, positive, WaveError};

/// What holds one end of a [`Line`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Held at zero displacement (Dirichlet). A string's bridge; the
    /// pressure node at an open pipe end.
    Fixed,
    /// Free to move with zero slope (Neumann). The pressure antinode at a
    /// closed pipe end.
    Free,
}

/// The physical and numerical description of a [`Line`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineParams {
    /// Length in metres.
    pub length: f64,
    /// Wave speed `c` in metres per second.
    pub wave_speed: f64,
    /// Number of equal segments the line is cut into (nodes = segments + 1).
    pub segments: usize,
    /// The fixed time step in seconds.
    pub dt: f64,
    /// Damping rate `σ` in 1/s: amplitudes fall as `e^(−σt)`. Zero is lossless.
    pub damping: f64,
    /// Bending stiffness `κ` in m²/s. Zero is a perfectly flexible line.
    pub stiffness: f64,
    /// What holds the left end (x = 0).
    pub left: End,
    /// What holds the right end (x = length).
    pub right: End,
}

/// A change requested of a [`Line`] from outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineInput {
    /// Pull the line into a triangle peaking at `position` metres with
    /// height `amplitude`, then let go from rest. A guitar pluck.
    Pluck {
        /// Where the pluck happens, in metres from the left end.
        position: f64,
        /// The height of the pluck.
        amplitude: f64,
    },
    /// Reshape the line into a smooth bump `amplitude·e^(−((x−position)/width)²)`
    /// released from rest. A tap, or a puff of pressure into a pipe.
    Pulse {
        /// Centre of the bump, in metres from the left end.
        position: f64,
        /// Width of the bump in metres.
        width: f64,
        /// Height of the bump.
        amplitude: f64,
    },
    /// Bring the whole line to rest at zero.
    Silence,
}

/// A 1D wave medium stepped by the leapfrog scheme. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    params: LineParams,
    dx: f64,
    courant: f64,
    mu: f64,
    prev: Vec<f64>,
    cur: Vec<f64>,
    next: Vec<f64>,
    clock: FixedClock,
    steps: u64,
}

impl Line {
    /// Builds a line at rest, checking every parameter and the CFL limit.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] for a non-positive length, speed, time
    /// step or segment count (fewer than 2), or negative damping/stiffness;
    /// [`WaveError::StiffnessNeedsFixedEnds`] for stiffness with a free end;
    /// [`WaveError::CflViolated`] if the time step is too large to be stable.
    pub fn new(params: LineParams) -> Result<Line, WaveError> {
        positive(params.length, "length")?;
        positive(params.wave_speed, "wave speed")?;
        positive(params.dt, "time step")?;
        non_negative(params.damping, "damping")?;
        non_negative(params.stiffness, "stiffness")?;
        if params.segments < 2 {
            return Err(WaveError::InvalidParameter("segments (need at least 2)"));
        }
        if params.dt < 1e-9 {
            return Err(WaveError::InvalidParameter("time step (below 1 ns)"));
        }
        if params.stiffness > 0.0 && (params.left == End::Free || params.right == End::Free) {
            return Err(WaveError::StiffnessNeedsFixedEnds);
        }
        let dx = params.length / params.segments as f64;
        let courant = params.wave_speed * params.dt / dx;
        let mu = params.stiffness * params.dt / (dx * dx);
        let number = stability_number(courant, mu);
        // A hair of slack so that C = 1 computed as c·dt/dx with rounding
        // (e.g. 0.9999999999999999 vs 1.0000000000000002) is still accepted.
        if number > 1.0 + 1e-12 {
            return Err(WaveError::CflViolated {
                courant: number,
                limit: 1.0,
            });
        }
        let nodes = params.segments + 1;
        Ok(Line {
            params,
            dx,
            courant,
            mu,
            prev: vec![0.0; nodes],
            cur: vec![0.0; nodes],
            next: vec![0.0; nodes],
            clock: FixedClock::new(Seconds(params.dt)).with_max_steps(u32::MAX),
            steps: 0,
        })
    }

    /// The parameters this line was built from.
    pub fn params(&self) -> &LineParams {
        &self.params
    }

    /// Node spacing `dx` in metres.
    pub fn dx(&self) -> f64 {
        self.dx
    }

    /// The Courant number `C = c·dt/dx`: how many cells a wave crosses per step.
    pub fn courant(&self) -> f64 {
        self.courant
    }

    /// The combined stability number `√(C² + 4μ²)`; must be at most 1.
    pub fn stability(&self) -> f64 {
        stability_number(self.courant, self.mu)
    }

    /// The displacement at every node, left to right.
    pub fn displacement(&self) -> &[f64] {
        &self.cur
    }

    /// Steps taken since the line was built.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Simulated time in seconds.
    pub fn time(&self) -> f64 {
        self.steps as f64 * self.params.dt
    }

    /// The displacement at `x` metres, linearly interpolated between nodes.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if `x` is outside `[0, length]` or NaN.
    pub fn sample(&self, x: f64) -> Result<f64, WaveError> {
        if !(0.0..=self.params.length).contains(&x) {
            return Err(WaveError::OutOfBounds);
        }
        let s = x / self.dx;
        let last = self.params.segments;
        let i = (s as usize).min(last - 1);
        let t = s - i as f64;
        Ok(self.cur[i] * (1.0 - t) + self.cur[i + 1] * t)
    }

    /// Sets the shape from `f(x)` and releases it from rest (the previous
    /// step equals the current one). Fixed ends are held at zero.
    fn set_shape(&mut self, f: impl Fn(f64) -> f64) {
        for (i, y) in self.cur.iter_mut().enumerate() {
            *y = f(i as f64 * self.dx);
        }
        self.pin_fixed_ends();
        self.prev.copy_from_slice(&self.cur);
    }

    fn pin_fixed_ends(&mut self) {
        let last = self.params.segments;
        if self.params.left == End::Fixed {
            self.cur[0] = 0.0;
        }
        if self.params.right == End::Fixed {
            self.cur[last] = 0.0;
        }
    }

    /// Value at node index `i`, which may lie up to two nodes past an end:
    /// those ghost values mirror the line (odd for fixed, even for free).
    fn at(y: &[f64], i: isize, n: isize, left: End, right: End) -> f64 {
        if i < 0 {
            let v = y[(-i) as usize];
            if left == End::Fixed {
                -v
            } else {
                v
            }
        } else if i > n {
            let v = y[(2 * n - i) as usize];
            if right == End::Fixed {
                -v
            } else {
                v
            }
        } else {
            y[i as usize]
        }
    }

    /// Advances exactly one time step `dt`.
    pub fn advance(&mut self) {
        let n = self.params.segments as isize;
        let (left, right) = (self.params.left, self.params.right);
        let c2 = self.courant * self.courant;
        let mu2 = self.mu * self.mu;
        let loss = self.params.damping * self.params.dt;
        let stiff = self.params.stiffness > 0.0;
        let y = &self.cur;
        for i in 0..=n {
            let iu = i as usize;
            let fixed = (i == 0 && left == End::Fixed) || (i == n && right == End::Fixed);
            if fixed {
                self.next[iu] = 0.0;
                continue;
            }
            let at = |k: isize| Line::at(y, k, n, left, right);
            let here = y[iu];
            let lap = at(i + 1) - 2.0 * here + at(i - 1);
            let bend = if stiff {
                at(i + 2) - 4.0 * at(i + 1) + 6.0 * here - 4.0 * at(i - 1) + at(i - 2)
            } else {
                0.0
            };
            self.next[iu] =
                (2.0 * here - (1.0 - loss) * self.prev[iu] + c2 * lap - mu2 * bend) / (1.0 + loss);
        }
        core::mem::swap(&mut self.prev, &mut self.cur);
        core::mem::swap(&mut self.cur, &mut self.next);
        self.steps += 1;
    }

    /// The scheme's conserved energy, per unit of linear density (for a
    /// string, multiply by its mass per metre to get joules).
    ///
    /// It is the *discrete* energy of the leapfrog scheme, measured between
    /// the last two time levels:
    ///
    /// ```text
    /// E = ½ Σ w·((y − y⁻)/dt)²·dx  +  ½ c² Σ (Δy·Δy⁻)/dx  +  ½ κ² Σ w·(Δ²y·Δ²y⁻)/dx³
    /// ```
    ///
    /// With no damping it stays constant to rounding error at every step,
    /// which is a far sharper check of the solver than the textbook
    /// continuous energy (that one wobbles by a little at each step).
    pub fn energy(&self) -> f64 {
        let n = self.params.segments;
        let (left, right) = (self.params.left, self.params.right);
        let dt = self.params.dt;
        let dx = self.dx;
        let c2 = self.params.wave_speed * self.params.wave_speed;
        let k2 = self.params.stiffness * self.params.stiffness;
        let weight = |i: usize| {
            if (i == 0 && left == End::Free) || (i == n && right == End::Free) {
                0.5
            } else {
                1.0
            }
        };
        let mut kinetic = 0.0;
        for i in 0..=n {
            let v = (self.cur[i] - self.prev[i]) / dt;
            kinetic += weight(i) * v * v;
        }
        let mut tension = 0.0;
        for j in 0..n {
            tension += (self.cur[j + 1] - self.cur[j]) * (self.prev[j + 1] - self.prev[j]);
        }
        let mut bending = 0.0;
        if k2 > 0.0 {
            let ni = n as isize;
            for i in 0..=ni {
                let d2 = |y: &[f64]| {
                    Line::at(y, i + 1, ni, left, right) - 2.0 * y[i as usize]
                        + Line::at(y, i - 1, ni, left, right)
                };
                bending += weight(i as usize) * d2(&self.cur) * d2(&self.prev);
            }
        }
        0.5 * kinetic * dx + 0.5 * c2 * tension / dx + 0.5 * k2 * bending / (dx * dx * dx)
    }
}

/// `√(C² + 4μ²)`, the stability number of the stiff leapfrog scheme.
fn stability_number(courant: f64, mu: f64) -> f64 {
    simbiguity_math::float::sqrt(courant * courant + 4.0 * mu * mu)
}

impl simbiguity_core::Simulation for Line {
    type State = Line;
    type Input = LineInput;

    /// Advances by `dt` of simulated time, as a whole number of the line's
    /// own fixed steps (any remainder is banked for the next call).
    fn step(&mut self, dt: Seconds) {
        let count = self.clock.advance(dt);
        for _ in 0..count.steps {
            self.advance();
        }
    }

    fn apply(&mut self, input: LineInput) {
        let length = self.params.length;
        match input {
            LineInput::Pluck {
                position,
                amplitude,
            } => {
                let p = simbiguity_math::clamp_f64(position, self.dx, length - self.dx);
                self.set_shape(|x| {
                    if x <= p {
                        amplitude * x / p
                    } else {
                        amplitude * (length - x) / (length - p)
                    }
                });
            }
            LineInput::Pulse {
                position,
                width,
                amplitude,
            } => {
                let w = if width > 0.0 { width } else { self.dx };
                self.set_shape(|x| {
                    let u = (x - position) / w;
                    amplitude * simbiguity_math::float::exp(-u * u)
                });
            }
            LineInput::Silence => self.set_shape(|_| 0.0),
        }
    }

    fn state(&self) -> &Line {
        self
    }
}

impl simbiguity_core::Snapshot for Line {
    type Snapshot = Line;

    fn snapshot(&self) -> Line {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Line) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::{Simulation, Snapshot};

    /// A 1 m line of 100 segments at c = 100 m/s with dt = 0.1 ms: exactly
    /// one cell per step (C = 1).
    fn params(left: End, right: End) -> LineParams {
        LineParams {
            length: 1.0,
            wave_speed: 100.0,
            segments: 100,
            dt: 1.0e-4,
            damping: 0.0,
            stiffness: 0.0,
            left,
            right,
        }
    }

    fn line(left: End, right: End) -> Line {
        Line::new(params(left, right)).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The Courant number is c·dt/dx = 100 × 0.0001 / 0.01 = 1: one cell per step.
    #[test]
    fn courant_number_is_cells_per_step() {
        let l = line(End::Fixed, End::Fixed);
        assert!((l.dx() - 0.01).abs() < 1e-15);
        assert!((l.courant() - 1.0).abs() < 1e-12);
    }

    /// Doubling the time step to 0.2 ms asks a wave to cross two cells per
    /// step. That breaks the CFL condition, so `Line::new` refuses with
    /// `CflViolated { courant: 2, limit: 1 }` instead of building a line that
    /// would explode.
    #[test]
    fn line_refuses_a_step_past_the_cfl_limit() {
        let mut p = params(End::Fixed, End::Fixed);
        p.dt = 2.0e-4;
        match Line::new(p) {
            Err(WaveError::CflViolated { courant, limit }) => {
                assert!((courant - 2.0).abs() < 1e-9);
                assert_eq!(limit, 1.0);
            }
            other => panic!("expected a CFL error, got {other:?}"),
        }
    }

    /// Stiffness adds its own limit: C² + 4μ² ≤ 1. With C = 0.9 and
    /// μ = κ·dt/dx² = 0.25, the stability number is √(0.81 + 0.25) ≈ 1.03,
    /// just over, so the line is refused even though C alone is fine.
    #[test]
    fn stiffness_tightens_the_cfl_limit() {
        let mut p = params(End::Fixed, End::Fixed);
        p.dt = 0.9e-4;
        p.stiffness = 0.25 * p.length / 100.0 * p.length / 100.0 / p.dt;
        assert!(matches!(Line::new(p), Err(WaveError::CflViolated { .. })));
    }

    /// The bending model here assumes both ends are clamped, so asking for
    /// stiffness with a free end is an error, not a silent wrong answer.
    #[test]
    fn stiffness_with_a_free_end_is_refused() {
        let mut p = params(End::Fixed, End::Free);
        p.stiffness = 1.0e-3;
        assert_eq!(Line::new(p), Err(WaveError::StiffnessNeedsFixedEnds));
    }

    /// Fewer than two segments, or a zero length, cannot make a wave.
    #[test]
    fn degenerate_lines_are_refused() {
        let mut p = params(End::Fixed, End::Fixed);
        p.segments = 1;
        assert!(matches!(Line::new(p), Err(WaveError::InvalidParameter(_))));
        let mut p = params(End::Fixed, End::Fixed);
        p.length = 0.0;
        assert_eq!(Line::new(p), Err(WaveError::InvalidParameter("length")));
    }

    /// A bump released from rest splits into two halves running apart at c
    /// (d'Alembert's solution). At C = 1 the scheme moves a wave exactly one
    /// cell per step, so after 20 steps each half has moved 20 cells: the
    /// peaks sit at nodes 30 and 70, each half as tall as the original bump
    /// (to a few billionths, the small error of starting from rest).
    #[test]
    fn a_pulse_splits_and_travels_at_the_wave_speed() {
        let mut l = line(End::Fixed, End::Fixed);
        l.apply(LineInput::Pulse {
            position: 0.5,
            width: 0.03,
            amplitude: 1.0,
        });
        for _ in 0..20 {
            l.advance();
        }
        let y = l.displacement();
        assert!(
            (y[30] - 0.5).abs() < 1e-8 && (y[70] - 0.5).abs() < 1e-8,
            "{} {}",
            y[30],
            y[70]
        );
        assert!(y[50].abs() < 1e-3);
    }

    /// A wave hitting a fixed end (a string tied to a wall) bounces back
    /// upside down; at a free end it bounces back the right way up. Here a
    /// bump starts 20 cells from the right end and travels 40 steps, there
    /// and back.
    #[test]
    fn fixed_ends_invert_reflections_and_free_ends_do_not() {
        for (end, sign) in [(End::Fixed, -1.0), (End::Free, 1.0)] {
            let mut l = line(End::Fixed, end);
            l.apply(LineInput::Pulse {
                position: 0.8,
                width: 0.03,
                amplitude: 1.0,
            });
            for _ in 0..40 {
                l.advance();
            }
            // The left-going half is now at node 40; the reflected half also at 80.
            let y = l.displacement();
            assert!((y[80] - sign * 0.5).abs() < 1e-6, "{end:?}: {}", y[80]);
        }
    }

    /// With damping σ = 5 /s, amplitudes fall as e^(−σt), so energy (which
    /// goes as amplitude squared) falls as e^(−2σt). After 0.1 s that is
    /// e^(−1) ≈ 0.368 of the starting energy.
    #[test]
    fn damping_drains_energy_exponentially() {
        let mut p = params(End::Fixed, End::Fixed);
        p.damping = 5.0;
        p.dt = 0.5e-4;
        let mut l = Line::new(p).unwrap_or_else(|e| panic!("{e}"));
        l.apply(LineInput::Pluck {
            position: 0.3,
            amplitude: 0.01,
        });
        l.advance();
        let e0 = l.energy();
        for _ in 0..2000 {
            l.advance();
        }
        let ratio = l.energy() / e0;
        assert!((ratio - (-1.0_f64).exp()).abs() < 0.01, "ratio {ratio}");
    }

    /// `sample` interpolates between nodes: halfway between a node at 0.02
    /// and one at 0.0 reads 0.01. Outside the line is an error.
    #[test]
    fn sample_interpolates_and_checks_bounds() {
        let mut l = line(End::Fixed, End::Fixed);
        l.apply(LineInput::Pluck {
            position: 0.5,
            amplitude: 1.0,
        });
        // The pluck is a triangle: y = 2x on the left half.
        let y = l.sample(0.005).unwrap_or(f64::NAN);
        assert!((y - 0.01).abs() < 1e-12, "{y}");
        assert_eq!(l.sample(1.5), Err(WaveError::OutOfBounds));
        assert_eq!(l.sample(f64::NAN), Err(WaveError::OutOfBounds));
    }

    /// `Simulation::step` spends real time in whole fixed steps: 0.25 ms is
    /// two 0.1 ms steps with 0.05 ms banked, and the next 0.05 ms makes up a
    /// third step.
    #[test]
    fn step_banks_leftover_time() {
        let mut l = line(End::Fixed, End::Fixed);
        l.step(Seconds(2.5e-4));
        assert_eq!(l.steps(), 2);
        l.step(Seconds(0.5e-4));
        assert_eq!(l.steps(), 3);
    }

    /// Restoring a snapshot and replaying the same steps gives the same bits:
    /// the determinism that undo, replay and puzzle checking rely on.
    #[test]
    fn snapshot_replay_is_bit_identical() {
        let mut l = line(End::Fixed, End::Free);
        l.apply(LineInput::Pluck {
            position: 0.3,
            amplitude: 1.0,
        });
        let saved = l.snapshot();
        for _ in 0..500 {
            l.advance();
        }
        let first = l.displacement().to_vec();
        l.restore(&saved);
        for _ in 0..500 {
            l.advance();
        }
        assert_eq!(l.displacement(), first.as_slice());
    }

    /// `Silence` brings the whole line to rest with no energy left.
    #[test]
    fn silence_stills_the_line() {
        let mut l = line(End::Fixed, End::Fixed);
        l.apply(LineInput::Pluck {
            position: 0.3,
            amplitude: 1.0,
        });
        l.advance();
        l.apply(LineInput::Silence);
        assert!(l.displacement().iter().all(|y| *y == 0.0));
        assert_eq!(l.energy(), 0.0);
    }
}

#[cfg(test)]
#[path = "line_mode_test_helpers.rs"]
mod line_mode_test_helpers;

#[cfg(test)]
#[path = "line_dispersion_tests.rs"]
mod line_dispersion_tests;

#[cfg(test)]
#[path = "line_damping_tests.rs"]
mod line_damping_tests;
