//! Reynolds boids with Ballerini topological k-nearest neighbours, limited
//! field of view, turn-rate and speed limits, banking roll, obstacles, wind
//! drift, and short-range personal-space clearance.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{atan2, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::environment::rotate_toward;
pub use crate::environment::{orientation_from_velocity, Bounds, Obstacle};
use crate::neighbours::SpatialHash;
use crate::predator::{evasion_response, Predator};
use crate::species::Species;

/// Standard gravity used to compute coordinated banking angle `atan2(a_lat, g)`.
const GRAVITY: f64 = 9.81;

/// Maximum banking roll magnitude, radians (~62°).
const MAX_BANK_RAD: f64 = 1.08;

/// Maximum topological neighbour count supported on the stack per agent.
const MAX_K: usize = 32;

/// One animal in a [`crate::Flock`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boid {
    /// World-space position, m.
    pub position: Vec3,
    /// World-space velocity, m/s.
    pub velocity: Vec3,
    /// Smoothed banking roll angle around the velocity axis, rad.
    pub bank_rad: f64,
    /// Current predator alarm / agitation level (`0.0` calm, `1.0` alarmed).
    pub agitation: f64,
}

impl Boid {
    /// Builds a unit orientation quaternion for rendering this animal.
    ///
    /// Local `+Z` aligns with `velocity` (nose forward), `+Y` is dorsal up
    /// tilted by [`Self::bank_rad`], and `+X` points right.
    pub fn orientation(&self) -> Quat {
        orientation_from_velocity(self.velocity, self.bank_rad)
    }
}

/// Reusable scratch buffers for zero-allocation boid stepping.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct BoidScratch {
    pub positions: Vec<Vec3>,
    pub next_vel: Vec<Vec3>,
    pub next_bank: Vec<f64>,
    pub next_agit: Vec<f64>,
    pub disp: Vec<Vec3>,
    pub close_indices: Vec<usize>,
}

/// Read-only per-step parameters shared across all agents.
struct StepParams<'a> {
    species: &'a Species,
    bounds: &'a Bounds,
    obstacles: &'a [Obstacle],
    predator: &'a Predator,
    wind_accel: Vec3,
    dt: f64,
    k: usize,
    sep_r: f64,
    sep_reach: f64,
    obs_clearance: f64,
    max_turn: f64,
    max_dv: f64,
    single_agent: bool,
    close_watch_sq: f64,
}

