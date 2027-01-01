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
        let half_l = 0.5 * l;
        let r2 = self.state.radius * self.state.radius;
        let noise = self.state.noise;
        let speed = self.state.speed;

        self.sync_buffers();
        self.grid.rebuild(&self.positions_buf, l, self.state.radius);
        resize_buf(&mut self.next_theta, n, 0.0);

        for i in 0..n {
            let (xi, yi) = self.positions_buf[i];
            let mut sum_sin = 0.0;
            let mut sum_cos = 0.0;

            self.grid.for_each_candidate(xi, yi, l, |j| {
                let (xj, yj) = self.positions_buf[j];
                let mut dx = xj - xi;
                let mut dy = yj - yi;
                if dx > half_l {
                    dx -= l;
                } else if dx < -half_l {
                    dx += l;
                }
                if dy > half_l {
                    dy -= l;
                } else if dy < -half_l {
                    dy += l;
                }
                if dx * dx + dy * dy <= r2 {
                    let (sj, cj) = self.trig_buf[j];
                    sum_sin += sj;
                    sum_cos += cj;
                }
            });

            let mean_angle = if sum_sin == 0.0 && sum_cos == 0.0 {
                self.state.agents[i].theta
            } else {
                atan2(sum_sin, sum_cos)
            };
            let delta = if noise > 0.0 {
                (self.rng.next_f64() - 0.5) * noise
            } else {
                0.0
            };
            self.next_theta[i] = wrap_angle(mean_angle + delta);
        }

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
