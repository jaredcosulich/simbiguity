#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-flocks
//!
//! Collective motion for starling murmurations, fish schools, midge swarms and
//! the Vicsek phase-transition model:
//!
//! - [`Flock`] — Reynolds boids (separation, alignment, cohesion) over each
//!   animal's nearest `k` topological neighbours within its field of view
//!   (Ballerini et al. 2008), with species speed and turn-rate limits,
//!   coordinated banking, predator flash-expansion, wind drift and obstacles.
//! - [`Species`] — real-world kinematic presets for [`Species::starling`],
//!   [`Species::sardine`] and [`Species::midge`].
//! - [`Predator`] — swooping or user-steered falcon/shark driving split-and-rejoin
//!   evasion and propagating agitation waves.
//! - [`VicsekSim`] — the Vicsek (1995) minimal alignment model on a periodic 2D
//!   box, measuring the order parameter `φ = |Σ vᵢ| / (N·v)` across angular noise.
//!
//! # Quickstart
//!
//! See `examples/flocks_quickstart.rs` for the full stepped `Flock` and
//! `Snapshot` replay example (`cargo run -p simbiguity-flocks --example flocks_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_flocks::{Bounds, Flock, Species};
//! use simbiguity_math::Vec3;
//!
//! let start = Vec3::new(-20.0, 26.0, 0.0);
//! let vel = Vec3::new(12.5, 0.0, 0.0);
//! let mut flock = Flock::single(Species::starling(), start, vel, Bounds::murmuration(), 1).unwrap();
//! for _ in 0..30 {
//!     flock.step(Seconds(1.0 / 30.0));
//! }
//! assert!((flock.state().boids[0].position - (start + vel)).length() < 1e-9);
//! assert!((flock.order_parameter() - 1.0).abs() < 1e-12);
//! ```
//!
//! ## Model card (what is modelled vs. simplified)
//!
//! Flight and swimming use kinematic speed limits, a maximum turn rate and
//! lateral-acceleration banking rather than full aerodynamic wingbeat lift/drag
//! or fluid hydrodynamics. Wind vectors and obstacles are accepted as plain
//! numbers so `simbiguity-flocks` composes cleanly with `simbiguity-weather`
//! and terrain without depending on them.
//!
//! `#![no_std]` with `alloc`; zero external dependencies.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod boids;
mod clearance;
mod environment;
pub mod error;
pub mod neighbours;
mod periodic_grid;
pub mod predator;
pub mod species;
mod steering;
#[cfg(test)]
mod tests;
mod transforms;
pub mod vicsek;

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;

pub use boids::{orientation_from_velocity, Boid, Bounds, Obstacle};
pub use error::FlockError;
pub use neighbours::{PeriodicGrid2D, SpatialHash};
pub use predator::{evasion_response, step_predator, Predator, PredatorMode};
pub use species::{Species, SpeciesKind};
pub use vicsek::{compute_order_parameter, VicsekAgent, VicsekInput, VicsekSim, VicsekState};

/// Floats per packed instanced transform (`[tx, ty, tz, scale, qx, qy, qz, qw, r, g, b, a]`),
/// matching `simbiguity_render::INSTANCE_TRANSFORM_STRIDE`.
pub const TRANSFORM_STRIDE: usize = 12;

/// Observable snapshot of a [`Flock`] exposed through [`Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct FlockState {
    /// Behavioural and kinematic species parameters.
    pub species: Species,
    /// All agents in the flock.
    pub boids: Vec<Boid>,
    /// Optional predator alarming the flock.
    pub predator: Predator,
    /// Analytical obstacles avoided by agents.
    pub obstacles: Vec<Obstacle>,
    /// Stage bounding volume and ground plane.
    pub bounds: Bounds,
    /// Uniform external wind vector, m/s (e.g. from `simbiguity-weather`).
    pub wind: Vec3,
    /// Elapsed simulated time, s.
    pub time: f64,
    /// Number of steps taken.
    pub steps: u64,
}

