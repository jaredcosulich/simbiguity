//! Collisions: finding which balls touch (broad phase) and pushing them apart
//! with impulses that model bouncing and friction.

use crate::constraints::Ground;
use crate::world::Particle;
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float::floor;

/// Finds every pair of overlapping balls by checking all pairs, O(n²).
/// Simple and obviously correct, so it is the reference the grid is tested
/// against. Particles with radius 0 never collide.
pub fn find_pairs_brute(particles: &[Particle]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for i in 0..particles.len() {
        if particles[i].radius <= 0.0 {
            continue;
        }
        for j in i + 1..particles.len() {
            if particles[j].radius <= 0.0 {
                continue;
            }
            let dist_sq = (particles[i].position - particles[j].position).length_squared();
            let r = particles[i].radius + particles[j].radius;
            if dist_sq < r * r {
                pairs.push((i, j));
            }
        }
    }
    pairs
}

/// Buckets each ball (radius > 0) into a cubic grid cell of side `cell_size`
/// metres and returns `(cell, particle index)` entries sorted by cell, so
/// neighbours end up close together in the list.
pub fn build_spatial_grid(particles: &[Particle], cell_size: f64) -> Vec<((i32, i32, i32), usize)> {
    let mut entries = Vec::new();

    for (i, p) in particles.iter().enumerate() {
        if p.radius <= 0.0 {
            continue;
        }
        let cx = floor(p.position.x / cell_size) as i32;
        let cy = floor(p.position.y / cell_size) as i32;
        let cz = floor(p.position.z / cell_size) as i32;
        entries.push(((cx, cy, cz), i));
    }

    entries.sort_unstable_by_key(|e| e.0);
    entries
}

/// Given sorted grid entries, tests only balls in the same or adjacent cells
/// and returns the overlapping pairs `(i, j)` with `i < j`, sorted so the
/// result is deterministic.
pub fn find_cell_overlaps(
    entries: &[((i32, i32, i32), usize)],
    particles: &[Particle],
) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut checked = Vec::new();

    for i in 0..entries.len() {
        let (cell1, p1_idx) = entries[i];
        for &(cell2, p2_idx) in &entries[i + 1..] {
            let dx = cell1.0 - cell2.0;
            if dx < -1 {
                break;
            }
            if dx.abs() <= 1 {
                let dy = cell1.1 - cell2.1;
                let dz = cell1.2 - cell2.2;
                if dy.abs() <= 1 && dz.abs() <= 1 {
                    let mut a = p1_idx;
                    let mut b = p2_idx;
                    if a > b {
                        core::mem::swap(&mut a, &mut b);
                    }
                    checked.push((a, b));
                }
            }
        }
    }

    checked.sort_unstable();
    checked.dedup();

    for (i, j) in checked {
        let dist_sq = (particles[i].position - particles[j].position).length_squared();
        let r = particles[i].radius + particles[j].radius;
        if dist_sq < r * r {
            pairs.push((i, j));
        }
    }

    pairs.sort_unstable();
    pairs
}

/// Finds overlapping balls with a spatial grid whose cells are one largest
/// diameter wide, so each ball only needs checking against its neighbours.
/// Gives the same pairs as [`find_pairs_brute`], much faster for many balls.
pub fn find_pairs_broadphase(particles: &[Particle]) -> Vec<(usize, usize)> {
    let mut max_radius = 0.0_f64;
    for p in particles {
        if p.radius > max_radius {
            max_radius = p.radius;
        }
    }
    if max_radius <= 0.0 {
        return vec![];
    }

    let cell_size = 2.0 * max_radius;
    let entries = build_spatial_grid(particles, cell_size);
    find_cell_overlaps(&entries, particles)
}

use crate::impact::RESTING_GRAVITY_FACTOR;
pub use crate::impact::{record_impact, Impact, ImpactKind, IMPACT_THRESHOLD, MAX_IMPACTS};

