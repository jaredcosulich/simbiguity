//! Jones (2010) agent-based *Physarum polycephalum* slime-mould network model.
//!
//! Thousands of motorised plasmodial particles move over the shared
//! [`TrailField`], sensing chemoattractant at three forward angles (`-SA`,
//! `0`, `+SA`), rotating toward the strongest trail, stepping forward, and
//! depositing fresh attractant. Placed food nodes ("oat flakes") continuously
//! emit attractant so emergent protoplasmic veins self-organise into an
//! efficient, fault-tolerant transport web connecting the food sources.

use alloc::vec::Vec;
use core::f64::consts::TAU;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::StigmergyError;
use crate::trail::{BoundaryMode, TrailField};

/// One motorised plasmodium particle in the Jones (2010) *Physarum* model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlimeAgent {
    /// Position `x` in metres.
    pub x: f64,
    /// Position `z` in metres.
    pub z: f64,
    /// Heading angle in radians.
    pub heading: f64,
}

/// An oat-flake food emitter placed on the slime-mould dish.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OatFlake {
    /// Centre `x` coordinate in metres.
    pub x: f64,
    /// Centre `z` coordinate in metres.
    pub z: f64,
    /// Emitter radius in metres.
    pub radius: f64,
    /// Chemoattractant emission rate per step.
    pub emission: f64,
}

impl OatFlake {
    /// Creates an oat-flake emitter at `(x, z)`.
    pub fn new(x: f64, z: f64, radius: f64, emission: f64) -> Self {
        Self {
            x,
            z,
            radius,
            emission,
        }
    }
}

/// Configuration for a [`SlimeMould`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlimeMouldConfig {
    /// Trail grid width in cells.
    pub width: usize,
    /// Trail grid height in cells.
    pub height: usize,
    /// Cell spacing in metres.
    pub cell_size: f64,
    /// Number of motorised plasmodium agents.
    pub agent_count: usize,
    /// Forward sensor distance `SO` in metres.
    pub sensor_distance: f64,
    /// Left/right sensor offset angle `SA` in radians (typically `π/4` or `π/6`).
    pub sensor_angle: f64,
    /// Rotation angle `RA` applied per turn in radians.
    pub rotation_angle: f64,
    /// Forward displacement per canonical step in metres.
    pub step_size: f64,
    /// Chemoattractant deposited per agent per step.
    pub deposit_amount: f64,
    /// Per-step diffusion fraction `d` in `[0, 1]`.
    pub diffusion: f64,
    /// Per-step evaporation fraction `rho` in `[0, 1]`.
    pub evaporation: f64,
    /// Maximum concentration stored in a cell.
    pub max_concentration: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl Default for SlimeMouldConfig {
    fn default() -> Self {
        Self {
            width: 96,
            height: 64,
            cell_size: 1.0,
            agent_count: 2600,
            sensor_distance: 6.0,
            sensor_angle: 0.62,
            rotation_angle: 0.36,
            step_size: 0.8,
            deposit_amount: 1.0,
            diffusion: 0.22,
            evaporation: 0.055,
            max_concentration: 22.0,
            seed: 101,
        }
    }
}

/// Observable summary state returned by [`Simulation::state`] for [`SlimeMould`].
#[derive(Debug, Clone, PartialEq)]
pub struct SlimeMouldState {
    /// Steps executed.
    pub steps: u64,
    /// Elapsed simulated time in seconds.
    pub time: f64,
    /// Total chemoattractant mass currently in the trail field.
    pub total_trail: f64,
    /// Peak chemoattractant concentration in any cell.
    pub peak_trail: f64,
    /// Number of active oat-flake food sources.
    pub food_count: usize,
}

/// Inputs applied to a [`SlimeMould`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum SlimeMouldInput {
    /// Places an additional oat flake on the dish.
    AddFood(OatFlake),
    /// Moves oat flake `index` to `(x, z)`.
    MoveFood {
        /// Food index.
        index: usize,
        /// New `x` coordinate in metres.
        x: f64,
        /// New `z` coordinate in metres.
        z: f64,
    },
    /// Replaces all oat flakes with a new layout.
    SetFoods(Vec<OatFlake>),
    /// Updates per-step evaporation fraction `rho` in `[0, 1]`.
    SetEvaporation(f64),
    /// Updates sensor offset distance `SO`.
    SetSensorDistance(f64),
}

/// Complete bit-exact saved state of a [`SlimeMould`].
#[derive(Debug, Clone, PartialEq)]
pub struct SlimeMouldSnapshot {
    mould: SlimeMould,
}

/// Jones (2010) *Physarum polycephalum* agent swarm over a shared [`TrailField`].
#[derive(Debug, Clone, PartialEq)]
pub struct SlimeMould {
    config: SlimeMouldConfig,
    trail: TrailField,
    agents: Vec<SlimeAgent>,
    foods: Vec<OatFlake>,
    rng: Rng,
    state: SlimeMouldState,
}

