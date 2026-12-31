//! Contact constraint construction and per-step preparation (lever arms,
//! effective masses, and warm-start cache matching) for [`crate::impulse`].

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::contacts::{tangent_basis, Manifold, ManifoldPoint, MAX_MANIFOLD_POINTS};
use crate::impulse::{relative_velocity, Constraint, PatchFriction, Point, SolverBody};
use crate::rigid::RigidBody;
use crate::solver::ContactCache;
use crate::vec_inline::{add, cross, dot, scale, sub};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn new_constraint(
    a: usize,
    b: usize,
    key: (u32, u32, u32),
    m: Manifold,
    friction: (f64, f64),
    restitution: f64,
) -> Constraint {
    new_constraint_from_slice(a, b, key, m.normal, &m.points, friction, restitution)
}

pub(crate) fn new_constraint_from_slice(
    a: usize,
    b: usize,
    key: (u32, u32, u32),
    normal: Vec3,
    raw_points: &[ManifoldPoint],
    (friction, friction_kinetic): (f64, f64),
    restitution: f64,
) -> Constraint {
    let (t1, t2) = tangent_basis(normal);
    #[cfg(not(target_arch = "wasm32"))]
    let (points, point_count) = {
        let mut points = [Point::ZERO; MAX_MANIFOLD_POINTS];
        let point_count = raw_points.len().min(MAX_MANIFOLD_POINTS);
        for (dst, p) in points.iter_mut().zip(raw_points.iter()).take(point_count) {
            *dst = Point {
                ra: p.point,
                rb: p.point,
                local_a: p.point,
                local_b: p.point,
                rb_x_n: Vec3::ZERO,
                dw_b: Vec3::ZERO,
                separation: p.separation,
                gap: p.separation,
                normal_mass: 0.0,
                lambda_n: 0.0,
                max_lambda_n: 0.0,
                approach: 0.0,
            };
        }
        (points, point_count)
    };
    #[cfg(target_arch = "wasm32")]
    let points = raw_points
        .iter()
        .map(|p| Point {
            ra: p.point,
            rb: p.point,
            local_a: p.point,
            local_b: p.point,
            separation: p.separation,
            gap: p.separation,
            normal_mass: 0.0,
            lambda_n: 0.0,
            max_lambda_n: 0.0,
            approach: 0.0,
        })
        .collect();
    Constraint {
        a,
        b,
        key,
        normal,
        t1,
        t2,
        friction,
        friction_kinetic,
        stuck: true,
        restitution,
        points,
        #[cfg(not(target_arch = "wasm32"))]
        point_count,
        patch: PatchFriction {
            ra: Vec3::ZERO,
            rb: Vec3::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            rb_x_t1: Vec3::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            rb_x_t2: Vec3::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            dw_b1: Vec3::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            dw_b2: Vec3::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            dw_twist_b: Vec3::ZERO,
            k: (0.0, 0.0, 0.0),
            inv_det: 0.0,
            lambda: (0.0, 0.0),
            twist_mass: 0.0,
            twist_radius: 0.0,
            lambda_twist: 0.0,
        },
    }
}