/// Resolves one ball-ball contact: pushes the balls apart in proportion to
/// their inverse masses, then, if they are approaching, applies an impulse
/// along the contact normal using the smaller restitution of the two.
/// Raises `max_impulse` (N·s) if this impulse is the largest so far.
pub fn resolve_particle_collision(p1: &mut Particle, p2: &mut Particle, max_impulse: &mut f64) {
    resolve_particle_collision_with_impacts(p1, p2, max_impulse, 0.0, None);
}

/// Like [`resolve_particle_collision`], also recording a [`ImpactKind::BallBall`]
/// impact into `impacts` when `Some` and the closing speed exceeds `resting_speed`.
fn resolve_particle_collision_with_impacts(
    p1: &mut Particle,
    p2: &mut Particle,
    max_impulse: &mut f64,
    resting_speed: f64,
    impacts: Option<&mut Vec<Impact>>,
) {
    let diff = p2.position - p1.position;
    let dist = diff.length();
    let r = p1.radius + p2.radius;

    if dist < r && dist > 0.0 {
        let n = diff / dist;
        let pen = r - dist;

        let w1 = if p1.pinned { 0.0 } else { 1.0 / p1.mass };
        let w2 = if p2.pinned { 0.0 } else { 1.0 / p2.mass };
        let w_sum = w1 + w2;
        if w_sum > 0.0 {
            let move1 = -n * (pen * w1 / w_sum);
            let move2 = n * (pen * w2 / w_sum);

            p1.position += move1;
            p2.position += move2;

            let v_rel = p2.velocity - p1.velocity;
            let v_rel_n = v_rel.dot(n);

            if v_rel_n < 0.0 {
                let speed = -v_rel_n;
                let e = p1.restitution.min(p2.restitution);
                let j_mag = -(1.0 + e) * v_rel_n / w_sum;
                if j_mag > *max_impulse {
                    *max_impulse = j_mag;
                }
                if let Some(buf) = impacts {
                    if speed > resting_speed {
                        record_impact(
                            buf,
                            Impact {
                                impulse: j_mag,
                                speed,
                                position: p1.position + n * p1.radius,
                                kind: ImpactKind::BallBall,
                            },
                        );
                    }
                }

                let impulse = n * j_mag;
                p1.velocity -= impulse * w1;
                p2.velocity += impulse * w2;
            }
        }
    }
}

/// If the particle is moving down into the ground, reverses its vertical
/// velocity scaled by the restitution (v_y → −e·v_y) and returns the
/// impulse used, in N·s; otherwise returns 0.
pub fn apply_normal_impulse(p: &mut Particle, g: &Ground) -> f64 {
    let v_rel_y = p.velocity.y;
    if v_rel_y < 0.0 {
        let e = p.restitution.min(g.restitution);
        let j_normal = -(1.0 + e) * v_rel_y * p.mass;
        p.velocity.y += j_normal / p.mass;
        j_normal
    } else {
        0.0
    }
}

/// Applies Coulomb friction against the particle's sliding (horizontal)
/// velocity: at most μ times the normal impulse `j_normal`, or μ·m·g·dt when
/// resting on the ground, and never more than needed to stop it. Returns the
/// friction impulse applied, in N·s.
pub fn apply_friction_impulse(
    p: &mut Particle,
    g: &Ground,
    dt: f64,
    gravity_len: f64,
    j_normal: f64,
) -> f64 {
    if g.friction <= 0.0 {
        return 0.0;
    }
    let mut v_tangent = p.velocity;
    v_tangent.y = 0.0;
    let v_tangent_len = v_tangent.length();
    if v_tangent_len == 0.0 {
        return 0.0;
    }

    let max_friction_j = g.friction * j_normal;
    let max_kin_friction_j = g.friction * p.mass * gravity_len * dt;
    let mut applied_j = max_friction_j;
    if j_normal == 0.0 && p.velocity.y.abs() < 1e-6 {
        applied_j = max_kin_friction_j;
    }

    let j_req = p.mass * v_tangent_len;
    let j_fric = applied_j.min(j_req);
    if j_fric > 0.0 {
        let dir = -v_tangent / v_tangent_len;
        let delta_v = dir * (j_fric / p.mass);
        p.velocity += delta_v;
        p.position.x += delta_v.x * (dt * 0.5);
        p.position.z += delta_v.z * (dt * 0.5);
    }
    j_fric
}

