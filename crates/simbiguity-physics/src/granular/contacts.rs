//! Contact projection helpers for granular particles: Coulomb wall friction,
//! shock-propagation weighting, analytic container collisions, and BVH-accelerated
//! two-way rigid-body coupling.

use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_math::float::sqrt;
use simbiguity_math::vec::Vec3;

use crate::cloth_collider::Collider;
use crate::granular::GrainContainer;
use crate::rigid::{RigidBody, Shape};
use crate::surface::{pair_friction, SurfaceFriction};

/// Deterministic unit separation vector when two grain centres coincide.
#[inline]
pub(crate) fn deterministic_fallback_normal(a: u32, b: u32) -> Vec3 {
    let h = a.wrapping_mul(2_654_435_761) ^ b.wrapping_mul(2_246_822_519);
    let x = ((h & 0xff) as f64) / 255.0 - 0.5;
    let z = (((h >> 8) & 0xff) as f64) / 255.0 - 0.5;
    Vec3::new(x, 1.0, z).normalize().unwrap_or(Vec3::Y)
}

/// Shock-propagation weighting (Macklin et al. 2014 §6.2): in a vertical
/// contact, the lower grain carries slightly higher effective mass so tall
/// Shock-propagation weighting (Macklin et al. 2014 §6.2): in a vertical
/// resting contact, the lower grain carries higher effective mass so tall piles
/// stay incompressible without dozens of iterations. Fast-falling grains (such
/// as inside a silo free-fall arch) keep symmetric mass ratios so downward
/// momentum transfers cleanly.
#[inline]
pub(crate) fn shock_weights(
    ya: f64,
    yb: f64,
    wa: f64,
    wb: f64,
    ny: f64,
    va_y: f64,
    vb_y: f64,
) -> (f64, f64) {
    let vert = ny.abs();
    if vert < 0.25 || wa <= 0.0 || wb <= 0.0 {
        return (wa, wb);
    }
    let lower_speed = if ya > yb { vb_y.abs() } else { va_y.abs() };
    // Fade shock propagation smoothly to zero when the lower grain is actively moving.
    let rest_factor = (1.0 - lower_speed / 0.04).clamp(0.0, 1.0);
    let scale = 1.0 - 0.80 * vert * rest_factor;
    if ya > yb {
        (wa, wb * scale)
    } else if yb > ya {
        (wa * scale, wb)
    } else {
        (wa, wb)
    }
}

/// Exact 3D vector iteration-invariant position-based Coulomb static/kinetic
/// friction against a stationary boundary, accumulating normal separation
/// `wall_dn` and tangential friction impulse vector `wall_t` across iterations.
/// `overburden_n` supplies the top-down supported overburden normal load (or
/// Janssen lateral wall load `K·σ_zz` for vertical walls) in displacement units.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_coulomb_wall_friction_acc(
    pos: &mut Vec3,
    prev: Vec3,
    n: Vec3,
    pen: f64,
    overburden_n: f64,
    coh_shift: f64,
    mu_s: f64,
    mu_k: f64,
    wall_dn: &mut f64,
    wall_t: &mut Vec3,
) {
    *wall_dn += pen;
    let d_n_total = wall_dn.max(overburden_n) + coh_shift;
    let dx = *pos - prev;
    let dx_t = dx - n * dx.dot(n);
    let t_prev = *wall_t - n * wall_t.dot(n);
    let t_trial = t_prev + dx_t;
    let len_trial = t_trial.length();
    let t_new = if len_trial <= mu_s * d_n_total {
        t_trial
    } else if len_trial > 1e-15 {
        t_trial * ((mu_k * d_n_total) / len_trial)
    } else {
        Vec3::ZERO
    };
    let df = t_new - t_prev;
    *wall_t = t_new;
    *pos -= df;
}

