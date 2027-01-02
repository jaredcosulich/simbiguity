//! Evaluators for the anamorphic mirror bench (vertical cylinder and pointed
//! cone), packing diagram ray segments, markers, and dual RGBA buffers.

use alloc::vec::Vec;
use simbiguity_math::Vec3;
use simbiguity_optics::{ConeMirror, CylinderMirror, OpticsError};

use super::anamorphic::{compute_table_bounds, cylinder_surface_point, render_anamorphic_views};
use super::anamorphic_art::ANAMORPHIC_SIZE;
use super::anamorphic_cone::{
    build_cone_radial_lut, compute_cone_table_bounds, cone_base_radius, cone_surface_point,
    render_cone_anamorphic_views, CONE_ART_FRAC,
};
use super::eval::{begin_output, finish_header, push_marker, push_seg, HEADER_LEN};
use super::LensesSession;

/// Evaluates the anamorphic mirror bench (cylinder or cone) into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_anamorphic(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    if s.anamorphic_cone {
        return eval_anamorphic_cone(s, out, rgba);
    }
    let cyl = CylinderMirror::new(Vec3::ZERO, s.cyl_radius, s.cyl_height)?;
    let eye = Vec3::new(0.0, s.eye_height, s.eye_distance);
    let bounds = compute_table_bounds(cyl, eye);

    let mut max_z = eye.z * 1.12;
    let mut smear_near_z = cyl.radius;
    let mut smear_far_z = cyl.radius;

    begin_output(out);
    push_seg(out, -cyl.radius * 1.6, 0.0, max_z, 0.0, 0, 0);
    push_seg(out, -cyl.radius, 0.0, -cyl.radius, cyl.height, 9, 0);
    push_seg(out, cyl.radius, 0.0, cyl.radius, cyl.height, 1, 0);
    push_seg(out, -cyl.radius, cyl.height, cyl.radius, cyl.height, 9, 0);

    for (idx, &(v, kind)) in [(0.15, 5u32), (0.50, 6), (0.85, 7)].iter().enumerate() {
        let p = cylinder_surface_point(cyl, 0.5, v);
        if let Ok(tp) = cyl.table_point(eye, p - eye) {
            if tp.z > max_z * 0.92 {
                max_z = tp.z * 1.12;
            }
            if idx == 0 {
                smear_far_z = tp.z;
            }
            if idx == 2 {
                smear_near_z = tp.z;
            }
            push_seg(out, eye.z, eye.y, p.z, p.y, kind, 0);
            push_seg(out, p.z, p.y, tp.z, 0.0, kind, 2);
            push_seg(out, p.z, p.y, 0.0, p.y * 0.92, 8, 1);
        }
    }
    push_seg(out, smear_near_z, 0.0, smear_far_z, 0.0, 2, 0);

    let seg_end = out.len();
    push_marker(out, 0.0, 0.0, 2, cyl.radius);
    push_marker(out, eye.z, eye.y, 5, eye.y);
    push_marker(
        out,
        0.5 * (smear_near_z + smear_far_z),
        0.0,
        7,
        smear_far_z - smear_near_z,
    );

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    let y_max = eye.y * 1.16;
    finish_header(
        out,
        &[
            2.0,
            cyl.radius,
            smear_far_z - smear_near_z,
            smear_near_z,
            (smear_far_z - smear_near_z) / (cyl.height * 0.74),
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            eye.z,
            eye.y,
            cyl.height,
            -cyl.radius * 2.2,
            max_z,
            -0.05 * y_max,
            y_max,
            ANAMORPHIC_SIZE as f64,
            ANAMORPHIC_SIZE as f64,
            2.0,
            seg_count,
            marker_count,
        ],
    );
    render_anamorphic_views(cyl, eye, bounds, rgba);
    Ok(())
}

/// Evaluates the conical anamorphic mirror bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_anamorphic_cone(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    let cone_h = s.cyl_height;
    let cone = ConeMirror::new(Vec3::new(0.0, cone_h, 0.0), s.cone_half_angle, cone_h)?;
    let eye_y = s.eye_distance.max(cone_h * 2.0);
    let eye = Vec3::new(0.0, eye_y, 0.0);
    let base_r = cone_base_radius(cone);
    let lut = build_cone_radial_lut(cone, eye);
    let r_outer = lut[0];
    let r_inner = lut[lut.len() - 1];
    let bounds = compute_cone_table_bounds(cone, r_outer);
    let x_extent = (r_outer * 1.18).max(base_r * 2.2);

    begin_output(out);
    // Table line and triangular cone silhouette
    push_seg(out, -x_extent, 0.0, x_extent, 0.0, 0, 0);
    push_seg(out, -base_r, 0.0, base_r, 0.0, 9, 0);
    push_seg(out, -base_r, 0.0, 0.0, cone_h, 1, 0);
    push_seg(out, base_r, 0.0, 0.0, cone_h, 1, 0);

    // Three principal reflection rays on the right slope + two symmetric rays on the left
    for &(frac, kind) in &[(0.18_f64, 5u32), (0.52, 6), (0.86, 7)] {
        let p = cone_surface_point(cone, frac, 0.0);
        if let Ok(tp) = cone.table_point(eye, p - eye) {
            push_seg(out, 0.0, eye_y, p.x, p.y, kind, 0);
            push_seg(out, p.x, p.y, tp.x, 0.0, kind, 2);
            push_seg(out, p.x, p.y, p.x * 0.72, 0.0, 8, 1);
        }
    }
    for &(frac, kind) in &[(0.18_f64, 5u32), (0.86, 7)] {
        let p = cone_surface_point(cone, -frac, 0.0);
        if let Ok(tp) = cone.table_point(eye, p - eye) {
            push_seg(out, 0.0, eye_y, p.x, p.y, kind, 0);
            push_seg(out, p.x, p.y, tp.x, 0.0, kind, 2);
        }
    }
    // Table ring smear bands on both sides of the cone cross-section
    push_seg(out, r_inner, 0.0, r_outer, 0.0, 2, 0);
    push_seg(out, -r_outer, 0.0, -r_inner, 0.0, 2, 0);

    let seg_end = out.len();
    push_marker(out, 0.0, 0.0, 2, base_r);
    push_marker(out, 0.0, eye_y, 5, eye_y);
    push_marker(out, 0.5 * (r_inner + r_outer), 0.0, 7, r_outer - r_inner);

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    let y_max = eye_y * 1.14;
    let rho_max = CONE_ART_FRAC * base_r;
    finish_header(
        out,
        &[
            2.0,
            base_r,
            r_outer - r_inner,
            r_inner,
            (r_outer - r_inner) / rho_max,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            s.cone_half_angle.to_degrees(),
            1.0,
            eye_y,
            eye_y,
            cone_h,
            -x_extent,
            x_extent,
            -0.06 * y_max,
            y_max,
            ANAMORPHIC_SIZE as f64,
            ANAMORPHIC_SIZE as f64,
            2.0,
            seg_count,
            marker_count,
        ],
    );
    render_cone_anamorphic_views(cone, eye, &lut, bounds, rgba);
    Ok(())
}