/// Resolves one unpinned ball against the ground: lifts it out of the floor,
/// then applies a bounce and a friction impulse. Raises `max_impulse` (N·s)
/// if either impulse is the largest so far.
pub fn resolve_ground_collision(
    p: &mut Particle,
    g: &Ground,
    dt: f64,
    gravity_len: f64,
    max_impulse: &mut f64,
) {
    resolve_ground_collision_with_impacts(p, g, dt, gravity_len, max_impulse, 0.0, None);
}

/// Like [`resolve_ground_collision`], also recording an [`ImpactKind::BallFloor`]
/// impact into `impacts` when `Some` and the closing speed exceeds `resting_speed`.
fn resolve_ground_collision_with_impacts(
    p: &mut Particle,
    g: &Ground,
    dt: f64,
    gravity_len: f64,
    max_impulse: &mut f64,
    resting_speed: f64,
    impacts: Option<&mut Vec<Impact>>,
) {
    if p.pinned {
        return;
    }
    let bottom = p.position.y - p.radius;
    if bottom < g.y {
        let pen = g.y - bottom;
        p.position.y += pen;

        let closing_speed = -p.velocity.y;
        let j_normal = apply_normal_impulse(p, g);
        if let Some(buf) = impacts {
            if closing_speed > resting_speed && j_normal > 0.0 {
                record_impact(
                    buf,
                    Impact {
                        impulse: j_normal,
                        speed: closing_speed,
                        position: Vec3::new(p.position.x, g.y, p.position.z),
                        kind: ImpactKind::BallFloor,
                    },
                );
            }
        }
        let j_fric = apply_friction_impulse(p, g, dt, gravity_len, j_normal);

        if j_normal > *max_impulse {
            *max_impulse = j_normal;
        }
        if j_fric > *max_impulse {
            *max_impulse = j_fric;
        }
    }
}

/// Resolves all ball-ball and ball-ground contacts, repeating the passes
/// (up to 8) until no impulse is bigger than 1e-12 N·s, so stacks of balls
/// settle instead of sinking into each other.
pub fn resolve_collisions(
    particles: &mut [Particle],
    ground: &Option<Ground>,
    dt: f64,
    gravity_len: f64,
) {
    resolve_collisions_with_impacts(particles, ground, dt, gravity_len, None);
}

/// Like [`resolve_collisions`], recording the step's strongest impacts into
/// `impacts` when `Some`.
///
/// Ground hits are recorded only on the first pass (later passes are settling
/// corrections against the floor); ball–ball hits above the per-step gravity
/// resting floor are recorded as momentum transfers propagate across touching
/// chains such as Newton's cradle.
pub(crate) fn resolve_collisions_with_impacts(
    particles: &mut [Particle],
    ground: &Option<Ground>,
    dt: f64,
    gravity_len: f64,
    mut impacts: Option<&mut Vec<Impact>>,
) {
    let resting_speed = RESTING_GRAVITY_FACTOR * gravity_len * dt;
    let mut passes = 0;
    loop {
        passes += 1;
        let mut max_impulse = 0.0_f64;

        let pairs = find_pairs_broadphase(particles);
        for (i, j) in pairs {
            let (p1, p2) = if i < j {
                let (left, right) = particles.split_at_mut(j);
                (&mut left[i], &mut right[0])
            } else {
                let (left, right) = particles.split_at_mut(i);
                (&mut right[0], &mut left[j])
            };
            resolve_particle_collision_with_impacts(
                p1,
                p2,
                &mut max_impulse,
                resting_speed,
                impacts.as_deref_mut(),
            );
        }

        if let Some(g) = ground {
            let record_floor = passes == 1;
            for p in particles.iter_mut() {
                resolve_ground_collision_with_impacts(
                    p,
                    g,
                    dt,
                    gravity_len,
                    &mut max_impulse,
                    resting_speed,
                    if record_floor {
                        impacts.as_deref_mut()
                    } else {
                        None
                    },
                );
            }
        }

        if max_impulse <= 1e-12 || passes >= 8 {
            break;
        }
    }
}

