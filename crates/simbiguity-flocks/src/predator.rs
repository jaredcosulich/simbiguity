//! Predator state, pursuit/steered motion, flash-expansion evasion forces
//! and propagating agitation waves.

use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;

use crate::boids::Bounds;

/// How a predator chooses where to fly or swim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PredatorMode {
    /// Autonomous stooping/sweeping pursuit through the flock centroid.
    Pursue,
    /// Steered directly toward an explicit world-space target point.
    Steered,
}

/// A hawk, falcon or hunting fish that scatters the flock on approach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Predator {
    /// Whether the predator is currently present and alarming the flock.
    pub active: bool,
    /// Steering mode ([`PredatorMode::Pursue`] or [`PredatorMode::Steered`]).
    pub mode: PredatorMode,
    /// World-space position, m.
    pub position: Vec3,
    /// World-space velocity, m/s.
    pub velocity: Vec3,
    /// Target point in [`PredatorMode::Steered`] mode, m.
    pub target: Vec3,
    /// Cruising speed of the predator, m/s.
    pub speed: f64,
    /// Distance within which prey detect the predator and trigger flash-expansion, m.
    pub fear_radius: f64,
    /// Strength of lateral split perpendicular to the predator's path (`0..=2`).
    pub split_bias: f64,
    /// Internal phase clock for smooth autonomous swoops, s.
    pub phase: f64,
}

impl Predator {
    /// Creates an inactive predator with sensible defaults for starlings.
    pub fn inactive() -> Predator {
        Predator {
            active: false,
            mode: PredatorMode::Pursue,
            position: Vec3::new(0.0, 32.0, -35.0),
            velocity: Vec3::new(0.0, 0.0, 16.0),
            target: Vec3::new(0.0, 22.0, 0.0),
            speed: 19.0,
            fear_radius: 14.0,
            split_bias: 0.75,
            phase: 0.0,
        }
    }

    /// A peregrine falcon configured to dive through a starling murmuration.
    pub fn falcon(position: Vec3) -> Predator {
        Predator {
            active: true,
            mode: PredatorMode::Pursue,
            position,
            velocity: Vec3::new(14.0, -2.0, 12.0),
            target: Vec3::new(0.0, 22.0, 0.0),
            speed: 19.5,
            fear_radius: 15.0,
            split_bias: 0.8,
            phase: 0.0,
        }
    }

    /// A hunting pelagic fish (tuna/shark) configured to split a sardine school.
    pub fn shark(position: Vec3) -> Predator {
        Predator {
            active: true,
            mode: PredatorMode::Pursue,
            position,
            velocity: Vec3::new(4.2, 0.0, 1.5),
            target: Vec3::new(0.0, 0.0, 0.0),
            speed: 5.2,
            fear_radius: 5.5,
            split_bias: 1.05,
            phase: 0.0,
        }
    }
}

#[inline(never)]
fn evasion_response_inner(predator: &Predator, away: Vec3, dist_sq: f64, r: f64) -> (Vec3, f64) {
    let dist = sqrt(dist_sq).max(1e-4);
    let radial = Vec3::new(away.x / dist, away.y / dist, away.z / dist);
    let urgency = 1.0 - dist / r;
    let gain = urgency * urgency * (1.5 + 2.5 * urgency);

    // Component perpendicular to the predator's velocity vector so schools
    // cleanly part to either side of a charging predator and re-form behind it.
    let pred_dir = predator.velocity.normalize().unwrap_or(Vec3::Z);
    let proj = away.dot(pred_dir);
    let lateral_raw = away - pred_dir * proj;
    let lateral = lateral_raw
        .normalize()
        .unwrap_or_else(|| radial.cross(Vec3::Y).normalize().unwrap_or(Vec3::X));

    let dir = (radial + lateral * predator.split_bias)
        .normalize()
        .unwrap_or(radial);
    (dir * gain, urgency.clamp(0.0, 1.0))
}

/// Computes the predator evasion steering vector and direct alarm level (`0..=1`)
/// for a single agent at `agent_pos`.
///
/// Combines radial flight away from the predator with a perpendicular
/// "fountain / split" component away from the predator's line of travel,
/// producing the flash-expansion and split-and-rejoin patterns seen in real
/// starling flocks and sardine schools.
#[inline]
pub fn evasion_response(predator: &Predator, agent_pos: Vec3) -> (Vec3, f64) {
    if !predator.active || predator.fear_radius <= 0.0 {
        return (Vec3::ZERO, 0.0);
    }
    let ax = agent_pos.x - predator.position.x;
    let ay = agent_pos.y - predator.position.y;
    let az = agent_pos.z - predator.position.z;
    let dist_sq = ax * ax + ay * ay + az * az;
    let r = predator.fear_radius;
    if dist_sq >= r * r {
        return (Vec3::ZERO, 0.0);
    }
    evasion_response_inner(predator, Vec3::new(ax, ay, az), dist_sq, r)
}

/// Advances the predator by `dt` seconds, either swooping through `flock_center`
/// or steering toward its explicit `target`, while staying safely above the ground
/// and inside the bounding volume.
pub fn step_predator(predator: &mut Predator, flock_center: Vec3, bounds: &Bounds, dt: f64) {
    if !predator.active || dt <= 0.0 {
        return;
    }
    predator.phase += dt;

    let goal = match predator.mode {
        PredatorMode::Pursue => {
            // Sweep in a figure-8 dive through the flock centroid so the flock
            // repeatedly parts, flashes outward, and re-forms.
            let span = (bounds.max - bounds.min) * 0.22;
            let (s1, c1) = sin_cos(predator.phase * 0.55);
            let (s2, _) = sin_cos(predator.phase * 1.1);
            let offset = Vec3::new(c1 * span.x, s2 * span.y * 0.45, s1 * span.z);
            flock_center + offset
        }
        PredatorMode::Steered => predator.target,
    };

    let to_goal = goal - predator.position;
    let dist = to_goal.length();
    let desired_dir = if dist > 1e-4 {
        to_goal / dist
    } else {
        predator.velocity.normalize().unwrap_or(Vec3::Z)
    };
    let desired_speed = match predator.mode {
        PredatorMode::Pursue => predator.speed,
        PredatorMode::Steered => {
            if dist < 2.0 {
                predator.speed * (0.35 + 0.65 * (dist / 2.0))
            } else {
                predator.speed
            }
        }
    };
    let desired_vel = desired_dir * desired_speed;

    let blend = (3.2 * dt).min(1.0);
    let mut vel = predator.velocity + (desired_vel - predator.velocity) * blend;
    let speed = vel.length();
    if speed > 1e-6 {
        let clamped =
            simbiguity_math::clamp_f64(speed, predator.speed * 0.35, predator.speed * 1.15);
        vel = vel * (clamped / speed);
    } else {
        vel = desired_dir * predator.speed;
    }

    let mut pos = predator.position + vel * dt;
    let floor_y = bounds.ground_y + bounds.ground_clearance.max(1.0);
    if pos.y < floor_y {
        pos.y = floor_y;
        if vel.y < 0.0 {
            vel.y = -vel.y * 0.4;
        }
    }
    pos.x = simbiguity_math::clamp_f64(pos.x, bounds.min.x, bounds.max.x);
    pos.y = simbiguity_math::clamp_f64(pos.y, floor_y, bounds.max.y);
    pos.z = simbiguity_math::clamp_f64(pos.z, bounds.min.z, bounds.max.z);

    predator.position = pos;
    predator.velocity = vel;
}
