//! Single-agent Reynolds + Ballerini topological steering, turn/speed clamping,
//! and coordinated banking roll calculation.

use alloc::vec::Vec;

use simbiguity_math::float::atan2;
use simbiguity_math::Vec3;

use crate::boids::Boid;
use crate::environment::{rotate_toward_cos, unit_or, Bounds, Obstacle};
use crate::neighbours::{CellNbrRanges, SpatialHash};
use crate::predator::{evasion_response, Predator};
use crate::species::Species;

/// Standard gravity used to compute coordinated banking angle `atan2(a_lat, g)`.
const GRAVITY: f64 = 9.81;

/// Maximum banking roll magnitude, radians (~62°).
const MAX_BANK_RAD: f64 = 1.08;

/// Maximum topological neighbour count supported on the stack per agent.
pub(crate) const MAX_K: usize = 32;

/// Read-only per-step parameters shared across all agents.
pub(crate) struct StepParams<'a> {
    pub(crate) species: &'a Species,
    pub(crate) bounds: &'a Bounds,
    pub(crate) obstacles: &'a [Obstacle],
    pub(crate) predator: &'a Predator,
    pub(crate) wind_accel: Vec3,
    pub(crate) dt: f64,
    pub(crate) k: usize,
    pub(crate) sep_r: f64,
    pub(crate) sep_reach: f64,
    pub(crate) obs_clearance: f64,
    pub(crate) max_turn: f64,
    pub(crate) cos_max_turn_safe: f64,
    pub(crate) max_dv: f64,
    pub(crate) align_gain: f64,
    pub(crate) agit_decay: f64,
    pub(crate) spd_blend: f64,
    pub(crate) bank_blend: f64,
    pub(crate) has_wander: bool,
    pub(crate) single_agent: bool,
    pub(crate) close_watch_sq: f64,
}

impl<'a> StepParams<'a> {
    /// Precomputes invariant step scalars once per `step_boids` tick.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        n: usize,
        species: &'a Species,
        bounds: &'a Bounds,
        obstacles: &'a [Obstacle],
        predator: &'a Predator,
        wind: Vec3,
        dt: f64,
        min_sep: f64,
    ) -> StepParams<'a> {
        let sep_r = species.separation_radius;
        let close_watch = min_sep + 2.2 * species.max_speed * dt;
        let max_turn = species.max_turn_rate * dt;
        // Exact alternating-series upper bound: cos(x) <= 1 - x^2/2 + x^4/24 for all x.
        let cos_max_turn_safe = if (0.0..2.0).contains(&max_turn) {
            let t2 = max_turn * max_turn;
            (1.0 - 0.5 * t2 + (1.0 / 24.0) * t2 * t2 + 1e-9).min(1.0)
        } else if max_turn >= core::f64::consts::PI {
            -2.0
        } else {
            2.0
        };
        StepParams {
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
            max_turn,
            cos_max_turn_safe,
            max_dv: species.max_accel * dt,
            align_gain: species.alignment_weight / species.cruise_speed,
            agit_decay: (1.0 - 1.4 * dt).max(0.0),
            spd_blend: (1.8 * dt).min(1.0),
            bank_blend: (6.0 * dt).min(1.0),
            has_wander: n > 1 && species.wander_noise > 0.0,
            single_agent: n == 1,
            close_watch_sq: close_watch * close_watch,
        }
    }
}

/// Aggregates alignment, cohesion, and peak neighbour agitation from the
/// topological neighbour list `nearest[..found]`.
#[inline]
fn social_steering(
    me: Boid,
    sep_force: Vec3,
    boids: &[Boid],
    nearest: &[(usize, f64)],
    params: &StepParams<'_>,
) -> (Vec3, f64) {
    let species = params.species;
    let mut align_sum = Vec3::ZERO;
    let mut coh_sum = Vec3::ZERO;
    let mut max_nbr_agit = 0.0f64;
    for &(j, _) in nearest {
        if let Some(other) = boids.get(j) {
            align_sum += other.velocity;
            coh_sum += other.position;
            if other.agitation > max_nbr_agit {
                max_nbr_agit = other.agitation;
            }
        }
    }

    let mut steer = sep_force * species.separation_weight;
    let found = nearest.len();
    if found > 0 {
        let inv = 1.0 / found as f64;
        if let Some(dir) = (align_sum * inv).normalize() {
            steer += (dir * species.cruise_speed - me.velocity) * params.align_gain;
        }
        let to_center = coh_sum * inv - me.position;
        let c_len = to_center.length();
        if c_len > 1e-4 {
            let pull = (c_len / species.perception_radius).min(1.0);
            steer += (to_center / c_len) * (species.cohesion_weight * (0.4 + 0.6 * pull));
        }
    }
    (steer, max_nbr_agit)
}