/// Position-based Coulomb static/kinetic friction against a stationary surface
/// with outward unit normal `n` and normal separation `d_n` (single-pass).
#[inline]
pub(crate) fn apply_coulomb_wall_friction(
    pos: &mut Vec3,
    prev: Vec3,
    n: Vec3,
    d_n: f64,
    mu_s: f64,
    mu_k: f64,
) {
    let dx = *pos - prev;
    let dx_t = dx - n * dx.dot(n);
    let len_t = dx_t.length();
    if len_t <= 1e-15 {
        return;
    }
    let scale = if len_t <= mu_s * d_n {
        1.0
    } else {
        (mu_k * d_n / len_t).min(1.0)
    };
    *pos -= dx_t * scale;
}

/// Returns whether grain at `pos` with radius `r` is resting near a horizontal
/// container floor (`on_floor`) and/or pressed against a vertical container wall
/// (`wall_mu_k`, the effective `K_janssen * mu_wall` shedding ratio).
pub(crate) fn container_support_flags(
    pos: Vec3,
    r: f64,
    container: &GrainContainer,
    grain_sf: SurfaceFriction<'_>,
    k_janssen: f64,
) -> (bool, f64) {
    let margin = r * 0.35;
    match *container {
        GrainContainer::Floor { y, .. } => (pos.y <= y + r + margin, 0.0),
        GrainContainer::Box {
            min, max, friction, ..
        } => {
            let on_floor = pos.y <= min.y + r + margin;
            let on_wall = pos.x <= min.x + r + margin
                || pos.x >= max.x - r - margin
                || pos.z <= min.z + r + margin
                || pos.z >= max.z - r - margin;
            let wall_shed = if on_wall {
                let (mu_s, _) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
                k_janssen * mu_s
            } else {
                0.0
            };
            (on_floor, wall_shed)
        }
        GrainContainer::Silo {
            center_x,
            center_z,
            radius,
            y_min,
            orifice_radius,
            lip_thickness,
            friction,
            ..
        } => {
            let dx = pos.x - center_x;
            let dz = pos.z - center_z;
            let dist_xz = sqrt(dx * dx + dz * dz);
            let on_floor = pos.y <= y_min + r + margin
                && pos.y >= y_min - lip_thickness
                && (orifice_radius <= 0.0 || dist_xz >= orifice_radius);
            let on_wall = pos.y >= y_min - lip_thickness && dist_xz >= radius - r - margin;
            let wall_shed = if on_wall {
                let (mu_s, _) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
                k_janssen * mu_s
            } else {
                0.0
            };
            (on_floor, wall_shed)
        }
        GrainContainer::Hourglass {
            center_x,
            center_z,
            neck_y,
            neck_radius,
            bulb_radius,
            half_height,
            cone_height,
            friction,
        } => {
            let y_bot = neck_y - half_height;
            let on_floor = pos.y <= y_bot + r + margin;
            let abs_dy = (pos.y - neck_y).abs();
            let ch = cone_height.max(1e-6);
            let wall_r = if abs_dy >= ch {
                bulb_radius
            } else {
                neck_radius + (bulb_radius - neck_radius) * (abs_dy / ch)
            };
            let dx = pos.x - center_x;
            let dz = pos.z - center_z;
            let dist_xz = sqrt(dx * dx + dz * dz);
            let on_wall = dist_xz >= wall_r - r - margin;
            let wall_shed = if on_wall {
                let (mu_s, _) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
                k_janssen * mu_s
            } else {
                0.0
            };
            (on_floor, wall_shed)
        }
        GrainContainer::Funnel { .. } => (false, 0.0),
    }
}