impl FlockState {
    /// Polarization order parameter `φ = |Σ vᵢ| / Σ |vᵢ| ∈ [0, 1]`.
    ///
    /// Returns `1.0` when all agents move in parallel (including a single bird)
    /// and approaches `0.0` for isotropic disorder.
    pub fn order_parameter(&self) -> f64 {
        if self.boids.is_empty() {
            return 0.0;
        }
        let mut sum_v = Vec3::ZERO;
        let mut sum_speed = 0.0;
        for b in &self.boids {
            sum_v += b.velocity;
            sum_speed += b.velocity.length();
        }
        if sum_speed <= 1e-12 {
            0.0
        } else {
            (sum_v.length() / sum_speed).clamp(0.0, 1.0)
        }
    }

    /// Mean position (centroid) of all agents in world space, m.
    pub fn centroid(&self) -> Vec3 {
        if self.boids.is_empty() {
            return (self.bounds.min + self.bounds.max) * 0.5;
        }
        let mut sum = Vec3::ZERO;
        for b in &self.boids {
            sum += b.position;
        }
        sum / self.boids.len() as f64
    }

    /// Mean agent speed across the flock, m/s.
    pub fn mean_speed(&self) -> f64 {
        if self.boids.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.boids.iter().map(|b| b.velocity.length()).sum();
        sum / self.boids.len() as f64
    }

    /// Mean agitation across the flock (`0..=1`).
    pub fn mean_agitation(&self) -> f64 {
        if self.boids.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.boids.iter().map(|b| b.agitation).sum();
        sum / self.boids.len() as f64
    }

    /// Counts agents whose speed falls outside `[min_speed, max_speed]` (with
    /// a tiny `1e-9` floating-point rounding margin).
    pub fn speed_violations(&self) -> usize {
        let lo = self.species.min_speed - 1e-9;
        let hi = self.species.max_speed + 1e-9;
        self.boids
            .iter()
            .filter(|b| {
                let s = b.velocity.length();
                !s.is_finite() || s < lo || s > hi
            })
            .count()
    }
}

/// Inputs applied to a [`Flock`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlockInput {
    /// Sets the uniform ambient wind vector, m/s (plain numbers from weather).
    SetWind(Vec3),
    /// Activates or deactivates the predator.
    SetPredatorActive(bool),
    /// Switches the predator into steered mode and sets its world target, m.
    SteerPredator(Vec3),
    /// Switches the predator back to autonomous swooping pursuit.
    SetPredatorPursue,
    /// Replaces the ground elevation (e.g. sampled from a terrain heightfield), m.
    SetGroundY(f64),
    /// Updates the wander noise amplitude, rad/√s.
    SetWanderNoise(f64),
}

/// A deterministic, fixed-step collective motion simulation implementing
/// [`Simulation`] and [`Snapshot`].
#[derive(Debug)]
pub struct Flock {
    state: FlockState,
    rng: Rng,
    hash: SpatialHash,
    scratch: boids::BoidScratch,
}

impl Clone for Flock {
    fn clone(&self) -> Self {
        Flock {
            state: self.state.clone(),
            rng: self.rng.clone(),
            hash: SpatialHash::new(),
            scratch: boids::BoidScratch::default(),
        }
    }
}

impl PartialEq for Flock {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state && self.rng == other.rng
    }
}