/// Applies turn-rate and speed limits to `steer` and computes the smoothed
/// coordinated banking roll angle.
#[inline]
fn limit_velocity_and_bank(
    me: Boid,
    fwd: Vec3,
    speed: f64,
    steer: Vec3,
    next_agit: f64,
    params: &StepParams<'_>,
) -> (Vec3, f64) {
    let species = params.species;
    let target_speed = if next_agit > 0.05 {
        species.cruise_speed + (species.max_speed - species.cruise_speed) * next_agit
    } else {
        species.cruise_speed
    };

    let accel = steer * species.cruise_speed + params.wind_accel;
    let desired_vel = if params.single_agent
        && steer.length_squared() == 0.0
        && params.wind_accel.length_squared() == 0.0
    {
        me.velocity
    } else {
        let candidate = me.velocity + accel * params.dt;
        let cand_len = candidate.length();
        let cand_dir = unit_or(candidate, fwd);
        let new_dir = rotate_toward_cos(fwd, cand_dir, params.max_turn, params.cos_max_turn_safe);
        let desired_spd =
            simbiguity_math::clamp_f64(cand_len, species.min_speed, species.max_speed);
        let blended_spd = desired_spd + (target_speed - desired_spd) * params.spd_blend;
        let dv = simbiguity_math::clamp_f64(blended_spd - speed, -params.max_dv, params.max_dv);
        let final_spd =
            simbiguity_math::clamp_f64(speed + dv, species.min_speed, species.max_speed);
        new_dir * final_spd
    };

    let dv_vec = (desired_vel - me.velocity) / params.dt;
    let right_raw = if fwd.y.abs() > 0.96 {
        Vec3::new(0.0, -fwd.z, fwd.y)
    } else {
        Vec3::new(fwd.z, 0.0, -fwd.x)
    };
    let right = unit_or(right_raw, Vec3::X);
    let lat_a = dv_vec.dot(right);
    let target_bank = simbiguity_math::clamp_f64(
        atan2(lat_a, GRAVITY) * species.bank_gain,
        -MAX_BANK_RAD,
        MAX_BANK_RAD,
    );
    let next_bank = me.bank_rad + (target_bank - me.bank_rad) * params.bank_blend;
    (desired_vel, next_bank)
}

/// Computes next `(Boid, needs_clearance_watch)` for agent `i`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_boid_step(
    i: usize,
    self_slot: Option<usize>,
    cell_nbr: &CellNbrRanges,
    boids: &[Boid],
    params: &StepParams<'_>,
    hash: &SpatialHash,
    wander: Vec3,
    nearest: &mut [(usize, f64); MAX_K],
    sep_buf: &mut Vec<(u64, Vec3)>,
) -> (Boid, bool) {
    let me = boids[i];
    let species = params.species;
    let speed = me.velocity.length().max(1e-6);
    let fwd = me.velocity / speed;

    let (found, sep_force, min_d2) = if params.single_agent {
        (0, Vec3::ZERO, f64::INFINITY)
    } else {
        hash.query_boid_in_cell(
            i,
            self_slot,
            cell_nbr,
            me.position,
            fwd,
            species.fov_cos,
            params.k,
            species.perception_radius,
            params.sep_r,
            params.sep_reach,
            params.close_watch_sq,
            &mut nearest[..params.k],
            sep_buf,
        )
    };

    let (mut steer, max_nbr_agit) =
        social_steering(me, sep_force, boids, &nearest[..found], params);

    let (pred_steer, direct_alarm) = evasion_response(params.predator, me.position);
    steer += pred_steer * species.predator_weight;
    let wave_agit = (max_nbr_agit * 0.86).max(me.agitation * params.agit_decay);
    let next_agit = simbiguity_math::clamp_f64(direct_alarm.max(wave_agit), 0.0, 1.0);

    for obs in params.obstacles {
        steer += obs.avoidance_force(me.position, params.obs_clearance) * species.obstacle_weight;
    }
    let wall_push = params.bounds.turn_back(me.position);
    if !params.single_agent || wall_push.length_squared() > 0.0 {
        steer += wall_push * species.boundary_weight;
    }
    if params.has_wander {
        steer += wander;
    }

    let (desired_vel, next_bank) =
        limit_velocity_and_bank(me, fwd, speed, steer, next_agit, params);

    (
        Boid {
            position: me.position,
            velocity: desired_vel,
            bank_rad: next_bank,
            agitation: next_agit,
        },
        min_d2 <= params.close_watch_sq,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `StepParams::build` produces a conservative `cos_max_turn_safe >= cos(max_turn)` across small, medium, and >= pi turn limits.
    #[test]
    fn step_params_cos_bound_is_never_below_true_cosine() {
        let species = Species::starling();
        let bounds = Bounds::murmuration();
        let pred = Predator::inactive();
        for dt in [1.0 / 120.0, 1.0 / 30.0, 0.4, 2.0] {
            let p = StepParams::build(
                10,
                &species,
                &bounds,
                &[],
                &pred,
                Vec3::ZERO,
                dt,
                species.separation_radius * 0.985,
            );
            if p.max_turn < core::f64::consts::PI {
                assert!(
                    p.cos_max_turn_safe >= simbiguity_math::float::cos(p.max_turn),
                    "dt={dt}: safe={} < cos({})",
                    p.cos_max_turn_safe,
                    p.max_turn
                );
            } else {
                assert!(p.cos_max_turn_safe < -1.0);
            }
        }
    }

    /// Verifies `limit_velocity_and_bank` keeps speed within `[min_speed, max_speed]` and banks into lateral turns.
    #[test]
    fn limit_velocity_and_bank_enforces_speed_and_banking() {
        let species = Species::starling();
        let bounds = Bounds::murmuration();
        let pred = Predator::inactive();
        let params = StepParams::build(
            10,
            &species,
            &bounds,
            &[],
            &pred,
            Vec3::ZERO,
            1.0 / 30.0,
            species.separation_radius * 0.985,
        );
        let me = Boid {
            position: Vec3::new(0.0, 20.0, 0.0),
            velocity: Vec3::new(0.0, 0.0, species.cruise_speed),
            bank_rad: 0.0,
            agitation: 0.0,
        };
        let (vel, bank) = limit_velocity_and_bank(
            me,
            Vec3::Z,
            species.cruise_speed,
            Vec3::new(2.0, 0.0, 0.0),
            0.0,
            &params,
        );
        let spd = vel.length();
        assert!(spd >= species.min_speed - 1e-9 && spd <= species.max_speed + 1e-9);
        assert!(bank.abs() > 1e-3 && bank.abs() <= MAX_BANK_RAD);
    }
}
