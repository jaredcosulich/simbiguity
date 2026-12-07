//! Finding contacts: the broad phase (a bounding-volume hierarchy over
//! the bodies' boxes, and each static mesh's own triangle tree) and the
//! narrow phase ([`crate::contacts`]) that turns each close pair into a
//! manifold for the impulse solver.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_math::Vec3;

use crate::constraints::Ground;
use crate::contacts::{collide, collide_half_space, collide_triangle};
use crate::impulse::{new_constraint, Constraint};
use crate::rigid::RigidBody;
use crate::sleep::is_awake;
use crate::solver::{CONTACT_MARGIN, GROUND_KEY, STATIC_FLAG};
use crate::surface::{pair_friction, StaticBody, SurfaceFriction};

/// Broad and narrow phase: every manifold this step must solve, waking
/// sleeping bodies that something awake has touched.
pub(crate) fn find_contacts(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
) -> Vec<Constraint> {
    let n = bodies.len();
    let awake: Vec<bool> = bodies.iter().map(is_awake).collect();
    let bounds: Vec<Aabb> = bodies
        .iter()
        .map(|b| b.bounds().expanded(CONTACT_MARGIN))
        .collect();
    let tree = Bvh::build(&bounds);
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..n {
        if !awake[i] {
            continue;
        }
        for j in tree.overlapping(&bounds[i], &bounds) {
            if j == i || (bodies[i].kinematic && bodies[j].kinematic) {
                continue;
            }
            pairs.push((i.min(j), i.max(j)));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();

    let cores: Vec<_> = bodies.iter().map(RigidBody::core).collect();
    let mut constraints = Vec::new();
    for &(i, j) in &pairs {
        if let Some(m) = collide(&cores[i], &cores[j], CONTACT_MARGIN) {
            for k in [i, j] {
                if !awake[k] && !bodies[k].kinematic {
                    bodies[k].wake();
                }
            }
            let friction = pair_friction(surface(&bodies[i]), surface(&bodies[j]));
            let restitution = bodies[i].restitution.max(bodies[j].restitution);
            constraints.push(new_constraint(
                i,
                j,
                (i as u32, j as u32, 0),
                m,
                friction,
                restitution,
            ));
        }
    }

    for i in 0..n {
        if bodies[i].kinematic || bodies[i].sleeping {
            continue;
        }
        let body_surface = surface(&bodies[i]);
        for (k, s) in statics.iter().enumerate() {
            if !s.collider.bounds().overlaps(&bounds[i]) {
                continue;
            }
            let friction = pair_friction((s.material, s.friction, s.friction_scale), body_surface);
            let restitution = s.restitution.max(bodies[i].restitution);
            for t in s.collider.bvh().triangles_near(&bounds[i]) {
                let tri = s.collider.mesh().triangle(t);
                let face = s.collider.face_normal(t);
                if let Some(m) = collide_triangle(tri, face, &cores[i], CONTACT_MARGIN) {
                    constraints.push(new_constraint(
                        n,
                        i,
                        (STATIC_FLAG | k as u32, i as u32, t as u32),
                        m,
                        friction,
                        restitution,
                    ));
                }
            }
        }
        if let Some(g) = ground {
            if let Some(m) = collide_half_space(Vec3::Y, g.y, &cores[i], CONTACT_MARGIN) {
                // The ground has always multiplied coefficients; keep that
                // so existing scenes behave as before.
                let friction = g.friction * bodies[i].friction * bodies[i].friction_scale;
                let restitution = g.restitution * bodies[i].restitution;
                constraints.push(new_constraint(
                    n,
                    i,
                    (GROUND_KEY, i as u32, 0),
                    m,
                    friction,
                    restitution,
                ));
            }
        }
    }
    constraints
}

fn surface(b: &RigidBody) -> SurfaceFriction<'static> {
    (b.material, b.friction, b.friction_scale)
}