/// Lever arms, effective masses and remembered impulses for each point.
pub(crate) fn prepare(
    c: &mut Constraint,
    bodies: &[RigidBody],
    solver: &[SolverBody],
    cache: &ContactCache,
) {
    let n = bodies.len();
    let (ca, cb) = (c.a, c.b);
    let normal = c.normal;
    let (sa, sb) = (solver[ca], solver[cb]);
    let old = cache
        .entries
        .binary_search_by(|e| e.key.cmp(&c.key))
        .ok()
        .map(|i| &cache.entries[i]);
    let mut used = [false; MAX_MANIFOLD_POINTS];

    // The patch centre (average of the points), its lever arms and the
    // friction mass matrices there.
    let mut centre = Vec3::ZERO;
    for p in c.points() {
        centre = add(centre, p.ra);
    }
    let inv_count = 1.0 / c.points().len().max(1) as f64;
    centre = scale(centre, inv_count);
    let mut spread = 0.0;
    for p in c.points() {
        let d = sub(p.ra, centre);
        let proj = sub(d, scale(normal, dot(d, normal)));
        spread += sqrt(dot(proj, proj));
    }
    spread *= inv_count;
    let fa = if ca < n {
        sub(centre, bodies[ca].position)
    } else {
        Vec3::ZERO
    };
    let fb = sub(centre, bodies[cb].position);
    let (ra1, ra2) = (cross(fa, c.t1), cross(fa, c.t2));
    let (rb1, rb2) = (cross(fb, c.t1), cross(fb, c.t2));
    let dw_b1 = sb.inv_inertia(rb1);
    let dw_b2 = sb.inv_inertia(rb2);
    let dw_twist_b = sb.inv_inertia(normal);
    let m = sa.inv_mass + sb.inv_mass;
    let k11 = m + dot(ra1, sa.inv_inertia(ra1)) + dot(rb1, dw_b1);
    let k22 = m + dot(ra2, sa.inv_inertia(ra2)) + dot(rb2, dw_b2);
    let k12 = dot(ra1, sa.inv_inertia(ra2)) + dot(rb1, dw_b2);
    let kt = dot(normal, sa.inv_inertia(normal)) + dot(normal, dw_twist_b);
    let det = k11 * k22 - k12 * k12;
    let inv_det = if det > 1e-300 { 1.0 / det } else { 0.0 };
    c.patch = PatchFriction {
        ra: fa,
        rb: fb,
        #[cfg(not(target_arch = "wasm32"))]
        rb_x_t1: rb1,
        #[cfg(not(target_arch = "wasm32"))]
        rb_x_t2: rb2,
        #[cfg(not(target_arch = "wasm32"))]
        dw_b1,
        #[cfg(not(target_arch = "wasm32"))]
        dw_b2,
        #[cfg(not(target_arch = "wasm32"))]
        dw_twist_b,
        k: (k11, k12, k22),
        inv_det,
        lambda: (0.0, 0.0),
        twist_mass: if kt > 0.0 { 1.0 / kt } else { 0.0 },
        // Uniform pressure on a disc of radius R resists twisting with
        // an arm of 2R/3; the corners' average spread stands in for R.
        twist_radius: spread * (2.0 / 3.0),
        lambda_twist: 0.0,
    };
    if let Some(o) = old {
        c.patch.lambda = (dot(o.friction, c.t1), dot(o.friction, c.t2));
        c.patch.lambda_twist = o.twist;
        c.stuck = o.stuck;
    }

    for p in c.points_mut() {
        let world = p.ra;
        p.ra = if ca < n {
            sub(world, bodies[ca].position)
        } else {
            Vec3::ZERO
        };
        p.rb = sub(world, bodies[cb].position);
        p.local_a = if ca < n {
            bodies[ca].to_local(world)
        } else {
            world
        };
        p.local_b = bodies[cb].to_local(world);

        let ran = cross(p.ra, normal);
        let rbn = cross(p.rb, normal);
        let dw_b = sb.inv_inertia(rbn);
        #[cfg(not(target_arch = "wasm32"))]
        {
            p.rb_x_n = rbn;
            p.dw_b = dw_b;
        }
        let k_n = sa.inv_mass + sb.inv_mass + dot(ran, sa.inv_inertia(ran)) + dot(rbn, dw_b);
        p.normal_mass = if k_n > 0.0 { 1.0 / k_n } else { 0.0 };

        p.approach = dot(relative_velocity(&sa, &sb, p.ra, p.rb), normal);

        if let Some(o) = old {
            let mut best: Option<(usize, f64)> = None;
            for (idx, (lp, _)) in o.points.iter().enumerate().take(MAX_MANIFOLD_POINTS) {
                if used[idx] {
                    continue;
                }
                let diff = sub(*lp, p.local_b);
                let d2 = dot(diff, diff);
                if d2 < 0.02 * 0.02 && best.map_or(true, |(_, bd)| d2 < bd) {
                    best = Some((idx, d2));
                }
            }
            if let Some((idx, _)) = best {
                used[idx] = true;
                p.lambda_n = o.points[idx].1;
            }
        }
    }
}
