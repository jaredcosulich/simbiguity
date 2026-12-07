//! Finding contacts: the broad phase (a bounding-volume hierarchy over
//! the bodies' boxes, and each static mesh's own triangle tree) and the
//! narrow phase ([`crate::contacts`]) that turns each close pair into a
//! manifold for the impulse solver.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_math::Vec3;

use crate::ccd::sweep_margin;
use crate::constraints::Ground;
use crate::contacts::{
    collide, collide_along, collide_half_space, collide_triangle, ConvexCore, Manifold,
};
use crate::impulse::{new_constraint, Constraint};
use crate::rigid::RigidBody;
use crate::sleep::is_awake;
use crate::solver::{CacheEntry, CONTACT_MARGIN, GROUND_KEY, STATIC_FLAG};
use crate::surface::{pair_friction, StaticBody, SurfaceFriction};

/// Broad and narrow phase: every manifold this step must solve, waking
/// sleeping bodies that something awake has touched.
///
/// With continuous collision on (`dt` given), a body that needs it looks
/// for contacts as far ahead as it can travel in `dt` seconds, not just
/// [`CONTACT_MARGIN`]: those *speculative* contacts let the solver slow it
/// to exactly touch a thin sheet instead of stepping past it (see
/// [`crate::ccd`]).
pub(crate) fn find_contacts(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    dt: Option<f64>,
    last: &[CacheEntry],
) -> Vec<Constraint> {
    let n = bodies.len();
    let awake: Vec<bool> = bodies.iter().map(is_awake).collect();
    let margins = contact_margins(bodies, dt);
    let bounds: Vec<Aabb> = bodies
        .iter()
        .zip(&margins)
        .map(|(b, m)| b.bounds().expanded(*m))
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
        let margin = pair_margin(margins[i], margins[j]);
        let key = (i as u32, j as u32, 0);
        if let Some(m) = collide_keeping_side(&cores[i], &cores[j], key, last, margin) {
            for k in [i, j] {
                if !awake[k] && !bodies[k].kinematic {
                    bodies[k].wake();
                }
            }
            let friction = pair_friction(surface(&bodies[i]), surface(&bodies[j]));
            let restitution = bodies[i].restitution.max(bodies[j].restitution);
            constraints.push(new_constraint(i, j, key, m, friction, restitution));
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
            let friction = pair_friction(
                (s.material, s.friction, s.friction_kinetic, s.friction_scale),
                body_surface,
            );
            let restitution = s.restitution.max(bodies[i].restitution);
            for t in s.collider.bvh().triangles_near(&bounds[i]) {
                let tri = s.collider.mesh().triangle(t);
                let face = s.collider.face_normal(t);
                if let Some(m) = collide_triangle(tri, face, &cores[i], margins[i]) {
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
            if let Some(m) = collide_half_space(Vec3::Y, g.y, &cores[i], margins[i]) {
                // The ground has always multiplied coefficients; keep that
                // so existing scenes behave as before.
                let friction = g.friction * bodies[i].friction * bodies[i].friction_scale;
                let friction_kinetic =
                    (g.friction * bodies[i].friction_kinetic * bodies[i].friction_scale)
                        .min(friction);
                let restitution = g.restitution * bodies[i].restitution;
                constraints.push(new_constraint(
                    n,
                    i,
                    (GROUND_KEY, i as u32, 0),
                    m,
                    (friction, friction_kinetic),
                    restitution,
                ));
            }
        }
    }
    constraints
}

/// Each body's contact margin this step, metres: the usual
/// [`CONTACT_MARGIN`], plus how far it can travel in `dt` seconds if it
/// needs continuous collision ([`sweep_margin`]). With continuous
/// collision off (`dt` is `None`) every body gets just the usual margin.
pub(crate) fn contact_margins(bodies: &[RigidBody], dt: Option<f64>) -> Vec<f64> {
    bodies
        .iter()
        .map(|b| CONTACT_MARGIN + dt.map_or(0.0, |dt| sweep_margin(b, dt)))
        .collect()
}

/// The margin for a pair of bodies whose own margins are `a` and `b`.
///
/// Each body's margin is the shared [`CONTACT_MARGIN`] plus its own
/// sweep. The pair's gap can close by both sweeps at once, so the pair
/// looks ahead by both, but only one shared margin: two resting boxes
/// still look exactly [`CONTACT_MARGIN`] ahead, as they always have.
pub(crate) fn pair_margin(a: f64, b: f64) -> f64 {
    a + b - CONTACT_MARGIN
}

/// The manifold between bodies `a` and `b` (contact key `key`) within
/// `margin`, kept on the side it was on last step.
///
/// The usual [`collide`] pushes two overlapping shapes apart the
/// shortest way. A key pressed 0.3 mm into a 0.4 mm sheet is nearer the
/// sheet's *bottom* face, so the shortest way out is down, through the
/// paper. If last step's contact for this pair (found in the sorted cache
/// `last`) had a normal pointing the other way, this measures along that
/// old normal instead ([`collide_along`]), and the key comes back out of
/// the top.
pub(crate) fn collide_keeping_side(
    a: &ConvexCore,
    b: &ConvexCore,
    key: (u32, u32, u32),
    last: &[CacheEntry],
    margin: f64,
) -> Option<Manifold> {
    let m = collide(a, b, margin)?;
    match last.binary_search_by(|e| e.key.cmp(&key)) {
        Ok(e) if m.normal.dot(last[e].normal) < 0.0 => collide_along(a, b, last[e].normal, margin),
        _ => Some(m),
    }
}

fn surface(b: &RigidBody) -> SurfaceFriction<'static> {
    (b.material, b.friction, b.friction_kinetic, b.friction_scale)
}