/// Projects one grain against an analytic [`GrainContainer`], applying
/// iteration-invariant Coulomb wall friction via [`pair_friction`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn project_grain_container(
    pos: &mut Vec3,
    prev: Vec3,
    r: f64,
    container: &GrainContainer,
    grain_sf: SurfaceFriction<'_>,
    overburden_load: f64,
    k_janssen: f64,
    coh_shift: f64,
    wall_dn: &mut f64,
    wall_t: &mut Vec3,
) {
    let wall_overburden = k_janssen * overburden_load;
    match *container {
        GrainContainer::Floor { y, friction } => {
            let floor_y = y + r;
            if pos.y <= floor_y + 1e-7 {
                let pen = (floor_y - pos.y).max(0.0);
                if pos.y < floor_y {
                    pos.y = floor_y;
                }
                if pen > 0.0 || *wall_dn > 0.0 {
                    let (mu_s, mu_k) =
                        pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
                    apply_coulomb_wall_friction_acc(
                        pos,
                        prev,
                        Vec3::Y,
                        pen,
                        overburden_load,
                        coh_shift,
                        mu_s,
                        mu_k,
                        wall_dn,
                        wall_t,
                    );
                }
            }
        }
        GrainContainer::Box {
            min,
            max,
            friction,
            open_top,
        } => {
            let (mu_s, mu_k) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
            if pos.x < min.x + r {
                let pen = (min.x + r) - pos.x;
                pos.x = min.x + r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    Vec3::X,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            } else if pos.x > max.x - r {
                let pen = pos.x - (max.x - r);
                pos.x = max.x - r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    -Vec3::X,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }
            if pos.z < min.z + r {
                let pen = (min.z + r) - pos.z;
                pos.z = min.z + r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    Vec3::Z,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            } else if pos.z > max.z - r {
                let pen = pos.z - (max.z - r);
                pos.z = max.z - r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    -Vec3::Z,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }
            if pos.y <= min.y + r + 1e-7 {
                let pen = (min.y + r - pos.y).max(0.0);
                if pos.y < min.y + r {
                    pos.y = min.y + r;
                }
                if pen > 0.0 || *wall_dn > 0.0 {
                    apply_coulomb_wall_friction_acc(
                        pos,
                        prev,
                        Vec3::Y,
                        pen,
                        overburden_load,
                        coh_shift,
                        mu_s,
                        mu_k,
                        wall_dn,
                        wall_t,
                    );
                }
            } else if !open_top && pos.y > max.y - r {
                let pen = pos.y - (max.y - r);
                pos.y = max.y - r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    -Vec3::Y,
                    pen,
                    0.0,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }
        }
        GrainContainer::Silo {
            center_x,
            center_z,
            radius,
            y_min,
            y_max,
            orifice_radius,
            lip_thickness,
            friction,
            open_top,
        } => {
            let (mu_s, mu_k) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
            let dx = pos.x - center_x;
            let dz = pos.z - center_z;
            let dist_xz = sqrt(dx * dx + dz * dz);

            // Cylindrical silo wall above the orifice bottom plate.
            if pos.y >= y_min - lip_thickness {
                let max_r = (radius - r).max(0.0);
                if dist_xz > max_r && dist_xz > 1e-12 {
                    let pen = dist_xz - max_r;
                    let nx = -dx / dist_xz;
                    let nz = -dz / dist_xz;
                    pos.x = center_x + dx * (max_r / dist_xz);
                    pos.z = center_z + dz * (max_r / dist_xz);
                    // Janssen vertical wall support is already integrated across the
                    // cross-section in prediction, so apply only direct contact pen here
                    // to avoid double-counting wall drag and hanging the upper column.
                    apply_coulomb_wall_friction_acc(
                        pos,
                        prev,
                        Vec3::new(nx, 0.0, nz),
                        pen,
                        0.0,
                        coh_shift,
                        mu_s,
                        mu_k,
                        wall_dn,
                        wall_t,
                    );
                }
                if !open_top && pos.y > y_max - r {
                    let pen = pos.y - (y_max - r);
                    pos.y = y_max - r;
                    apply_coulomb_wall_friction_acc(
                        pos,
                        prev,
                        -Vec3::Y,
                        pen,
                        0.0,
                        coh_shift,
                        mu_s,
                        mu_k,
                        wall_dn,
                        wall_t,
                    );
                }
            }

            // Flat bottom plate with sharp circular orifice of radius `orifice_radius`.
            if pos.y < y_min + r && pos.y > y_min - lip_thickness - r {
                let dx2 = pos.x - center_x;
                let dz2 = pos.z - center_z;
                let d2 = sqrt(dx2 * dx2 + dz2 * dz2);
                if orifice_radius <= 0.0 || d2 >= orifice_radius {
                    if prev.y >= y_min - 0.25 * lip_thickness {
                        let pen = (y_min + r) - pos.y;
                        if pen > 0.0 {
                            pos.y = y_min + r;
                            apply_coulomb_wall_friction_acc(
                                pos,
                                prev,
                                Vec3::Y,
                                pen,
                                overburden_load,
                                coh_shift,
                                mu_s,
                                mu_k,
                                wall_dn,
                                wall_t,
                            );
                        }
                    }
                } else if d2 > (orifice_radius - r).max(0.0) && d2 > 1e-12 {
                    let rim_y = simbiguity_math::clamp_f64(pos.y, y_min - lip_thickness, y_min);
                    let rx = dx2 / d2;
                    let rz = dz2 / d2;
                    let rim_pt = Vec3::new(
                        center_x + rx * orifice_radius,
                        rim_y,
                        center_z + rz * orifice_radius,
                    );
                    let diff = *pos - rim_pt;
                    let dist = diff.length();
                    if dist < r && dist > 1e-12 {
                        let pen = r - dist;
                        let n = diff * (1.0 / dist);
                        *pos += n * pen;
                        apply_coulomb_wall_friction_acc(
                            pos, prev, n, pen, 0.0, coh_shift, mu_s, mu_k, wall_dn, wall_t,
                        );
                    }
                }
            }
        }
        GrainContainer::Hourglass {
            center_x,
            center_z,
            neck_y,
            neck_radius,
            bulb_radius,
            half_height,
            cone_height,
            friction,
        } => {
            let (mu_s, mu_k) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
            let y_bot = neck_y - half_height;
            let y_top = neck_y + half_height;

            if pos.y <= y_bot + r + 1e-7 {
                let pen = (y_bot + r - pos.y).max(0.0);
                if pos.y < y_bot + r {
                    pos.y = y_bot + r;
                }
                if pen > 0.0 || *wall_dn > 0.0 {
                    apply_coulomb_wall_friction_acc(
                        pos,
                        prev,
                        Vec3::Y,
                        pen,
                        overburden_load,
                        coh_shift,
                        mu_s,
                        mu_k,
                        wall_dn,
                        wall_t,
                    );
                }
            } else if pos.y > y_top - r {
                let pen = pos.y - (y_top - r);
                pos.y = y_top - r;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    -Vec3::Y,
                    pen,
                    0.0,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }

            let dy = pos.y - neck_y;
            let abs_dy = dy.abs();
            let ch = cone_height.max(1e-6);
            let wall_r = if abs_dy >= ch {
                bulb_radius
            } else {
                let t = abs_dy / ch;
                neck_radius + (bulb_radius - neck_radius) * t
            };

            let dx = pos.x - center_x;
            let dz = pos.z - center_z;
            let dist_xz = sqrt(dx * dx + dz * dz);
            let slope = if abs_dy < ch {
                (bulb_radius - neck_radius) / ch
            } else {
                0.0
            };
            let inv_cos = sqrt(1.0 + slope * slope);
            let max_r = (wall_r - r * inv_cos).max(0.0);
            if dist_xz > max_r && dist_xz > 1e-12 {
                let radial_pen = dist_xz - max_r;
                let rx = dx / dist_xz;
                let rz = dz / dist_xz;
                let ny = if abs_dy < ch {
                    if dy >= 0.0 {
                        slope
                    } else {
                        -slope
                    }
                } else {
                    0.0
                };
                let n_raw = Vec3::new(-rx, ny, -rz);
                let n_len = n_raw.length().max(1e-12);
                let n = n_raw * (1.0 / n_len);
                let pen = radial_pen / inv_cos;
                *pos += n * pen;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    n,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }
        }
        GrainContainer::Funnel {
            center_x,
            center_z,
            top_y,
            bottom_y,
            top_radius,
            bottom_radius,
            friction,
        } => {
            if pos.y > top_y + r || pos.y < bottom_y - r {
                return;
            }
            let (mu_s, mu_k) = pair_friction(grain_sf, (None, friction, friction * 0.75, 1.0));
            let h_tot = (top_y - bottom_y).max(1e-6);
            let t = ((pos.y - bottom_y) / h_tot).clamp(0.0, 1.0);
            let wall_r = bottom_radius + (top_radius - bottom_radius) * t;
            let slope = (top_radius - bottom_radius) / h_tot;
            let inv_cos = sqrt(1.0 + slope * slope);
            let max_r = (wall_r - r * inv_cos).max(0.0);

            let dx = pos.x - center_x;
            let dz = pos.z - center_z;
            let dist_xz = sqrt(dx * dx + dz * dz);
            if dist_xz > max_r && dist_xz > 1e-12 {
                let radial_pen = dist_xz - max_r;
                let rx = dx / dist_xz;
                let rz = dz / dist_xz;
                let n_raw = Vec3::new(-rx, slope, -rz);
                let n = n_raw * (1.0 / n_raw.length().max(1e-12));
                let pen = radial_pen / inv_cos;
                *pos += n * pen;
                apply_coulomb_wall_friction_acc(
                    pos,
                    prev,
                    n,
                    pen,
                    wall_overburden,
                    coh_shift,
                    mu_s,
                    mu_k,
                    wall_dn,
                    wall_t,
                );
            }
        }
    }
}