impl Flock {
    /// Creates a flock of `count` agents of `species` spawned cleanly inside
    /// `bounds` from PCG32 `seed`, spaced apart so pairs begin outside
    /// `species.separation_radius`.
    pub fn new(
        species: Species,
        count: usize,
        bounds: Bounds,
        seed: u64,
    ) -> Result<Flock, FlockError> {
        if count == 0 {
            return Err(FlockError::EmptyFlock);
        }
        let species = species.validate()?;
        let bounds = bounds.validate()?;

        let mut rng = Rng::new(seed);
        let center = (bounds.min + bounds.max) * 0.5;
        let half = (bounds.max - bounds.min) * 0.34;
        let floor_y = bounds.min.y.max(bounds.ground_y + bounds.ground_clearance);
        let sep = species.separation_radius;

        // Place agents on a gently jittered 3D lattice scaled so initial
        // inter-agent spacing comfortably exceeds separation_radius even for
        // 5 000 birds.
        let mut side = 1usize;
        while side * side * side < count {
            side += 1;
        }
        let step_x = (2.0 * half.x / side as f64).max(sep * 1.15);
        let step_y = (2.0 * half.y / side as f64).max(sep * 1.15);
        let step_z = (2.0 * half.z / side as f64).max(sep * 1.15);
        let origin = Vec3::new(
            center.x - 0.5 * step_x * (side.saturating_sub(1)) as f64,
            (center.y - 0.5 * step_y * (side.saturating_sub(1)) as f64).max(floor_y + sep),
            center.z - 0.5 * step_z * (side.saturating_sub(1)) as f64,
        );

        let mut boids = Vec::with_capacity(count);
        for idx in 0..count {
            let ix = idx % side;
            let iy = (idx / side) % side;
            let iz = idx / (side * side);

            let jx = (rng.next_f64() - 0.5) * 0.12 * step_x;
            let jy = (rng.next_f64() - 0.5) * 0.12 * step_y;
            let jz = (rng.next_f64() - 0.5) * 0.12 * step_z;
            let pos = Vec3::new(
                origin.x + ix as f64 * step_x + jx,
                (origin.y + iy as f64 * step_y + jy).max(floor_y + 0.5),
                origin.z + iz as f64 * step_z + jz,
            );

            // Coherent starting swirl with small per-agent angular spread.
            let yaw = rng.range(-0.45, 0.45);
            let pitch = rng.range(-0.14, 0.14);
            let (sy, cy) = sin_cos(yaw);
            let (sp, cp) = sin_cos(pitch);
            let dir = Vec3::new(cp * sy, sp, cp * cy)
                .normalize()
                .unwrap_or(Vec3::Z);
            let spd = species.cruise_speed * (0.92 + 0.16 * rng.next_f64());
            let spd = simbiguity_math::clamp_f64(spd, species.min_speed, species.max_speed);

            boids.push(Boid {
                position: pos,
                velocity: dir * spd,
                bank_rad: 0.0,
                agitation: 0.0,
            });
        }

        let predator = match species.kind {
            SpeciesKind::Sardine => {
                let mut p = Predator::shark(Vec3::new(-12.0, 0.5, -10.0));
                p.active = false;
                p
            }
            SpeciesKind::Starling | SpeciesKind::Midge => Predator::inactive(),
        };

        Ok(Flock {
            state: FlockState {
                species,
                boids,
                predator,
                obstacles: Vec::new(),
                bounds,
                wind: Vec3::ZERO,
                time: 0.0,
                steps: 0,
            },
            rng,
            hash: SpatialHash::new(),
            scratch: boids::BoidScratch::default(),
        })
    }

    /// Creates a flock with a single agent at `position` and `velocity` (useful
    /// for verifying that one bird with no neighbours flies straight).
    pub fn single(
        species: Species,
        position: Vec3,
        velocity: Vec3,
        bounds: Bounds,
        seed: u64,
    ) -> Result<Flock, FlockError> {
        let species = species.validate()?;
        let bounds = bounds.validate()?;
        if !position.is_finite() || !velocity.is_finite() {
            return Err(FlockError::InvalidParameter("position or velocity"));
        }
        let dir = velocity.normalize().unwrap_or(Vec3::Z);
        let speed =
            simbiguity_math::clamp_f64(velocity.length(), species.min_speed, species.max_speed);
        let boid = Boid {
            position,
            velocity: dir * speed,
            bank_rad: 0.0,
            agitation: 0.0,
        };
        Ok(Flock {
            state: FlockState {
                species,
                boids: alloc::vec![boid],
                predator: Predator::inactive(),
                obstacles: Vec::new(),
                bounds,
                wind: Vec3::ZERO,
                time: 0.0,
                steps: 0,
            },
            rng: Rng::new(seed),
            hash: SpatialHash::new(),
            scratch: boids::BoidScratch::default(),
        })
    }

    /// Builder: attaches an obstacle to the flock stage.
    pub fn with_obstacle(mut self, obstacle: Obstacle) -> Self {
        self.state.obstacles.push(obstacle);
        self
    }