/// Computes next `(velocity, bank_rad, agitation, needs_clearance_watch)` for agent `i`.
#[allow(clippy::too_many_arguments)]
fn compute_boid_step(
    i: usize,
    boids: &[Boid],
    params: &StepParams<'_>,
    hash: &SpatialHash,
    rng: &mut Rng,
    nearest: &mut [(usize, f64); MAX_K],
) -> (Vec3, f64, f64, bool) {
    let me = boids[i];
    let species = params.species;
    let speed = me.velocity.length().max(1e-6);
    let fwd = me.velocity / speed;

    let (found, sep_force, min_d2) = if params.single_agent {
        (0, Vec3::ZERO, f64::INFINITY)
    } else {
        hash.query_boid_neighbourhood(
            i,
            me.position,
            fwd,
            species.fov_cos,
            params.k,
            species.perception_radius,
            params.sep_r,
            params.sep_reach,
            &mut nearest[..params.k],
        )
    };

    let mut align_sum = Vec3::ZERO;
    let mut coh_sum = Vec3::ZERO;
    let mut max_nbr_agit = 0.0f64;
    for &(j, _) in &nearest[..found] {
        let other = boids[j];
        align_sum += other.velocity;
        coh_sum += other.position;
        if other.agitation > max_nbr_agit {
            max_nbr_agit = other.agitation;
        }
    }

    let mut steer = sep_force * species.separation_weight;
    if found > 0 {
        let inv = 1.0 / found as f64;
        if let Some(dir) = (align_sum * inv).normalize() {
            steer += (dir * species.cruise_speed - me.velocity)
                * (species.alignment_weight / species.cruise_speed);
        }
        let to_center = coh_sum * inv - me.position;
        let c_len = to_center.length();
        if c_len > 1e-4 {
            let pull = (c_len / species.perception_radius).min(1.0);
            steer += (to_center / c_len) * (species.cohesion_weight * (0.4 + 0.6 * pull));
        }
    }

    let (pred_steer, direct_alarm) = evasion_response(params.predator, me.position);
    steer += pred_steer * species.predator_weight;
    let wave_agit = (max_nbr_agit * 0.86).max(me.agitation * (1.0 - 1.4 * params.dt).max(0.0));
    let next_agit = direct_alarm.max(wave_agit).clamp(0.0, 1.0);

    for obs in params.obstacles {
        steer += obs.avoidance_force(me.position, params.obs_clearance) * species.obstacle_weight;
    }
    let wall_push = params.bounds.turn_back(me.position);
    if !params.single_agent || wall_push.length_squared() > 0.0 {
        steer += wall_push * species.boundary_weight;
    }

    if !params.single_agent && species.wander_noise > 0.0 {
        let jx = rng.next_f64() * 2.0 - 1.0;
        let jy = (rng.next_f64() * 2.0 - 1.0) * 0.5;
        let jz = rng.next_f64() * 2.0 - 1.0;
        steer += Vec3::new(jx, jy, jz) * (species.wander_noise * sqrt(params.dt));
    }

    let target_speed = if next_agit > 0.05 {
        species.cruise_speed + (species.max_speed - species.cruise_speed) * next_agit
    } else {
        species.cruise_speed
    };

    let accel_vec = steer * species.cruise_speed + params.wind_accel;
    let desired_vel = if params.single_agent
        && steer.length_squared() == 0.0
        && params.wind_accel.length_squared() == 0.0
    {
        me.velocity
    } else {
        let candidate = me.velocity + accel_vec * params.dt;
        let cand_dir = candidate.normalize().unwrap_or(fwd);
        let new_dir = rotate_toward(fwd, cand_dir, params.max_turn);
        let desired_spd =
            simbiguity_math::clamp_f64(candidate.length(), species.min_speed, species.max_speed);
        let blended_spd = desired_spd + (target_speed - desired_spd) * (1.8 * params.dt).min(1.0);
        let dv = simbiguity_math::clamp_f64(blended_spd - speed, -params.max_dv, params.max_dv);
        let final_spd =
            simbiguity_math::clamp_f64(speed + dv, species.min_speed, species.max_speed);
        new_dir * final_spd
    };

    let dv_vec = (desired_vel - me.velocity) / params.dt;
    let world_up = if fwd.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
    let right = world_up.cross(fwd).normalize().unwrap_or(Vec3::X);
    let target_bank =
        (atan2(dv_vec.dot(right), GRAVITY) * species.bank_gain).clamp(-MAX_BANK_RAD, MAX_BANK_RAD);
    let next_bank = me.bank_rad + (target_bank - me.bank_rad) * (6.0 * params.dt).min(1.0);

    (
        desired_vel,
        next_bank,
        next_agit,
        min_d2 <= params.close_watch_sq,
    )
}

/// Integrates boid positions and reflects any agent reaching the ground plane.
fn integrate_boids(
    boids: &mut [Boid],
    species: &Species,
    floor_y: f64,
    dt: f64,
    scratch: &BoidScratch,
) {
    for (i, b) in boids.iter_mut().enumerate() {
        let mut vel = scratch.next_vel[i];
        let mut pos = b.position + vel * dt;
        if pos.y < floor_y {
            pos.y = floor_y;
            if vel.y < 0.0 {
                vel.y = -vel.y * 0.25;
                let s = vel.length().max(1e-6);
                vel =
                    vel * (simbiguity_math::clamp_f64(s, species.min_speed, species.max_speed) / s);
            }
        }
        b.position = pos;
        b.velocity = vel;
        b.bank_rad = scratch.next_bank[i];
        b.agitation = scratch.next_agit[i];
    }
}