/// Signed distance and outward unit normal from a [`RigidBody`] to world point `p`.
pub(crate) fn rigid_body_sdf(body: &RigidBody, p: Vec3) -> Option<(f64, Vec3)> {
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

/// Resolves two-way grain ↔ rigid-body contacts using a BVH over `bodies`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn couple_rigid_bodies(
    positions: &mut [Vec3],
    prev_positions: &[Vec3],
    radii: &[f64],
    inv_masses: &[f64],
    bodies: &mut [RigidBody],
    body_boxes: &mut [Aabb],
    body_bvh: &mut Bvh,
    grain_sf: SurfaceFriction<'_>,
    coh_shear_shift: f64,
    max_r: f64,
    h: f64,
    inv_h: f64,
) {
    if bodies.is_empty() {
        return;
    }
    let bvh_bounds = body_bvh.bounds();
    for i in 0..positions.len() {
        let w_g = inv_masses[i];
        if w_g <= 0.0 {
            continue;
        }
        let p = positions[i];
        let r = radii[i];
        let ext = Vec3::new(r, r, r);
        let grain_box = Aabb {
            min: p - ext,
            max: p + ext,
        };
        if !bvh_bounds.overlaps(&grain_box) {
            continue;
        }
        let hits = body_bvh.overlapping(&grain_box, body_boxes);
        for b_idx in hits {
            let body = &mut bodies[b_idx];
            let Some((d, n_vec)) = rigid_body_sdf(body, positions[i]) else {
                continue;
            };
            if d >= r {
                continue;
            }
            let pen = r - d;
            let (mu_s, mu_k) = pair_friction(
                grain_sf,
                (
                    body.material,
                    body.friction,
                    body.friction_kinetic,
                    body.friction_scale,
                ),
            );
            let prev_p = prev_positions[i];
            if body.kinematic || body.inv_mass <= 0.0 {
                positions[i] += n_vec * pen;
                let rel = positions[i] - body.position;
                let v_body = body.linear_velocity + body.angular_velocity.cross(rel);
                let prev_rel = prev_p + v_body * h;
                apply_coulomb_wall_friction(
                    &mut positions[i],
                    prev_rel,
                    n_vec,
                    pen + coh_shear_shift,
                    mu_s,
                    mu_k,
                );
            } else {
                let w_b = body.inv_mass;
                let w_sum = w_g + w_b;
                let corr_g = pen * (w_g / w_sum);
                let corr_b = pen * (w_b / w_sum);
                positions[i] += n_vec * corr_g;
                body.position -= n_vec * corr_b;

                let rel = positions[i] - body.position;
                let v_g = (positions[i] - prev_p) * inv_h;
                let v_b = body.linear_velocity + body.angular_velocity.cross(rel);
                let v_rel = v_g - v_b;
                let vn = v_rel.dot(n_vec);
                if vn < 0.0 {
                    let jn = -vn / w_sum;
                    let impulse_n = -n_vec * jn;
                    let vt = v_rel - n_vec * vn;
                    let vt_len = vt.length();
                    let impulse_t = if vt_len > 1e-12 {
                        let jt = (vt_len / w_sum).min(mu_k * jn);
                        -vt * (jt / vt_len)
                    } else {
                        Vec3::ZERO
                    };
                    let total_imp = impulse_n + impulse_t;
                    body.linear_velocity += total_imp * w_b;
                    let tau = rel.cross(total_imp);
                    let tau_local = body.orientation.conjugate().rotate(tau);
                    let inv_i = body.inv_inertia_body;
                    let dw_local = Vec3::new(
                        tau_local.x * inv_i.x,
                        tau_local.y * inv_i.y,
                        tau_local.z * inv_i.z,
                    );
                    body.angular_velocity += body.orientation.rotate(dw_local);
                    body.sleeping = false;
                    body.still_time = 0.0;
                }
                let v_body = body.linear_velocity + body.angular_velocity.cross(rel);
                let prev_rel = prev_p + v_body * h;
                apply_coulomb_wall_friction(
                    &mut positions[i],
                    prev_rel,
                    n_vec,
                    pen + coh_shear_shift,
                    mu_s,
                    mu_k,
                );
            }
        }
    }
    for (b_idx, b) in bodies.iter().enumerate() {
        let he = b.shape.half_extents();
        let rad = he.length() + max_r * 2.0;
        let ext = Vec3::new(rad, rad, rad);
        body_boxes[b_idx] = Aabb {
            min: b.position - ext,
            max: b.position + ext,
        };
    }
    *body_bvh = Bvh::build(body_boxes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shock weights reduce the lower grain's inverse mass in vertical stacks
    /// and leave horizontal or pinned contacts unchanged.
    #[test]
    fn shock_weights_stiffen_lower_grain_in_vertical_contacts() {
        let (wa, wb) = shock_weights(0.2, 0.1, 1.0, 1.0, 0.9, 0.0, 0.0);
        assert_eq!(wa, 1.0);
        assert!(wb < 1.0 && wb > 0.05);
        assert_eq!(shock_weights(0.2, 0.1, 1.0, 1.0, 0.1, 0.0, 0.0), (1.0, 1.0));
        assert_eq!(shock_weights(0.2, 0.1, 0.0, 1.0, 1.0, 0.0, 0.0), (0.0, 1.0));
        // Fast-falling lower grain restores equal mass weights.
        assert_eq!(
            shock_weights(0.2, 0.1, 1.0, 1.0, 0.9, -0.2, -0.2),
            (1.0, 1.0)
        );
    }

    /// Coulomb wall friction sticks when tangential slip <= μ_s·d_n and slides
    /// with kinetic limit μ_k·d_n when above static threshold.
    #[test]
    fn coulomb_wall_friction_sticks_and_slides() {
        let prev = Vec3::new(0.0, 0.01, 0.0);
        // Below static threshold: tangential motion is fully arrested.
        let mut p_stick = Vec3::new(0.005, 0.01, 0.0);
        apply_coulomb_wall_friction(&mut p_stick, prev, Vec3::Y, 0.01, 0.67, 0.55);
        assert!(p_stick.x.abs() < 1e-12);

        // Above static threshold: tangential slip reduced by μ_k * d_n.
        let mut p_slide = Vec3::new(0.020, 0.01, 0.0);
        apply_coulomb_wall_friction(&mut p_slide, prev, Vec3::Y, 0.01, 0.67, 0.55);
        assert!((p_slide.x - (0.020 - 0.0055)).abs() < 1e-12);
    }

    /// Floor, box, silo, hourglass, and funnel projections keep grains inside
    /// their boundaries while allowing silo discharge through the orifice.
    #[test]
    fn container_projections_enforce_walls_and_openings() {
        let sf: SurfaceFriction<'_> = (Some("dry-sand"), 0.67, 0.55, 1.0);
        let mut p = Vec3::new(0.0, -0.02, 0.0);
        let (mut wdn, mut wt) = (0.0, Vec3::ZERO);
        project_grain_container(
            &mut p,
            Vec3::new(0.0, 0.02, 0.0),
            0.01,
            &GrainContainer::Floor {
                y: 0.0,
                friction: 0.6,
            },
            sf,
            0.0,
            0.44,
            0.0,
            &mut wdn,
            &mut wt,
        );
        assert!((p.y - 0.01).abs() < 1e-12);

        // Grain centred over silo orifice passes freely downward.
        let silo = GrainContainer::Silo {
            center_x: 0.0,
            center_z: 0.0,
            radius: 0.02,
            y_min: 0.0,
            y_max: 0.1,
            orifice_radius: 0.005,
            lip_thickness: 0.002,
            friction: 0.5,
            open_top: true,
        };
        let mut p_center = Vec3::new(0.0, -0.001, 0.0);
        let (mut wdn2, mut wt2) = (0.0, Vec3::ZERO);
        project_grain_container(
            &mut p_center,
            Vec3::new(0.0, 0.001, 0.0),
            0.0005,
            &silo,
            sf,
            0.0,
            0.44,
            0.0,
            &mut wdn2,
            &mut wt2,
        );
        assert!(p_center.y < 0.0, "centre grain should pass orifice");

        // Grain over solid plate is supported at y_min + r.
        let mut p_plate = Vec3::new(0.01, -0.001, 0.0);
        let (mut wdn3, mut wt3) = (0.0, Vec3::ZERO);
        project_grain_container(
            &mut p_plate,
            Vec3::new(0.01, 0.002, 0.0),
            0.0005,
            &silo,
            sf,
            0.0,
            0.44,
            0.0,
            &mut wdn3,
            &mut wt3,
        );
        assert!((p_plate.y - 0.0005).abs() < 1e-12);
    }

    /// Rigid body SDF reports exact distance and outward normal for spheres and boxes.
    #[test]
    fn rigid_body_sdf_matches_sphere_and_box_geometry() {
        let sphere = RigidBody::new_sphere(1.0, 0.1, Vec3::ZERO).unwrap();
        let (d, n) = rigid_body_sdf(&sphere, Vec3::new(0.0, 0.15, 0.0)).unwrap();
        assert!((d - 0.05).abs() < 1e-12);
        assert!((n - Vec3::Y).length() < 1e-12);

        let bx = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).unwrap();
        let (db, nb) = rigid_body_sdf(&bx, Vec3::new(0.13, 0.0, 0.0)).unwrap();
        assert!((db - 0.03).abs() < 1e-12);
        assert!((nb - Vec3::X).length() < 1e-12);
    }

    /// Deterministic fallback normal returns a repeatable upward-pointing unit
    /// vector that varies across distinct coincident grain index pairs.
    #[test]
    fn deterministic_fallback_normal_is_repeatable_unit_and_varies() {
        let pairs = [(0, 0), (1, 2), (2, 1), (7, 13), (u32::MAX, 42)];
        for &(a, b) in &pairs {
            let n = deterministic_fallback_normal(a, b);
            assert_eq!(n, deterministic_fallback_normal(a, b));
            assert!((n.length() - 1.0).abs() < 1e-12);
            assert!(n.y > 0.0, "fallback normal should bias upward, got {n:?}");
        }
        assert_ne!(
            deterministic_fallback_normal(1, 2),
            deterministic_fallback_normal(2, 1)
        );
    }
}