impl SlimeMould {
    /// Creates a new *Physarum* agent simulation seeded with `foods` (oat flakes).
    pub fn new(config: SlimeMouldConfig, foods: Vec<OatFlake>) -> Result<Self, StigmergyError> {
        if config.agent_count == 0 {
            return Err(StigmergyError::NoAgents);
        }
        if !(config.sensor_distance.is_finite() && config.sensor_distance > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "sensor_distance",
                value: config.sensor_distance,
            });
        }
        if !(config.step_size.is_finite() && config.step_size > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "step_size",
                value: config.step_size,
            });
        }
        let trail = TrailField::new(config.width, config.height, config.cell_size, 1)?
            .with_boundary(BoundaryMode::Clamp)
            .with_max_concentration(config.max_concentration)?;
        let (wx, wz) = trail.world_size();
        let mut rng = Rng::new(config.seed);
        let mut agents = Vec::with_capacity(config.agent_count);

        // Seed agents around the food flakes (or uniformly across the dish if none).
        for idx in 0..config.agent_count {
            let (x, z) = if !foods.is_empty() && idx % 3 != 0 {
                let f = foods[idx % foods.len()];
                let a = rng.range(0.0, TAU);
                let r = float::sqrt(rng.next_f64()) * (f.radius + 6.0);
                let (s, c) = float::sin_cos(a);
                (
                    float::clamp_f64(f.x + r * c, 1.0, wx - 1.0),
                    float::clamp_f64(f.z + r * s, 1.0, wz - 1.0),
                )
            } else {
                (rng.range(2.0, wx - 2.0), rng.range(2.0, wz - 2.0))
            };
            agents.push(SlimeAgent {
                x,
                z,
                heading: rng.range(0.0, TAU),
            });
        }

        let state = SlimeMouldState {
            steps: 0,
            time: 0.0,
            total_trail: 0.0,
            peak_trail: 0.0,
            food_count: foods.len(),
        };
        Ok(Self {
            config,
            trail,
            agents,
            foods,
            rng,
            state,
        })
    }

    /// Creates a Tokyo-style ring of scattered oat flakes on a `96 × 64` dish
    /// so emergent veins self-organise between them (inspired by Tero et al. 2010).
    pub fn oat_flake_network(agent_count: usize, seed: u64) -> Result<Self, StigmergyError> {
        let config = SlimeMouldConfig {
            agent_count,
            seed,
            ..SlimeMouldConfig::default()
        };
        let foods = alloc::vec![
            OatFlake::new(47.0, 33.0, 2.8, 6.5), // central hub
            OatFlake::new(19.0, 20.0, 2.4, 5.5),
            OatFlake::new(36.0, 12.0, 2.3, 5.0),
            OatFlake::new(66.0, 15.0, 2.4, 5.5),
            OatFlake::new(81.0, 31.0, 2.4, 5.5),
            OatFlake::new(71.0, 51.0, 2.4, 5.5),
            OatFlake::new(42.0, 53.0, 2.3, 5.0),
            OatFlake::new(17.0, 44.0, 2.4, 5.5),
        ];
        Self::new(config, foods)
    }

    /// Cheap bilinear point query of chemoattractant concentration at `(x, z)`.
    #[inline]
    pub fn trail_at(&self, x: f64, z: f64) -> f64 {
        self.trail.trail_at(0, x, z)
    }

    /// Read-only access to the underlying shared [`TrailField`].
    pub fn trail(&self) -> &TrailField {
        &self.trail
    }

    /// Slice of all plasmodium agents.
    pub fn agents(&self) -> &[SlimeAgent] {
        &self.agents
    }

    /// Slice of placed oat-flake food sources.
    pub fn food_sources(&self) -> &[OatFlake] {
        &self.foods
    }

    /// Active configuration.
    pub fn config(&self) -> SlimeMouldConfig {
        self.config
    }

    fn emit_food_chemoattractant(&mut self) {
        let cs = self.config.cell_size;
        for food in &self.foods {
            let r = food.radius;
            let r2 = r * r;
            let min_x = float::floor((food.x - r) / cs).max(0.0) as usize;
            let max_x = (float::floor((food.x + r) / cs) as usize).min(self.config.width - 1);
            let min_z = float::floor((food.z - r) / cs).max(0.0) as usize;
            let max_z = (float::floor((food.z + r) / cs) as usize).min(self.config.height - 1);
            for iz in min_z..=max_z {
                let cz = (iz as f64 + 0.5) * cs;
                for ix in min_x..=max_x {
                    let cx = (ix as f64 + 0.5) * cs;
                    let dx = cx - food.x;
                    let dz = cz - food.z;
                    if dx * dx + dz * dz <= r2 {
                        self.trail.deposit(0, cx, cz, food.emission);
                    }
                }
            }
        }
    }

    fn step_once(&mut self, step_scale: f64) {
        let cfg = self.config;
        let (wx, wz) = self.trail.world_size();
        let move_dist = cfg.step_size * step_scale;

        // 1. Food flakes emit steady chemoattractant.
        self.emit_food_chemoattractant();

        // 2. Motor stage: sense FL / F / FR, rotate (Jones 2010), move, deposit.
        let n = self.agents.len();
        for i in 0..n {
            let mut ag = self.agents[i];

            let (fl_s, fl_c) = float::sin_cos(ag.heading + cfg.sensor_angle);
            let (f_s, f_c) = float::sin_cos(ag.heading);
            let (fr_s, fr_c) = float::sin_cos(ag.heading - cfg.sensor_angle);

            let fl = self.trail.trail_at(
                0,
                ag.x + fl_c * cfg.sensor_distance,
                ag.z + fl_s * cfg.sensor_distance,
            );
            let f = self.trail.trail_at(
                0,
                ag.x + f_c * cfg.sensor_distance,
                ag.z + f_s * cfg.sensor_distance,
            );
            let fr = self.trail.trail_at(
                0,
                ag.x + fr_c * cfg.sensor_distance,
                ag.z + fr_s * cfg.sensor_distance,
            );

            if f > fl && f > fr {
                // Keep heading.
            } else if f < fl && f < fr {
                if self.rng.chance(0.5) {
                    ag.heading += cfg.rotation_angle;
                } else {
                    ag.heading -= cfg.rotation_angle;
                }
            } else if fl < fr {
                ag.heading -= cfg.rotation_angle;
            } else if fr < fl {
                ag.heading += cfg.rotation_angle;
            }

            let (ms, mc) = float::sin_cos(ag.heading);
            let nx = ag.x + mc * move_dist;
            let nz = ag.z + ms * move_dist;

            if nx < 3.0 || nx >= wx - 3.0 || nz < 3.0 || nz >= wz - 3.0 {
                // Soft reflection back toward dish interior so veins stay inside the petri dish.
                let to_center = float::atan2(wz * 0.5 - ag.z, wx * 0.5 - ag.x);
                ag.heading = to_center + self.rng.range(-0.9, 0.9);
                ag.x = float::clamp_f64(nx, 3.0, wx - 3.01);
                ag.z = float::clamp_f64(nz, 3.0, wz - 3.01);
            } else {
                ag.x = nx;
                ag.z = nz;
            }

            // Subtle organic curvature jitter so veins branch naturally instead of locking to axes.
            ag.heading += self.rng.normal() * 0.04;

            self.trail.deposit(0, ag.x, ag.z, cfg.deposit_amount);
            self.agents[i] = ag;
        }

        // 3. Diffuse & evaporate chemoattractant.
        let _ = self
            .trail
            .diffuse_and_evaporate(cfg.diffusion, cfg.evaporation, None);

        self.state.steps = self.state.steps.saturating_add(1);
        self.state.total_trail = self.trail.total_mass(0);
        self.state.peak_trail = self.trail.max_value(0);
        self.state.food_count = self.foods.len();
    }
}

