//! Data types, configuration, and the Deneubourg choice rule for [`super::Colony`].

use simbiguity_math::float;

use crate::error::StigmergyError;

use super::Colony;

/// Trail channel index for to-nest (`HOME`) pheromone laid by outbound ants.
pub const CHANNEL_HOME: usize = 0;
/// Trail channel index for to-food (`FOOD`) pheromone laid by returning ants.
pub const CHANNEL_FOOD: usize = 1;

/// Evaluates the Deneubourg two-branch choice probability
/// `P_A = (k + A)^n / ((k + A)^n + (k + B)^n)` (Goss et al. 1989).
///
/// When `a == b` (with finite `k > 0`, `n > 0`, `a >= 0`), the two numerators
/// are bit-identical and the function returns `0.5` exactly.
pub fn deneubourg_choice_probability(a: f64, b: f64, k: f64, n: f64) -> f64 {
    let a = if a.is_finite() && a > 0.0 { a } else { 0.0 };
    let b = if b.is_finite() && b > 0.0 { b } else { 0.0 };
    let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
    let n = if n.is_finite() && n > 0.0 { n } else { 2.0 };
    let wa = float::powf(k + a, n);
    let wb = float::powf(k + b, n);
    let denom = wa + wb;
    if denom <= 0.0 || !denom.is_finite() {
        0.5
    } else {
        wa / denom
    }
}

/// Circular home nest where ants depart and deliver food.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nest {
    /// Nest centre `x` coordinate in metres.
    pub x: f64,
    /// Nest centre `z` coordinate in metres.
    pub z: f64,
    /// Nest capture radius in metres.
    pub radius: f64,
}

/// Depletable circular food patch on the foraging plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodSource {
    /// Patch centre `x` coordinate in metres.
    pub x: f64,
    /// Patch centre `z` coordinate in metres.
    pub z: f64,
    /// Patch radius in metres.
    pub radius: f64,
    /// Remaining food units available for harvesting.
    pub remaining: f64,
    /// Initial capacity in food units.
    pub capacity: f64,
}

impl FoodSource {
    /// Creates a food source at `(x, z)` with `radius` and `capacity`.
    pub fn new(x: f64, z: f64, radius: f64, capacity: f64) -> Self {
        Self {
            x,
            z,
            radius,
            remaining: capacity,
            capacity,
        }
    }
}

/// Single foraging ant on the 2D `(x, z)` plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ant {
    /// Position `x` in metres.
    pub x: f64,
    /// Position `z` in metres.
    pub z: f64,
    /// Heading angle in radians (`0` along `+x`, `π/2` along `+z`).
    pub heading: f64,
    /// `true` when carrying food back toward the nest.
    pub carrying_food: bool,
    /// Current pheromone deposition strength (decays along long excursions).
    pub deposit_strength: f64,
    /// Number of steps elapsed since visiting the nest or a food source.
    pub steps_since_landmark: u32,
}

/// Parameters governing ant locomotion, sensing, and pheromone dynamics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColonyConfig {
    /// Number of grid cells along `x`.
    pub width: usize,
    /// Number of grid cells along `z`.
    pub height: usize,
    /// Side length of one grid cell in metres.
    pub cell_size: f64,
    /// Number of foraging ants in the colony.
    pub ant_count: usize,
    /// Ant cruising speed in metres per second (with default `dt = 1/30 s` or
    /// unit ticks scaled by `speed * dt`).
    pub speed: f64,
    /// Forward sensor reach in metres.
    pub sensor_distance: f64,
    /// Half-angle separating left/right antennae from forward heading (radians).
    pub sensor_angle: f64,
    /// Maximum steering angular rate (radians per step).
    pub turn_rate: f64,
    /// Standard deviation of spontaneous heading wander (radians per step).
    pub wander_noise: f64,
    /// Deneubourg choice offset `k` in `(k + A)^n`.
    pub deneubourg_k: f64,
    /// Deneubourg choice nonlinearity `n` in `(k + A)^n`.
    pub deneubourg_n: f64,
    /// Pheromone deposited per step at full strength.
    pub deposit_amount: f64,
    /// Multiplicative decay of an ant's pheromone budget per step (`(0, 1]`).
    pub deposit_decay: f64,
    /// Per-step trail diffusion fraction `d` in `[0, 1]`.
    pub diffusion: f64,
    /// Per-step trail evaporation fraction `rho` in `[0, 1]`.
    pub evaporation: f64,
    /// Maximum pheromone concentration stored in a single cell.
    pub max_concentration: f64,
    /// Seed for the colony's deterministic [`simbiguity_core::Rng`].
    pub seed: u64,
}

