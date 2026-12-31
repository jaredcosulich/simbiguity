//! Finding contacts: the broad phase (a bounding-volume hierarchy over
//! the bodies' boxes, and each static mesh's own triangle tree) and the
//! narrow phase ([`crate::contacts`]) that turns each close pair into a
//! manifold for the impulse solver.

use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
#[cfg(target_arch = "wasm32")]
use simbiguity_geometry::Bvh;
use simbiguity_math::Vec3;

use crate::ccd::sweep_margin;
use crate::constraints::Ground;
use crate::contacts::{
    collide, collide_along, collide_half_space, collide_triangle, ConvexCore, Manifold,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::contacts::{ManifoldPoint, MAX_MANIFOLD_POINTS};
#[cfg(not(target_arch = "wasm32"))]
use crate::impulse::new_constraint_from_slice;
use crate::impulse::{new_constraint, Constraint};
use crate::rigid::RigidBody;
#[cfg(not(target_arch = "wasm32"))]
use crate::rigid::Shape;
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
        .map(|(b, &m)| swept_broadphase_bounds(b, dt, m))
        .collect();
    let pairs = collect_broadphase_pairs(bodies, &awake, &bounds);

    let mut cores: Vec<Option<ConvexCore>> = Vec::new();
    let mut constraints = Vec::new();
    if !pairs.is_empty() {
        cores.resize(n, None);
    }
    for &(i, j) in &pairs {
        let margin = pair_margin(margins[i], margins[j]);
        let key = (i as u32, j as u32, 0);
        if cores[i].is_none() {
            cores[i] = Some(bodies[i].core());
        }
        if cores[j].is_none() {
            cores[j] = Some(bodies[j].core());
        }
        let (Some(ci), Some(cj)) = (cores[i].as_ref(), cores[j].as_ref()) else {
            continue;
        };
        if let Some(m) = collide_keeping_side(ci, cj, key, last, margin) {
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

    let half_margin = 0.5 * CONTACT_MARGIN;
    for i in 0..n {
        if bodies[i].kinematic || bodies[i].sleeping {
            continue;
        }
        let body_surface = surface(&bodies[i]);
        let static_bounds = if statics.is_empty() {
            bounds[i]
        } else {
            bounds[i].expanded(half_margin)
        };
        for (k, s) in statics.iter().enumerate() {
            if !s.collider.bounds().overlaps(&static_bounds) {
                continue;
            }
            if cores.is_empty() {
                cores.resize(n, None);
            }
            let core_i = cores[i].get_or_insert_with(|| bodies[i].core());
            let friction = pair_friction(
                (s.material, s.friction, s.friction_kinetic, s.friction_scale),
                body_surface,
            );
            let restitution = s.restitution.max(bodies[i].restitution);
            for t in s.collider.bvh().triangles_near(&static_bounds) {
                let tri = s.collider.mesh().triangle(t);
                let face = s.collider.face_normal(t);
                if let Some(m) = collide_triangle(tri, face, core_i, margins[i]) {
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
            if bounds[i].min.y - half_margin <= g.y {
                let friction = g.friction * bodies[i].friction * bodies[i].friction_scale;
                let friction_kinetic =
                    (g.friction * bodies[i].friction_kinetic * bodies[i].friction_scale)
                        .min(friction);
                let restitution = g.restitution * bodies[i].restitution;
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let mut stack_pts = [ManifoldPoint {
                        point: Vec3::ZERO,
                        separation: 0.0,
                    }; MAX_MANIFOLD_POINTS];
                    if let Some(count) =
                        collide_box_ground_into(&bodies[i], g.y, margins[i], &mut stack_pts)
                    {
                        if count > 0 {
                            constraints.push(new_constraint_from_slice(
                                n,
                                i,
                                (GROUND_KEY, i as u32, 0),
                                Vec3::Y,
                                &stack_pts[..count],
                                (friction, friction_kinetic),
                                restitution,
                            ));
                        }
                        continue;
                    }
                }
                if cores.is_empty() {
                    cores.resize(n, None);
                }
                let core_i = cores[i].get_or_insert_with(|| bodies[i].core());
                if let Some(m) = collide_half_space(Vec3::Y, g.y, core_i, margins[i]) {
                    // The ground has always multiplied coefficients; keep that
                    // so existing scenes behave as before.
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
    }
    constraints
}

/// 1D sweep-and-prune broad phase along X returning sorted deduplicated body
/// index pairs whose expanded boxes overlap and have at least one awake,
/// non-kinematic-pair participant (delegates to BVH on `wasm32` to avoid
/// extra sort code size).
fn collect_broadphase_pairs(
    bodies: &[RigidBody],
    awake: &[bool],
    bounds: &[Aabb],
) -> Vec<(usize, usize)> {
    let n = bodies.len();
    #[cfg(target_arch = "wasm32")]
    {
        let tree = Bvh::build(bounds);
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for i in 0..n {
            if !awake[i] {
                continue;
            }
            for j in tree.overlapping(&bounds[i], bounds) {
                if j == i || (awake[j] && j < i) || (bodies[i].kinematic && bodies[j].kinematic) {
                    continue;
                }
                pairs.push((i.min(j), i.max(j)));
            }
        }
        pairs
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut order: Vec<(f64, usize)> = bounds
            .iter()
            .enumerate()
            .map(|(i, b)| (b.min.x, i))
            .collect();
        simbiguity_core::sort::heapsort_by(&mut order, |a, b| {
            a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
        });
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for pos in 0..n {
            let i = order[pos].1;
            let bi = bounds[i];
            let awake_i = awake[i];
            let kin_i = bodies[i].kinematic;
            for &(min_x_j, j) in &order[pos + 1..] {
                if min_x_j > bi.max.x {
                    break;
                }
                if (!awake_i && !awake[j]) || (kin_i && bodies[j].kinematic) {
                    continue;
                }
                let bj = bounds[j];
                if bi.min.y <= bj.max.y
                    && bi.max.y >= bj.min.y
                    && bi.min.z <= bj.max.z
                    && bi.max.z >= bj.min.z
                {
                    pairs.push((i.min(j), i.max(j)));
                }
            }
        }
        simbiguity_core::sort::heapsort_by(&mut pairs, |a, b| a.cmp(b));
        pairs.dedup();
        pairs
    }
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

/// Directional swept broad-phase bounds for body `b`: stretches `b.bounds()`
/// along its linear displacement over `dt` (including acceleration from
/// `b.force`) and expands isotropically by `0.5 * CONTACT_MARGIN` plus its
/// spin reach. Two bodies then overlap iff their swept boxes come within
/// `CONTACT_MARGIN + spin_a + spin_b` (matching [`pair_margin`]).
fn swept_broadphase_bounds(b: &RigidBody, dt: Option<f64>, margin: f64) -> Aabb {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = dt;
        b.bounds().expanded(margin)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let base = b.bounds();
        let half_margin = 0.5 * CONTACT_MARGIN;
        let Some(dt) = dt else {
            return base.expanded(half_margin);
        };
        if margin <= CONTACT_MARGIN {
            return base.expanded(half_margin);
        }
        let spin_reach = b.shape.max_spin_speed(b.angular_velocity_body()) * dt;
        let iso = half_margin + spin_reach;
        let d0 = crate::vec_inline::scale(b.linear_velocity, dt);
        let shifted0 = Aabb {
            min: crate::vec_inline::add(base.min, d0),
            max: crate::vec_inline::add(base.max, d0),
        };
        let mut swept = base.union(shifted0);
        if !b.kinematic && b.force != Vec3::ZERO {
            let v1 = crate::vec_inline::add(
                b.linear_velocity,
                crate::vec_inline::scale(b.force, b.inv_mass * dt),
            );
            let d1 = crate::vec_inline::scale(v1, dt);
            let shifted1 = Aabb {
                min: crate::vec_inline::add(base.min, d1),
                max: crate::vec_inline::add(base.max, d1),
            };
            swept = swept.union(shifted1);
        }
        swept.expanded(iso)
    }
}

/// Zero-allocation fast path matching [`collide_half_space`] for any
/// non-degenerate box (arbitrary orientation) against the infinite horizontal
/// ground plane `y = g_y`, writing up to 4 points into `out`.
#[cfg(not(target_arch = "wasm32"))]
fn collide_box_ground_into(
    b: &RigidBody,
    g_y: f64,
    margin: f64,
    out: &mut [ManifoldPoint; MAX_MANIFOLD_POINTS],
) -> Option<usize> {
    let Shape::Box { half_extents: h } = b.shape else {
        return None;
    };
    if h.x <= 1e-6 || h.y <= 1e-6 || h.z <= 1e-6 {
        return None;
    }
    let c0 = crate::vec_inline::quat_rotate(b.orientation, Vec3::X);
    let c1 = crate::vec_inline::quat_rotate(b.orientation, Vec3::Y);
    let c2 = crate::vec_inline::quat_rotate(b.orientation, Vec3::Z);
    let half_y = c0.y.abs() * h.x + c1.y.abs() * h.y + c2.y.abs() * h.z;
    let lowest = b.position.y - half_y;
    if lowest - g_y > margin {
        return Some(0);
    }
    let tolerance = crate::contacts::FEATURE_TOLERANCE.min(half_y);
    let max_y = (lowest + tolerance).min(g_y + margin);
    let mut count = 0usize;
    for sx in [-1.0, 1.0] {
        let vx = crate::vec_inline::scale(c0, sx * h.x);
        for sy in [-1.0, 1.0] {
            let vxy = crate::vec_inline::add(vx, crate::vec_inline::scale(c1, sy * h.y));
            for sz in [-1.0, 1.0] {
                let p = crate::vec_inline::add(
                    b.position,
                    crate::vec_inline::add(vxy, crate::vec_inline::scale(c2, sz * h.z)),
                );
                if p.y <= max_y {
                    if count >= MAX_MANIFOLD_POINTS {
                        return None;
                    }
                    let sep = p.y - g_y;
                    out[count] = ManifoldPoint {
                        point: Vec3::new(p.x, p.y - sep * 0.5, p.z),
                        separation: sep,
                    };
                    count += 1;
                }
            }
        }
    }
    Some(count)
}

fn surface(b: &RigidBody) -> SurfaceFriction<'static> {
    (b.material, b.friction, b.friction_kinetic, b.friction_scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Quat;

    /// Verifies that the zero-allocation `collide_box_ground_into` fast path
    /// produces the same contact points and separations as `collide_half_space`
    /// for flat, edge-down, corner-down, and above-margin boxes.
    #[test]
    fn collide_box_ground_into_matches_collide_half_space() {
        let cases = [
            (Quat::IDENTITY, Vec3::new(0.0, 0.1, 0.0)),
            (
                Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_4),
                Vec3::new(0.3, 0.14, -0.2),
            ),
            (
                Quat::from_axis_angle(Vec3::new(1.0, 0.5, -0.3).normalize().unwrap(), 0.9),
                Vec3::new(-0.5, 0.17, 0.4),
            ),
            (Quat::IDENTITY, Vec3::new(0.0, 1.0, 0.0)),
        ];
        for (ori, pos) in cases {
            let mut b = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), pos).unwrap();
            b.orientation = ori;
            let mut out = [ManifoldPoint {
                point: Vec3::ZERO,
                separation: 0.0,
            }; MAX_MANIFOLD_POINTS];
            let count = collide_box_ground_into(&b, 0.0, CONTACT_MARGIN, &mut out).unwrap();
            let ref_m = collide_half_space(Vec3::Y, 0.0, &b.core(), CONTACT_MARGIN);
            match ref_m {
                None => assert_eq!(count, 0),
                Some(m) => {
                    assert_eq!(count, m.points.len());
                    for (got, want) in out[..count].iter().zip(&m.points) {
                        assert!((got.point - want.point).length() < 1e-12);
                        assert!((got.separation - want.separation).abs() < 1e-12);
                    }
                }
            }
        }
    }

    /// Verifies that `swept_broadphase_bounds` encloses the start box, linear
    /// displacement, and force-accelerated endpoint without expanding sideways
    /// by the vertical travel distance.
    #[test]
    fn swept_broadphase_bounds_covers_displaced_accelerated_body() {
        let mut key = RigidBody::new_box(
            0.045,
            Vec3::new(0.03, 0.0015, 0.01),
            Vec3::new(0.0, 0.5, 0.0),
        )
        .unwrap()
        .with_ccd(true);
        key.linear_velocity = Vec3::new(0.0, -4.0, 0.0);
        key.force = Vec3::new(0.0, -0.045 * 9.81, 0.0);
        let dt = 1.0 / 60.0;
        let margin = CONTACT_MARGIN + sweep_margin(&key, dt);
        let swept = swept_broadphase_bounds(&key, Some(dt), margin);
        assert!(swept.min.y <= 0.5 - 4.0 * dt - 0.0015);
        assert!(swept.max.y >= 0.5 + 0.0015);
        assert!(swept.max.x < 0.03 + CONTACT_MARGIN);
    }
}
