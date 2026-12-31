//! Surface contact resolution between a [`crate::SoftBody`] and analytical
//! colliders, world ground, static triangle meshes, and rigid bodies.

use simbiguity_math::vec::Vec3;

use crate::cloth_collider::Collider;
use crate::constraints::Ground;
use crate::rigid::{RigidBody, Shape};
use crate::solver::StaticBody;
use crate::vec_inline::{add, dot, scale, sub};

/// Resolves contacts of `surface_vertices` against analytical `colliders`,
/// `ground`, static triangle meshes `statics`, and dynamic/kinematic `bodies`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_softbody_contacts(
    positions: &mut [Vec3],
    prev: &[Vec3],
    inv_mass: &[f64],
    surface_vertices: &[usize],
    colliders: &[Collider],
    friction: f64,
    thickness: f64,
    ground: Option<&Ground>,
    statics: &[StaticBody],
    bodies: &mut [RigidBody],
    h: f64,
) {
    if colliders.is_empty() && ground.is_none() && statics.is_empty() && bodies.is_empty() {
        return;
    }
    let mu_f = friction.clamp(0.0, 1.0);

    // Fast path when only analytical colliders (e.g. floor planes) are present.
    if ground.is_none() && statics.is_empty() && bodies.is_empty() {
        for &i in surface_vertices {
            if inv_mass[i] <= 0.0 {
                continue;
            }
            resolve_analytical_colliders(&mut positions[i], prev[i], colliders, mu_f, thickness);
        }
        return;
    }

    let inv_h = 1.0 / h;
    let ground_plane = ground.map(|g| (g.y, (mu_f * g.friction.clamp(0.0, 1.0)).clamp(0.0, 1.0)));

    for &i in surface_vertices {
        let w_v = inv_mass[i];
        if w_v <= 0.0 {
            continue;
        }

        // Analytical colliders attached directly to this soft body.
        resolve_analytical_colliders(&mut positions[i], prev[i], colliders, mu_f, thickness);

        // World ground plane.
        if let Some((gy, f)) = ground_plane {
            let d = positions[i].y - gy;
            if d < thickness {
                positions[i] = add(positions[i], scale(Vec3::Y, thickness - d));
                apply_static_friction(&mut positions[i], prev[i], Vec3::Y, f);
            }
        }

        // Static triangle mesh colliders.
        for st in statics {
            if let Some(c) = st.collider.closest_point(positions[i], thickness * 4.0) {
                let n = c.face_normal;
                let signed = (positions[i] - c.point).dot(n);
                let prev_signed = (prev[i] - c.point).dot(n);
                if prev_signed >= -thickness && signed < thickness {
                    positions[i] += n * (thickness - signed);
                    let f = (mu_f * st.friction.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    apply_static_friction(&mut positions[i], prev[i], n, f);
                }
            }
        }

        // Rigid bodies (kinematic or dynamic).
        for body in bodies.iter_mut() {
            resolve_rigid_body_contact(
                &mut positions[i],
                prev[i],
                w_v,
                mu_f,
                thickness,
                body,
                h,
                inv_h,
            );
        }
    }
}

/// Resolves one surface vertex against a kinematic or dynamic [`RigidBody`],
/// transferring position correction, velocity impulse, and tangential friction.
#[inline]
#[allow(clippy::too_many_arguments)]
fn resolve_rigid_body_contact(
    pos: &mut Vec3,
    prev: Vec3,
    w_v: f64,
    mu_f: f64,
    thickness: f64,
    body: &mut RigidBody,
    h: f64,
    inv_h: f64,
) {
    let Some((d, n)) = rigid_body_distance(body, *pos) else {
        return;
    };
    if d >= thickness {
        return;
    }
    let pen = thickness - d;
    let f = (mu_f * body.friction.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    if body.kinematic || body.inv_mass <= 0.0 {
        *pos += n * pen;
        let r = *pos - body.position;
        let v_body = body.linear_velocity + body.angular_velocity.cross(r);
        let moved = (*pos - prev) - v_body * h;
        let slide = moved - n * moved.dot(n);
        *pos -= slide * f;
    } else {
        let w_b = body.inv_mass;
        let w_sum = w_v + w_b;
        let corr_v = pen * (w_v / w_sum);
        let corr_b = pen * (w_b / w_sum);
        *pos += n * corr_v;
        body.position -= n * corr_b;
        let r = *pos - body.position;
        let v_v = (*pos - prev) * inv_h;
        let v_b = body.linear_velocity + body.angular_velocity.cross(r);
        let vn = (v_v - v_b).dot(n);
        if vn < 0.0 {
            let impulse_mag = -vn / w_sum;
            let impulse = -n * impulse_mag;
            body.linear_velocity += impulse * w_b;
            let tau = r.cross(impulse);
            let inv_i_local = body.inv_inertia_body;
            let tau_local = body.orientation.conjugate().rotate(tau);
            let dw_local = Vec3::new(
                tau_local.x * inv_i_local.x,
                tau_local.y * inv_i_local.y,
                tau_local.z * inv_i_local.z,
            );
            body.angular_velocity += body.orientation.rotate(dw_local);
        }
        body.sleeping = false;
        body.still_time = 0.0;
        let v_body = body.linear_velocity + body.angular_velocity.cross(r);
        let moved = (*pos - prev) - v_body * h;
        let slide = moved - n * moved.dot(n);
        *pos -= slide * f;
    }
}

/// Signed distance and outward unit normal from a [`RigidBody`] to world point `p`,
/// reusing [`Collider::distance`].
pub(crate) fn rigid_body_distance(body: &RigidBody, p: Vec3) -> Option<(f64, Vec3)> {
    let local_p = body.orientation.conjugate().rotate(p - body.position);
    let col = match &body.shape {
        Shape::Sphere { r } => Collider::Sphere {
            center: Vec3::ZERO,
            radius: *r,
        },
        Shape::Box { half_extents } => Collider::Box {
            center: Vec3::ZERO,
            half: *half_extents,
        },
        Shape::Capsule { half_height, r } => Collider::Capsule {
            a: Vec3::new(0.0, -*half_height, 0.0),
            b: Vec3::new(0.0, *half_height, 0.0),
            radius: *r,
        },
        Shape::Hull { .. } => Collider::Box {
            center: Vec3::ZERO,
            half: body.shape.half_extents(),
        },
    };
    let (d, local_n) = col.distance(local_p);
    Some((d, body.orientation.rotate(local_n)))
}

/// Projects one surface vertex out of all analytical `colliders`, using an
/// inline dot-product fast path for `Collider::Plane`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn resolve_analytical_colliders(
    pos: &mut Vec3,
    prev: Vec3,
    colliders: &[Collider],
    mu_f: f64,
    thickness: f64,
) {
    for col in colliders {
        let (d, n) = match *col {
            Collider::Plane { normal, offset } => (dot(normal, *pos) - offset, normal),
            _ => col.distance(*pos),
        };
        if d < thickness {
            *pos = add(*pos, scale(n, thickness - d));
            apply_static_friction(pos, prev, n, mu_f);
        }
    }
}

#[inline(always)]
pub(crate) fn apply_static_friction(pos: &mut Vec3, prev: Vec3, normal: Vec3, friction: f64) {
    let moved = sub(*pos, prev);
    let slide = sub(moved, scale(normal, dot(moved, normal)));
    *pos = sub(*pos, scale(slide, friction));
}
