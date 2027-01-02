//! The Vicsek (1995) model of self-propelled particles: the minimal teaching
//! model for the phase transition from disorder to collective order as angular
//! noise falls.
//!
//! Reference: T. Vicsek, A. Czirók, E. Ben-Jacob, I. Cohen & O. Shochet,
//! *Novel Type of Phase Transition in a System of Self-Driven Particles*,
//! Phys. Rev. Lett. **75**, 1226–1229 (1995).

use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{atan2, floor, sin_cos, sqrt};

use crate::error::{in_range, positive, FlockError};
use crate::neighbours::{resize_buf, PeriodicGrid2D};

/// One self-propelled particle in the 2D periodic Vicsek box `[0, L) × [0, L)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VicsekAgent {
    /// Horizontal position in `[0, L)`.
    pub x: f64,
    /// Vertical position in `[0, L)`.
    pub y: f64,
    /// Heading angle in radians (`[-π, π]`).
    pub theta: f64,
}

/// Observable state of a [`VicsekSim`].
#[derive(Debug, Clone, PartialEq)]
pub struct VicsekState {
    /// All agents in the periodic box.
    pub agents: Vec<VicsekAgent>,
    /// Periodic box side length `L = sqrt(N / density)`.
    pub box_size: f64,
    /// Constant particle step speed `v₀`.
    pub speed: f64,
    /// Metric interaction radius `r`.
    pub radius: f64,
    /// Angular noise amplitude `η ∈ [0, 2π]` (uniform in `[−η/2, +η/2]`).
    pub noise: f64,
    /// Current order parameter `φ = |Σ vᵢ| / (N·v₀) ∈ [0, 1]`.
    pub order_parameter: f64,
    /// Total discrete updates performed.
    pub steps: u64,
}

/// Inputs accepted by [`VicsekSim`] through [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VicsekInput {
    /// Sets the angular noise amplitude `η ∈ [0, 2π]`.
    SetNoise(f64),
    /// Sets the step speed `v₀ > 0`.
    SetSpeed(f64),
}

/// A seeded, deterministic 2D Vicsek (1995) simulation implementing
/// [`Simulation`] and [`Snapshot`].
#[derive(Debug)]
pub struct VicsekSim {
    state: VicsekState,
    rng: Rng,
    grid: PeriodicGrid2D,
    positions_buf: Vec<(f64, f64)>,
    trig_buf: Vec<(f64, f64)>,
    next_theta: Vec<f64>,
}

impl Clone for VicsekSim {
    fn clone(&self) -> Self {
        VicsekSim {
            state: self.state.clone(),
            rng: self.rng.clone(),
            grid: PeriodicGrid2D::new(),
            positions_buf: Vec::new(),
            trig_buf: Vec::new(),
            next_theta: Vec::new(),
        }
    }
}

impl PartialEq for VicsekSim {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state && self.rng == other.rng
    }
}

impl VicsekSim {
    /// Builds a Vicsek simulation of `count` agents at number `density` (`N / L²`),
    /// metric interaction `radius`, constant step `speed`, angular `noise`
    /// `η ∈ [0, 2π]`, and PCG32 `seed`.
    pub fn new(
        count: usize,
        density: f64,
        radius: f64,
        speed: f64,
        noise: f64,
        seed: u64,
    ) -> Result<VicsekSim, FlockError> {
        if count == 0 {
            return Err(FlockError::EmptyFlock);
        }
        positive(density, "density")?;
        positive(radius, "radius")?;
        positive(speed, "speed")?;
        in_range(noise, 0.0, TAU, "noise")?;

        let box_size = sqrt(count as f64 / density);
        let mut rng = Rng::new(seed);
        let mut agents = Vec::with_capacity(count);
        for _ in 0..count {
            let x = rng.next_f64() * box_size;
            let y = rng.next_f64() * box_size;
            let theta = rng.range(-PI, PI);
            agents.push(VicsekAgent { x, y, theta });
        }

        let order = compute_order_parameter(&agents);
        let mut sim = VicsekSim {
            state: VicsekState {
                agents,
                box_size,
                speed,
                radius,
                noise,
                order_parameter: order,
                steps: 0,
            },
            rng,
            grid: PeriodicGrid2D::new(),
            positions_buf: Vec::with_capacity(count),
            trig_buf: Vec::with_capacity(count),
            next_theta: Vec::with_capacity(count),
        };
        sim.sync_buffers();
        Ok(sim)
    }

