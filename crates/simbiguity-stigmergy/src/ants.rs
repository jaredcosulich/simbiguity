//! Ant colony foraging and the Deneubourg double-bridge experiment.
//!
//! Each ant carries no global map and follows no leader. Outbound ants leave
//! the nest depositing a `HOME` pheromone while sensing `FOOD` pheromone; once
//! an ant collects food it reverses, deposits `FOOD` pheromone, and follows
//! `HOME` pheromone back to the nest. At branches and sensor comparisons, ants
//! apply the nonlinear Deneubourg choice rule
//! `P_A = (k + A)^n / ((k + A)^n + (k + B)^n)` (Goss et al. 1989), which
//! amplifies the faster round-trip rate on the shorter branch until > 80% of
//! traffic locks onto the shortcut.

mod presets;
mod step;
mod types;

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::StigmergyError;
use crate::trail::{BoundaryMode, TrailField};

use types::validate_colony_config;
pub use types::{
    deneubourg_choice_probability, Ant, BridgeMonitor, ColonyConfig, ColonyInput, ColonySnapshot,
    ColonyState, FoodSource, Nest, CHANNEL_FOOD, CHANNEL_HOME,
};

/// Deterministic ant-colony foraging simulation over a shared [`TrailField`].
#[derive(Debug, Clone, PartialEq)]
pub struct Colony {
    pub(super) config: ColonyConfig,
    pub(super) trail: TrailField,
    pub(super) obstacles: Vec<bool>,
    pub(super) nest: Nest,
    pub(super) foods: Vec<FoodSource>,
    pub(super) ants: Vec<Ant>,
    pub(super) bridge_monitor: Option<BridgeMonitor>,
    pub(super) rng: Rng,
    pub(super) state: ColonyState,
}

impl Colony {
    /// Builds a new ant colony in an open arena with the given `config`,
    /// `nest`, and initial `foods`.
    pub fn new(
        config: ColonyConfig,
        nest: Nest,
        foods: Vec<FoodSource>,
    ) -> Result<Self, StigmergyError> {
        validate_colony_config(&config)?;
        let trail = TrailField::new(config.width, config.height, config.cell_size, 2)?
            .with_boundary(BoundaryMode::Clamp)
            .with_max_concentration(config.max_concentration)?;
        let obstacles = vec![false; config.width * config.height];
        let mut rng = Rng::new(config.seed);
        let mut ants = Vec::with_capacity(config.ant_count);
        for _ in 0..config.ant_count {
            let angle = rng.range(0.0, TAU);
            let r = float::sqrt(rng.next_f64()) * (nest.radius * 0.75);
            let (s, c) = float::sin_cos(angle);
            ants.push(Ant {
                x: nest.x + r * c,
                z: nest.z + r * s,
                heading: rng.range(0.0, TAU),
                carrying_food: false,
                deposit_strength: 1.0,
                steps_since_landmark: 0,
            });
        }
        let food_remaining = foods.iter().map(|f| f.remaining.max(0.0)).sum();
        let state = ColonyState {
            steps: 0,
            time: 0.0,
            food_delivered: 0,
            food_remaining,
            carrying_count: 0,
            short_branch_ants: 0,
            long_branch_ants: 0,
            short_branch_visits: 0,
            long_branch_visits: 0,
        };
        Ok(Self {
            config,
            trail,
            obstacles,
            nest,
            foods,
            ants,
            bridge_monitor: None,
            rng,
            state,
        })
    }

    /// Cheap bilinear point query of combined pheromone concentration at world
    /// coordinate `(x, z)` in metres.
    #[inline]
    pub fn trail_at(&self, x: f64, z: f64) -> f64 {
        self.trail.trail_at(CHANNEL_HOME, x, z) + self.trail.trail_at(CHANNEL_FOOD, x, z)
    }

    /// Bilinear point query of to-food pheromone (`CHANNEL_FOOD`) at `(x, z)`.
    #[inline]
    pub fn food_trail_at(&self, x: f64, z: f64) -> f64 {
        self.trail.trail_at(CHANNEL_FOOD, x, z)
    }