/// Deterministic two-pass short-range personal-space clearance projection over
/// agents flagged within the close-watch radius.
fn project_clearance(
    boids: &mut [Boid],
    min_sep: f64,
    cell_size: f64,
    floor_y: f64,
    hash: &mut SpatialHash,
    scratch: &mut BoidScratch,
) {
    let min_sep_sq = min_sep * min_sep;
    scratch.disp.resize(boids.len(), Vec3::ZERO);

    for _pass in 0..3 {
        for (dst, b) in scratch.positions.iter_mut().zip(boids.iter()) {
            *dst = b.position;
        }
        hash.rebuild(&scratch.positions, cell_size);
        let mut any_moved = false;

        for &i in &scratch.close_indices {
            let pi = scratch.positions[i];
            let mut push = Vec3::ZERO;
            let mut hits = 0u32;
            hash.for_each_within_radius(i, pi, min_sep, |j, delta, d2| {
                if d2 < min_sep_sq {
                    let d = sqrt(d2);
                    let dir = if d > 1e-6 {
                        -delta / d
                    } else if i < j {
                        Vec3::X
                    } else {
                        -Vec3::X
                    };
                    push += dir * ((min_sep - d) * 0.62);
                    hits += 1;
                }
            });
            if hits > 0 {
                let max_push = min_sep * 0.85;
                let plen = push.length();
                if plen > max_push {
                    push = push * (max_push / plen);
                }
                scratch.disp[i] = push;
                any_moved = true;
            } else {
                scratch.disp[i] = Vec3::ZERO;
            }
        }

        if !any_moved {
            break;
        }
        for &i in &scratch.close_indices {
            let d = scratch.disp[i];
            if d.length_squared() > 0.0 {
                boids[i].position += d;
                if boids[i].position.y < floor_y {
                    boids[i].position.y = floor_y;
                }
            }
        }
    }
}

/// Advances `boids` by one fixed step `dt` (s).
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_boids(
    boids: &mut [Boid],
    species: &Species,
    bounds: &Bounds,
    obstacles: &[Obstacle],
    predator: &Predator,
    wind: Vec3,
    dt: f64,
    rng: &mut Rng,
    hash: &mut SpatialHash,
    scratch: &mut BoidScratch,
) {
    let n = boids.len();
    if n == 0 || dt <= 0.0 {
        return;
    }

    scratch.positions.resize(n, Vec3::ZERO);
    scratch.next_vel.resize(n, Vec3::ZERO);
    scratch.next_bank.resize(n, 0.0);
    scratch.next_agit.resize(n, 0.0);
    for (dst, b) in scratch.positions.iter_mut().zip(boids.iter()) {
        *dst = b.position;
    }

    let cell_size = (species.separation_radius * 3.8)
        .max(species.perception_radius * 0.24)
        .max(0.6);
    hash.rebuild(&scratch.positions, cell_size);

    let sep_r = species.separation_radius;
    let min_sep = sep_r * 0.985;
    let close_watch = min_sep + 2.2 * species.max_speed * dt;
    let params = StepParams {
        species,
        bounds,
        obstacles,
        predator,
        wind_accel: if wind.length_squared() > 0.0 {
            wind * 0.35
        } else {
            Vec3::ZERO
        },
        dt,
        k: species.topological_k.clamp(1, MAX_K),
        sep_r,
        sep_reach: sep_r * 1.65,
        obs_clearance: sep_r * 2.2,
        max_turn: species.max_turn_rate * dt,
        max_dv: species.max_accel * dt,
        single_agent: n == 1,
        close_watch_sq: close_watch * close_watch,
    };

    scratch.close_indices.clear();
    let mut nearest = [(0usize, 0.0f64); MAX_K];
    for i in 0..n {
        let (vel, bank, agit, is_close) =
            compute_boid_step(i, boids, &params, hash, rng, &mut nearest);
        scratch.next_vel[i] = vel;
        scratch.next_bank[i] = bank;
        scratch.next_agit[i] = agit;
        if is_close {
            scratch.close_indices.push(i);
        }
    }

    let floor_y = bounds.ground_y + 0.1;
    integrate_boids(boids, species, floor_y, dt, scratch);

    if n > 1 && species.separation_weight > 0.0 && !scratch.close_indices.is_empty() {
        project_clearance(boids, min_sep, cell_size, floor_y, hash, scratch);
    }
}