    /// Standard textbook Vicsek setup: `count` agents, density `4.0`, radius `1.0`,
    /// speed `0.3` (matching Vicsek 1995 / Chaté et al. 2008), noise `η`, and `seed`.
    pub fn standard(count: usize, noise: f64, seed: u64) -> Result<VicsekSim, FlockError> {
        VicsekSim::new(count, 4.0, 1.0, 0.3, noise, seed)
    }

    /// Current order parameter `φ = |Σ vᵢ| / (N·v₀)` in `[0, 1]`.
    pub fn order_parameter(&self) -> f64 {
        self.state.order_parameter
    }

    /// All agents in the periodic box.
    pub fn agents(&self) -> &[VicsekAgent] {
        &self.state.agents
    }

    /// Periodic box side length `L`.
    pub fn box_size(&self) -> f64 {
        self.state.box_size
    }

    /// Current noise amplitude `η ∈ [0, 2π]`.
    pub fn noise(&self) -> f64 {
        self.state.noise
    }

    /// Sets the angular noise amplitude `η ∈ [0, 2π]`.
    pub fn set_noise(&mut self, noise: f64) -> Result<(), FlockError> {
        self.state.noise = in_range(noise, 0.0, TAU, "noise")?;
        Ok(())
    }

    /// Runs one synchronous discrete Vicsek update:
    /// 1. Average `(cos θ_j, sin θ_j)` over all agents `j` within periodic distance `r` (including `i`).
    /// 2. Perturb by uniform noise `Δθ ∈ [−η/2, +η/2]`.
    /// 3. Step position by `speed` along the new heading, wrapping modulo `L`.
    pub fn step_once(&mut self) {
        let n = self.state.agents.len();
        let l = self.state.box_size;
        let r2 = self.state.radius * self.state.radius;
        let noise = self.state.noise;

        self.sync_buffers();
        self.grid.rebuild(&self.positions_buf, l, self.state.radius);
        resize_buf(&mut self.next_theta, n, 0.0);

        for i in 0..n {
            let mean_angle = self.mean_neighbour_heading(i, r2);
            self.next_theta[i] = if noise > 0.0 {
                let delta = (self.rng.next_f64() - 0.5) * noise;
                wrap_angle(mean_angle + delta)
            } else {
                mean_angle
            };
        }

        self.advance_agents();
    }

    /// Computes the circular mean heading of all agents within periodic squared
    /// distance `r2` of agent `i` (including `i`). Preserves `i`'s exact heading
    /// when `i` has no other neighbour within `r2` or when neighbour headings cancel.
    fn mean_neighbour_heading(&self, i: usize, r2: f64) -> f64 {
        let l = self.state.box_size;
        let half_l = 0.5 * l;
        let (xi, yi) = self.positions_buf[i];
        let mut sum_sin = 0.0;
        let mut sum_cos = 0.0;
        let mut count = 0usize;

        self.grid.for_each_candidate(xi, yi, l, |j| {
            let (xj, yj) = self.positions_buf[j];
            let dx = min_image_delta(xj - xi, l, half_l);
            let dy = min_image_delta(yj - yi, l, half_l);
            if dx * dx + dy * dy <= r2 {
                let (sj, cj) = self.trig_buf[j];
                sum_sin += sj;
                sum_cos += cj;
                count += 1;
            }
        });

        if count <= 1 || (sum_sin == 0.0 && sum_cos == 0.0) {
            self.state.agents[i].theta
        } else {
            atan2(sum_sin, sum_cos)
        }
    }