    /// Bilinear point query of to-home pheromone (`CHANNEL_HOME`) at `(x, z)`.
    #[inline]
    pub fn home_trail_at(&self, x: f64, z: f64) -> f64 {
        self.trail.trail_at(CHANNEL_HOME, x, z)
    }

    /// Slice of all ants in the colony.
    pub fn ants(&self) -> &[Ant] {
        &self.ants
    }

    /// Total food units remaining across all food sources.
    pub fn food_remaining(&self) -> f64 {
        self.state.food_remaining
    }

    /// Slice of all food sources.
    pub fn food_sources(&self) -> &[FoodSource] {
        &self.foods
    }

    /// Nest location and radius.
    pub fn nest(&self) -> Nest {
        self.nest
    }

    /// Read-only access to the underlying shared [`TrailField`].
    pub fn trail(&self) -> &TrailField {
        &self.trail
    }

    /// Flat obstacle mask (`z * width + x`, `true` = impassable wall).
    pub fn obstacles(&self) -> &[bool] {
        &self.obstacles
    }

    /// Active colony configuration.
    pub fn config(&self) -> ColonyConfig {
        self.config
    }

    /// Current share of bridge ants using the short branch (`[0, 1]`), or `0.5`
    /// if no ants are currently inside the monitored bridge zone.
    pub fn short_branch_share(&self) -> f64 {
        let total = self.state.short_branch_ants + self.state.long_branch_ants;
        if total == 0 {
            0.5
        } else {
            self.state.short_branch_ants as f64 / total as f64
        }
    }

    /// Checks whether world coordinate `(x, z)` lies inside an obstacle cell or
    /// outside the arena boundary.
    #[inline]
    pub fn is_blocked(&self, x: f64, z: f64) -> bool {
        let (wx, wz) = self.trail.world_size();
        if !x.is_finite() || !z.is_finite() || x < 0.5 || z < 0.5 || x >= wx - 0.5 || z >= wz - 0.5
        {
            return true;
        }
        let ix = float::floor(x / self.config.cell_size) as usize;
        let iz = float::floor(z / self.config.cell_size) as usize;
        let ix = ix.min(self.config.width - 1);
        let iz = iz.min(self.config.height - 1);
        self.obstacles[iz * self.config.width + ix]
    }
}

impl Simulation for Colony {
    type State = ColonyState;
    type Input = ColonyInput;

    fn step(&mut self, dt: Seconds) {
        let secs = dt.get();
        if !(secs.is_finite() && secs > 0.0) {
            return;
        }
        let scale = float::clamp_f64(secs * 30.0, 0.1, 1.5);
        self.step_once(scale);
        self.state.time += secs;
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            ColonyInput::MoveFood { index, x, z } => {
                if let Some(food) = self.foods.get_mut(index) {
                    if x.is_finite() && z.is_finite() {
                        let (wx, wz) = self.trail.world_size();
                        food.x = float::clamp_f64(x, 3.0, wx - 3.0);
                        food.z = float::clamp_f64(z, 3.0, wz - 3.0);
                        food.remaining = food.capacity;
                        self.state.food_remaining =
                            self.foods.iter().map(|f| f.remaining.max(0.0)).sum();
                    }
                }
            }
            ColonyInput::AddFood(food) => {
                if food.x.is_finite() && food.z.is_finite() && food.radius > 0.0 {
                    self.foods.push(food);
                    self.state.food_remaining =
                        self.foods.iter().map(|f| f.remaining.max(0.0)).sum();
                }
            }
            ColonyInput::PaintObstacle {
                x,
                z,
                radius,
                blocked,
            } => {
                self.paint_obstacle_circle(x, z, radius, blocked);
            }
            ColonyInput::SetEvaporation(rho) => {
                if rho.is_finite() && (0.0..=1.0).contains(&rho) {
                    self.config.evaporation = rho;
                }
            }
            ColonyInput::SetDiffusion(d) => {
                if d.is_finite() && (0.0..=1.0).contains(&d) {
                    self.config.diffusion = d;
                }
            }
            ColonyInput::ClearObstacles => {
                self.obstacles.fill(false);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Colony {
    type Snapshot = ColonySnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        ColonySnapshot {
            colony: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.colony.clone();
    }
}