use crate::rigid::{RigidBody, Shape};
use simbiguity_math::Vec3;

/// Returns the world-space points (m) where a rigid body pokes below the
/// ground: the lowest point of a sphere, or each box corner under the floor.
pub fn generate_rigid_ground_contacts(b: &RigidBody, g: &Ground) -> alloc::vec::Vec<Vec3> {
    let mut contacts = alloc::vec::Vec::new();
    match b.shape {
        Shape::Sphere { r } => {
            if b.position.y - r < g.y {
                contacts.push(Vec3::new(b.position.x, b.position.y - r, b.position.z));
            }
        }
        _ => {
            // Every other shape: its core corners, lowered by its radius.
            let core = b.core();
            for p in core.points {
                let world_p = p - Vec3::Y * core.radius;
                if world_p.y < g.y {
                    contacts.push(world_p);
                }
            }
        }
    }
    contacts
}

/// Applies a bounce impulse at contact offset `r_vec` (m, from the centre of
/// mass) along `normal`, given the approach speed `vn` (m/s, negative when
/// closing). The effective mass includes rotation, so off-centre hits also
/// spin the body. Returns the impulse size, in N·s.
pub fn apply_rigid_normal_impulse(
    b: &mut RigidBody,
    r_vec: Vec3,
    normal: Vec3,
    vn: f64,
    restitution: f64,
    max_impulse: &mut f64,
) -> f64 {
    let r_cross_n = r_vec.cross(normal);
    let i_inv_r_cross_n = b.apply_inv_inertia_world(r_cross_n);
    let eff_mass = b.inv_mass + r_cross_n.dot(i_inv_r_cross_n);

    let j_mag = -(1.0 + restitution) * vn / eff_mass;
    let j = normal * j_mag;

    b.linear_velocity += j * b.inv_mass;
    b.angular_velocity += b.apply_inv_inertia_world(r_vec.cross(j));

    *max_impulse = max_impulse.max(j_mag.abs());
    j_mag
}

/// Applies a friction impulse at contact offset `r_vec` that opposes the
/// contact point's sliding velocity, capped at `friction` × the normal
/// impulse `j_mag` (Coulomb's law). This is what makes a ball start rolling.
pub fn apply_rigid_friction_impulse(
    b: &mut RigidBody,
    r_vec: Vec3,
    normal: Vec3,
    j_mag: f64,
    friction: f64,
    max_impulse: &mut f64,
) {
    let v_after = b.linear_velocity + b.angular_velocity.cross(r_vec);
    let vt = v_after - normal * v_after.dot(normal);
    if vt.length() > 1e-6 {
        let tangent = vt.normalize().unwrap_or(Vec3::X);
        let v_t = v_after.dot(tangent);
        let r_cross_t = r_vec.cross(tangent);
        let eff_mass_t = b.inv_mass + r_cross_t.dot(b.apply_inv_inertia_world(r_cross_t));
        let mut jt = -v_t / eff_mass_t;

        let max_jt = friction * j_mag;
        if jt.abs() > max_jt {
            jt = jt.signum() * max_jt;
        }
        let j_f = tangent * jt;
        b.linear_velocity += j_f * b.inv_mass;
        b.angular_velocity += b.apply_inv_inertia_world(r_vec.cross(j_f));

        *max_impulse = max_impulse.max(jt.abs());
    }
}