    /// Applies `next_theta` to all agents, advances their wrapped positions by
    /// `speed`, and updates `order_parameter` and `steps`.
    fn advance_agents(&mut self) {
        let n = self.state.agents.len();
        let l = self.state.box_size;
        let speed = self.state.speed;
        let mut total_sin = 0.0;
        let mut total_cos = 0.0;
        for (agent, &theta) in self.state.agents.iter_mut().zip(self.next_theta.iter()) {
            let (s, c) = sin_cos(theta);
            agent.theta = theta;
            agent.x = wrap_periodic(agent.x + speed * c, l);
            agent.y = wrap_periodic(agent.y + speed * s, l);
            total_sin += s;
            total_cos += c;
        }
        self.state.order_parameter = sqrt(total_sin * total_sin + total_cos * total_cos) / n as f64;
        self.state.steps += 1;
    }

    #[inline(never)]
    fn sync_buffers(&mut self) {
        let n = self.state.agents.len();
        resize_buf(&mut self.positions_buf, n, (0.0, 0.0));
        resize_buf(&mut self.trig_buf, n, (0.0, 0.0));
        for i in 0..n {
            let a = self.state.agents[i];
            self.positions_buf[i] = (a.x, a.y);
            self.trig_buf[i] = sin_cos(a.theta);
        }
    }
}

/// Computes `φ = |Σ (cos θᵢ, sin θᵢ)| / N` for `agents`.
pub fn compute_order_parameter(agents: &[VicsekAgent]) -> f64 {
    if agents.is_empty() {
        return 0.0;
    }
    let mut sum_sin = 0.0;
    let mut sum_cos = 0.0;
    for a in agents {
        let (s, c) = sin_cos(a.theta);
        sum_sin += s;
        sum_cos += c;
    }
    sqrt(sum_sin * sum_sin + sum_cos * sum_cos) / agents.len() as f64
}

/// Returns the signed minimum-image displacement in `[-l/2, l/2]` on a periodic
/// axis of length `l` (with `half_l = 0.5 * l`).
#[inline]
fn min_image_delta(delta: f64, l: f64, half_l: f64) -> f64 {
    if delta > half_l {
        delta - l
    } else if delta < -half_l {
        delta + l
    } else {
        delta
    }
}

/// Wraps a coordinate into `[0, l)` without relying on `std` float methods.
#[inline]
fn wrap_periodic(x: f64, l: f64) -> f64 {
    let r = x - floor(x / l) * l;
    if r >= l {
        0.0
    } else if r < 0.0 {
        r + l
    } else {
        r
    }
}

/// Wraps an angle into `[-π, π]`.
#[inline]
fn wrap_angle(mut a: f64) -> f64 {
    while a > PI {
        a -= TAU;
    }
    while a < -PI {
        a += TAU;
    }
    a
}

impl Simulation for VicsekSim {
    type State = VicsekState;
    type Input = VicsekInput;

    fn step(&mut self, dt: Seconds) {
        if dt.0.is_finite() && dt.0 > 0.0 {
            self.step_once();
        }
    }

    fn apply(&mut self, input: VicsekInput) {
        match input {
            VicsekInput::SetNoise(eta) => {
                if eta.is_finite() {
                    self.state.noise = eta.clamp(0.0, TAU);
                }
            }
            VicsekInput::SetSpeed(v) => {
                if v.is_finite() && v > 0.0 {
                    self.state.speed = v;
                }
            }
        }
    }

    fn state(&self) -> &VicsekState {
        &self.state
    }
}

impl Snapshot for VicsekSim {
    type Snapshot = VicsekSim;

    fn snapshot(&self) -> VicsekSim {
        self.clone()
    }

    fn restore(&mut self, snapshot: &VicsekSim) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use super::{min_image_delta, VicsekAgent, VicsekSim};

    /// Verifies `min_image_delta` leaves interior offsets untouched and wraps
    /// offsets crossing either periodic seam into `[-L/2, L/2]`.
    #[test]
    fn min_image_delta_wraps_periodic_displacements() {
        let l = 10.0;
        let half = 5.0;
        assert_eq!(min_image_delta(0.0, l, half), 0.0);
        assert_eq!(min_image_delta(2.5, l, half), 2.5);
        assert_eq!(min_image_delta(-3.0, l, half), -3.0);
        assert_eq!(min_image_delta(half, l, half), half);
        assert_eq!(min_image_delta(-half, l, half), -half);
        assert!((min_image_delta(9.7, l, half) - (-0.3)).abs() < 1e-12);
        assert!((min_image_delta(-9.4, l, half) - 0.6).abs() < 1e-12);
    }