impl Default for ColonyConfig {
    fn default() -> Self {
        Self {
            width: 96,
            height: 64,
            cell_size: 1.0,
            ant_count: 320,
            speed: 0.9,
            sensor_distance: 4.5,
            sensor_angle: 0.55,
            turn_rate: 0.35,
            wander_noise: 0.14,
            deneubourg_k: 0.12,
            deneubourg_n: 2.0,
            deposit_amount: 1.0,
            deposit_decay: 0.992,
            diffusion: 0.12,
            evaporation: 0.012,
            max_concentration: 40.0,
            seed: 42,
        }
    }
}

/// Optional spatial split used to measure traffic share between two bridges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BridgeMonitor {
    /// Minimum `x` of the bridge corridor zone.
    pub x_min: f64,
    /// Maximum `x` of the bridge corridor zone.
    pub x_max: f64,
    /// Dividing `z` line: ants with `z < z_split` are on the short branch,
    /// ants with `z >= z_split` are on the long branch.
    pub z_split: f64,
}

/// Observable summary state returned by [`simbiguity_core::Simulation::state`] for [`Colony`].
#[derive(Debug, Clone, PartialEq)]
pub struct ColonyState {
    /// Number of simulation steps executed.
    pub steps: u64,
    /// Total simulated time in seconds.
    pub time: f64,
    /// Total food units delivered to the nest so far.
    pub food_delivered: u64,
    /// Total food units remaining across all active food sources.
    pub food_remaining: f64,
    /// Number of ants currently carrying food.
    pub carrying_count: usize,
    /// Number of ants currently inside the monitored short-branch zone.
    pub short_branch_ants: usize,
    /// Number of ants currently inside the monitored long-branch zone.
    pub long_branch_ants: usize,
    /// Cumulative short-branch ant-steps counted inside the bridge zone.
    pub short_branch_visits: u64,
    /// Cumulative long-branch ant-steps counted inside the bridge zone.
    pub long_branch_visits: u64,
}

/// Inputs applied to a [`Colony`] between steps via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum ColonyInput {
    /// Moves food source `index` to `(x, z)` and refills it to full capacity.
    MoveFood {
        /// Food source index.
        index: usize,
        /// New `x` coordinate in metres.
        x: f64,
        /// New `z` coordinate in metres.
        z: f64,
    },
    /// Adds a new food source to the arena.
    AddFood(FoodSource),
    /// Sets or clears a circular obstacle brush centred at `(x, z)`.
    PaintObstacle {
        /// Brush centre `x` in metres.
        x: f64,
        /// Brush centre `z` in metres.
        z: f64,
        /// Brush radius in metres.
        radius: f64,
        /// `true` to place wall cells, `false` to carve them away.
        blocked: bool,
    },
    /// Updates the per-step evaporation rate `rho` in `[0, 1]`.
    SetEvaporation(f64),
    /// Updates the per-step diffusion rate `d` in `[0, 1]`.
    SetDiffusion(f64),
    /// Clears all obstacle cells outside the arena border.
    ClearObstacles,
}

/// Complete bit-exact saved state of a [`Colony`].
#[derive(Debug, Clone, PartialEq)]
pub struct ColonySnapshot {
    pub(super) colony: Colony,
}

pub(super) fn validate_colony_config(cfg: &ColonyConfig) -> Result<(), StigmergyError> {
    if cfg.ant_count == 0 {
        return Err(StigmergyError::NoAgents);
    }
    if !(cfg.speed.is_finite() && cfg.speed > 0.0) {
        return Err(StigmergyError::InvalidParameter {
            name: "speed",
            value: cfg.speed,
        });
    }
    if !(cfg.sensor_distance.is_finite() && cfg.sensor_distance > 0.0) {
        return Err(StigmergyError::InvalidParameter {
            name: "sensor_distance",
            value: cfg.sensor_distance,
        });
    }
    if !(cfg.deneubourg_k.is_finite() && cfg.deneubourg_k > 0.0) {
        return Err(StigmergyError::InvalidParameter {
            name: "deneubourg_k",
            value: cfg.deneubourg_k,
        });
    }
    if !(cfg.deneubourg_n.is_finite() && cfg.deneubourg_n > 0.0) {
        return Err(StigmergyError::InvalidParameter {
            name: "deneubourg_n",
            value: cfg.deneubourg_n,
        });
    }
    if !(cfg.diffusion.is_finite() && (0.0..=1.0).contains(&cfg.diffusion)) {
        return Err(StigmergyError::InvalidParameter {
            name: "diffusion",
            value: cfg.diffusion,
        });
    }
    if !(cfg.evaporation.is_finite() && (0.0..=1.0).contains(&cfg.evaporation)) {
        return Err(StigmergyError::InvalidParameter {
            name: "evaporation",
            value: cfg.evaporation,
        });
    }
    Ok(())
}
