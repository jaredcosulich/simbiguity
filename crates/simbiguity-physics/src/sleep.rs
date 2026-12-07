//! Sleeping: a group of touching bodies that has stayed still for
//! [`TIME_TO_SLEEP`] seconds stops being simulated until something awake
//! touches it, so a room full of resting objects costs almost nothing.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::impulse::Constraint;
use crate::rigid::{RigidBody, TIME_TO_SLEEP};

/// A body slower than this (m/s, and [`SLEEP_ANGULAR`] rad/s) counts as
/// still for sleeping.
pub const SLEEP_LINEAR: f64 = 0.05;

/// Spin below this (rad/s) counts as still for sleeping.
pub const SLEEP_ANGULAR: f64 = 0.05;

/// Whether `b` takes part in this step: an awake dynamic body, or a
/// kinematic one that is moving.
pub(crate) fn is_awake(b: &RigidBody) -> bool {
    if b.kinematic {
        b.linear_velocity.length_squared() > 0.0 || b.angular_velocity.length_squared() > 0.0
    } else {
        !b.sleeping
    }
}

/// Groups touching or jointed moving bodies into islands (union–find) and
/// puts an island to sleep once every body in it has been still long
/// enough. `links` are the body pairs held by joints.
pub(crate) fn update_sleep(
    bodies: &mut [RigidBody],
    constraints: &[Constraint],
    links: &[(usize, usize)],
    dt: f64,
) {
    let n = bodies.len();
    for b in bodies.iter_mut() {
        if b.kinematic || b.sleeping {
            continue;
        }
        let still = b.linear_velocity.length_squared() < SLEEP_LINEAR * SLEEP_LINEAR
            && b.angular_velocity.length_squared() < SLEEP_ANGULAR * SLEEP_ANGULAR;
        b.still_time = if still { b.still_time + dt } else { 0.0 };
    }
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let pairs = constraints
        .iter()
        .map(|c| (c.a, c.b))
        .chain(links.iter().copied());
    for (a, b) in pairs {
        if a >= n || b >= n || bodies[a].kinematic || bodies[b].kinematic {
            continue;
        }
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra != rb {
            parent[ra.max(rb)] = ra.min(rb);
        }
    }
    let mut island_still = alloc::vec![f64::INFINITY; n];
    for (i, b) in bodies.iter().enumerate() {
        if b.kinematic || b.sleeping {
            continue;
        }
        let r = find(&mut parent, i);
        island_still[r] = island_still[r].min(b.still_time);
    }
    for (i, b) in bodies.iter_mut().enumerate() {
        if b.kinematic || b.sleeping {
            continue;
        }
        let r = find(&mut parent, i);
        if island_still[r] >= TIME_TO_SLEEP {
            b.sleeping = true;
            b.linear_velocity = Vec3::ZERO;
            b.angular_velocity = Vec3::ZERO;
        }
    }
}