    /// Builder: sets the initial predator state.
    pub fn with_predator(mut self, predator: Predator) -> Self {
        self.state.predator = predator;
        self
    }

    /// Builder: sets the initial wind vector, m/s.
    pub fn with_wind(mut self, wind: Vec3) -> Self {
        if wind.is_finite() {
            self.state.wind = wind;
        }
        self
    }

    /// Replaces the obstacle list.
    pub fn set_obstacles(&mut self, obstacles: Vec<Obstacle>) {
        self.state.obstacles = obstacles;
    }

    /// Direct mutable access to the predator configuration.
    pub fn predator_mut(&mut self) -> &mut Predator {
        &mut self.state.predator
    }

    /// Current agents slice.
    pub fn boids(&self) -> &[Boid] {
        &self.state.boids
    }

    /// Current polarization order parameter `φ = |Σ vᵢ| / Σ |vᵢ|`.
    pub fn order_parameter(&self) -> f64 {
        self.state.order_parameter()
    }

    /// Advances the flock by `dt` seconds, returning an error if `dt` is
    /// negative or non-finite.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), FlockError> {
        if !dt.0.is_finite() || dt.0 < 0.0 {
            return Err(FlockError::InvalidTimeStep);
        }
        if dt.0 == 0.0 {
            return Ok(());
        }
        let center = self.state.centroid();
        step_predator(&mut self.state.predator, center, &self.state.bounds, dt.0);
        boids::step_boids(
            &mut self.state.boids,
            &self.state.species,
            &self.state.bounds,
            &self.state.obstacles,
            &self.state.predator,
            self.state.wind,
            dt.0,
            &mut self.rng,
            &mut self.hash,
            &mut self.scratch,
        );
        self.state.time += dt.0;
        self.state.steps += 1;
        Ok(())
    }

    /// Exact minimum pairwise distance across all boids, m (`None` if `< 2` boids).
    pub fn min_pairwise_distance(&self) -> Option<f64> {
        let n = self.state.boids.len();
        if n < 2 {
            return None;
        }
        let mut best_sq = f64::INFINITY;
        for i in 0..n {
            let pi = self.state.boids[i].position;
            for j in (i + 1)..n {
                let d2 = (self.state.boids[j].position - pi).length_squared();
                if d2 < best_sq {
                    best_sq = d2;
                }
            }
        }
        Some(sqrt(best_sq))
    }

    /// Writes packed per-instance transforms (`12` floats per agent:
    /// `[tx, ty, tz, scale, qx, qy, qz, qw, r, g, b, a]`) into `out`,
    /// returning the number of floats written.
    pub fn write_instance_transforms(&self, out: &mut Vec<f32>) -> usize {
        transforms::write_instance_transforms(&self.state.boids, &self.state.species, out)
    }
}

impl Simulation for Flock {
    type State = FlockState;
    type Input = FlockInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: FlockInput) {
        match input {
            FlockInput::SetWind(w) => {
                if w.is_finite() {
                    self.state.wind = w;
                }
            }
            FlockInput::SetPredatorActive(on) => {
                self.state.predator.active = on;
            }
            FlockInput::SteerPredator(target) => {
                if target.is_finite() {
                    self.state.predator.active = true;
                    self.state.predator.mode = PredatorMode::Steered;
                    self.state.predator.target = target;
                }
            }
            FlockInput::SetPredatorPursue => {
                self.state.predator.mode = PredatorMode::Pursue;
            }
            FlockInput::SetGroundY(y) => {
                if y.is_finite() {
                    self.state.bounds.ground_y = y;
                }
            }
            FlockInput::SetWanderNoise(n) => {
                if n.is_finite() && (0.0..=20.0).contains(&n) {
                    self.state.species.wander_noise = n;
                }
            }
        }
    }

    fn state(&self) -> &FlockState {
        &self.state
    }
}

impl Snapshot for Flock {
    type Snapshot = Flock;

    fn snapshot(&self) -> Flock {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Flock) {
        *self = snapshot.clone();
    }
}

/// Convenience constant: `2π` radians, the maximum angular noise in the Vicsek model.
pub const VICSEK_MAX_NOISE: f64 = TAU;