impl Simulation for SlimeMould {
    type State = SlimeMouldState;
    type Input = SlimeMouldInput;

    fn step(&mut self, dt: Seconds) {
        let secs = dt.get();
        if !(secs.is_finite() && secs > 0.0) {
            return;
        }
        let scale = float::clamp_f64(secs * 30.0, 0.1, 2.0);
        self.step_once(scale);
        self.state.time += secs;
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SlimeMouldInput::AddFood(flake) => {
                if flake.x.is_finite() && flake.z.is_finite() && flake.radius > 0.0 {
                    self.foods.push(flake);
                    self.state.food_count = self.foods.len();
                }
            }
            SlimeMouldInput::MoveFood { index, x, z } => {
                if let Some(flake) = self.foods.get_mut(index) {
                    if x.is_finite() && z.is_finite() {
                        let (wx, wz) = self.trail.world_size();
                        flake.x = float::clamp_f64(x, 2.0, wx - 2.0);
                        flake.z = float::clamp_f64(z, 2.0, wz - 2.0);
                    }
                }
            }
            SlimeMouldInput::SetFoods(foods) => {
                self.foods = foods;
                self.state.food_count = self.foods.len();
            }
            SlimeMouldInput::SetEvaporation(rho) => {
                if rho.is_finite() && (0.0..=1.0).contains(&rho) {
                    self.config.evaporation = rho;
                }
            }
            SlimeMouldInput::SetSensorDistance(so) => {
                if so.is_finite() && so > 0.5 {
                    self.config.sensor_distance = so;
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for SlimeMould {
    type Snapshot = SlimeMouldSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        SlimeMouldSnapshot {
            mould: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.mould.clone();
    }
}