    /// Verifies `mean_neighbour_heading` preserves an isolated agent's heading
    /// bit-identically (no `atan2(sin, cos)` ULP drift), averages neighbours across
    /// periodic seams, ignores distant agents, and falls back on exact cancellation.
    #[test]
    fn mean_neighbour_heading_handles_isolated_periodic_and_cancelling_neighbours() {
        // Isolated agent with an angle where `atan2(sin θ, cos θ)` drifts by 1 ULP.
        let mut sim = VicsekSim::new(1, 0.01, 1.0, 0.3, 0.0, 3).expect("valid lone sim");
        let theta0 = sim.state.agents[0].theta;
        sim.sync_buffers();
        sim.grid
            .rebuild(&sim.positions_buf, sim.state.box_size, sim.state.radius);
        assert_eq!(
            sim.mean_neighbour_heading(0, 1.0).to_bits(),
            theta0.to_bits(),
            "isolated agent heading must stay bit-identical"
        );

        // Two agents across the periodic x-seam within r = 1.0, plus one far agent.
        let mut pair = VicsekSim::new(3, 0.03, 1.0, 0.3, 0.0, 1).expect("valid 3-agent sim");
        let l = pair.state.box_size;
        pair.state.agents = alloc::vec![
            VicsekAgent {
                x: 0.2,
                y: 5.0,
                theta: 0.0,
            },
            VicsekAgent {
                x: l - 0.2,
                y: 5.0,
                theta: FRAC_PI_2,
            },
            VicsekAgent {
                x: 0.5 * l,
                y: 0.5 * l,
                theta: -1.234_567_89,
            },
        ];
        pair.sync_buffers();
        pair.grid
            .rebuild(&pair.positions_buf, pair.state.box_size, pair.state.radius);
        assert!((pair.mean_neighbour_heading(0, 1.0) - FRAC_PI_4).abs() < 1e-12);
        assert_eq!(
            pair.mean_neighbour_heading(2, 1.0).to_bits(),
            (-1.234_567_89_f64).to_bits()
        );

        // Exact vector cancellation (`sum_sin == 0 && sum_cos == 0`) falls back to agent's own heading.
        pair.state.agents[0].theta = 0.75;
        pair.trig_buf[0] = (1.0, 0.0);
        pair.trig_buf[1] = (-1.0, 0.0);
        assert_eq!(
            pair.mean_neighbour_heading(0, 1.0).to_bits(),
            0.75_f64.to_bits()
        );
    }

    /// Verifies `advance_agents` steps positions along `next_theta`, wraps across
    /// both periodic boundaries, computes the order parameter, and increments `steps`.
    #[test]
    fn advance_agents_moves_wraps_and_updates_order_and_steps() {
        let mut sim = VicsekSim::new(2, 0.02, 1.0, 0.5, 0.0, 1).expect("valid 2-agent sim");
        let l = sim.state.box_size;
        sim.state.agents = alloc::vec![
            VicsekAgent {
                x: l - 0.2,
                y: 0.1,
                theta: 0.0,
            },
            VicsekAgent {
                x: 0.2,
                y: 0.1,
                theta: 0.0,
            },
        ];
        sim.next_theta = alloc::vec![0.0, 0.0];
        sim.advance_agents();

        assert_eq!(sim.state.steps, 1);
        assert!((sim.state.order_parameter - 1.0).abs() < 1e-12);
        assert!((sim.state.agents[0].x - 0.3).abs() < 1e-12);
        assert!((sim.state.agents[1].x - 0.7).abs() < 1e-12);

        // Antiparallel headings yield zero order parameter and wrap below 0.
        sim.state.agents[1].x = 0.1;
        sim.next_theta = alloc::vec![0.0, PI];
        sim.advance_agents();
        assert_eq!(sim.state.steps, 2);
        assert!(sim.state.order_parameter < 1e-12);
        assert!((sim.state.agents[1].x - (l - 0.4)).abs() < 1e-12);
    }
}