/// Resolves a rigid body against the ground: for each contact point, lifts
/// the body out of the floor and, if the point is moving down, applies bounce
/// and friction impulses. Restitution and friction are the products of the
/// body's and the ground's values. `_dt` and `_gravity_len` are unused.
pub fn resolve_rigid_ground_collision(
    b: &mut RigidBody,
    g: &Ground,
    _dt: f64,
    _gravity_len: f64,
    max_impulse: &mut f64,
) {
    let restitution = b.restitution * g.restitution;
    let friction = b.friction * g.friction;

    let contacts = generate_rigid_ground_contacts(b, g);

    for cp in contacts {
        let r_vec = cp - b.position;
        let v = b.linear_velocity + b.angular_velocity.cross(r_vec);
        let penetration = g.y - cp.y;
        if penetration > 0.0 {
            b.position.y += penetration;
        }

        let normal = Vec3::new(0.0, 1.0, 0.0);
        let vn = v.dot(normal);
        if vn < 0.0 {
            let j_mag = apply_rigid_normal_impulse(b, r_vec, normal, vn, restitution, max_impulse);
            apply_rigid_friction_impulse(b, r_vec, normal, j_mag, friction, max_impulse);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::vec::Vec3;

    /// Verifies that broadphase returns correct pairs.
    #[test]
    fn test_find_pairs_broadphase() {
        let p1 = Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 1.0,
        };
        let p2 = Particle {
            mass: 1.0,
            position: Vec3::new(1.0, 0.0, 0.0),
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 1.0,
        };
        let pairs = find_pairs_broadphase(&[p1, p2]);
        assert_eq!(pairs, vec![(0, 1)]);
    }

    /// Verifies that two overlapping particles are pushed apart and velocities updated.
    #[test]
    fn test_resolve_particle_collision() {
        let mut p1 = Particle {
            mass: 1.0,
            position: Vec3::new(0.0, 0.0, 0.0),
            velocity: Vec3::new(1.0, 0.0, 0.0),
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 1.0,
        };
        let mut p2 = Particle {
            mass: 1.0,
            position: Vec3::new(1.0, 0.0, 0.0),
            velocity: Vec3::new(-1.0, 0.0, 0.0),
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 1.0,
        };
        let mut max_impulse = 0.0;
        resolve_particle_collision(&mut p1, &mut p2, &mut max_impulse);
        assert_eq!(p1.position.x, -0.5);
        assert_eq!(p2.position.x, 1.5);
        assert_eq!(p1.velocity.x, -1.0);
        assert_eq!(p2.velocity.x, 1.0);
        assert_eq!(max_impulse, 2.0);
    }

    /// Verifies that a particle colliding with the ground is corrected and bounces.
    #[test]
    fn test_resolve_ground_collision() {
        let mut p = Particle {
            mass: 1.0,
            position: Vec3::new(0.0, 0.5, 0.0),
            velocity: Vec3::new(1.0, -10.0, 0.0),
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 0.5,
        };
        let g = Ground {
            y: 0.0,
            restitution: 1.0,
            friction: 0.0,
        };
        let mut max_impulse = 0.0;
        resolve_ground_collision(&mut p, &g, 0.016, 9.8, &mut max_impulse);
        assert_eq!(p.position.y, 1.0);
        assert_eq!(p.velocity.y, 5.0);
        assert_eq!(max_impulse, 15.0);
    }

    /// Verifies that apply_normal_impulse applies bounce properly
    #[test]
    fn test_apply_normal_impulse() {
        let mut p = Particle {
            mass: 2.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(0.0, -10.0, 0.0),
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 0.5,
        };
        let g = Ground {
            y: 0.0,
            restitution: 1.0,
            friction: 0.0,
        };
        let j = apply_normal_impulse(&mut p, &g);
        assert_eq!(p.velocity.y, 5.0);
        assert_eq!(j, 30.0);
    }

    /// Verifies that apply_friction_impulse applies sliding friction correctly
    #[test]
    fn test_apply_friction_impulse() {
        let mut p = Particle {
            mass: 2.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(10.0, 0.0, 0.0),
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 0.5,
        };
        let g = Ground {
            y: 0.0,
            restitution: 1.0,
            friction: 0.5,
        };
        let j = apply_friction_impulse(&mut p, &g, 0.1, 9.8, 0.0);
        // max kin = 0.5 * 2 * 9.8 * 0.1 = 0.98
        // j_req = 2 * 10 = 20
        assert!((j - 0.98).abs() < 1e-9);
        assert!(p.velocity.x < 10.0);
    }

    /// Verifies build_spatial_grid correctly outputs entries
    #[test]
    fn test_build_spatial_grid() {
        let p = Particle {
            mass: 1.0,
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius: 1.0,
            restitution: 1.0,
        };
        let entries = build_spatial_grid(&[p], 2.0);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, (0, 1, 1));
    }
}
