//! Optical-bench evaluators (`magnifier`, `anamorphic`) and shared output-buffer
//! packers that populate `OUT_F64` and drive the RGBA eye-view renderers.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::lens::{defocus_blur, magnifier, NEAR_POINT};
use simbiguity_optics::{CylinderMirror, OpticsError, ThinLens};

use super::aberration::eval_magnifier_edge_rays;
use super::anamorphic::{
    compute_table_bounds, cylinder_surface_point, render_anamorphic_views, ANAMORPHIC_SIZE,
};
use super::render::{render_magnifier_view, VIEW_H, VIEW_W};
use super::LensesSession;

const MAGNIFIER_SCREEN_M: f64 = 0.25;
pub(super) const HEADER_LEN: usize = 24;

#[inline(never)]
pub(super) fn push_seg(
    out: &mut Vec<f64>,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    kind: u32,
    style: u32,
) {
    out.extend_from_slice(&[x1, y1, x2, y2, kind as f64, style as f64]);
}

#[inline(never)]
pub(super) fn push_marker(out: &mut Vec<f64>, x: f64, y: f64, kind: u32, value: f64) {
    out.extend_from_slice(&[x, y, kind as f64, value]);
}

#[inline(never)]
pub(super) fn begin_output(out: &mut Vec<f64>) {
    out.clear();
    out.resize(HEADER_LEN, 0.0);
}

#[inline(never)]
pub(super) fn finish_header(out: &mut [f64], header: &[f64; HEADER_LEN]) {
    if let Some(dst) = out.get_mut(..HEADER_LEN) {
        dst.copy_from_slice(header);
    }
}

/// Evaluates the magnifying-glass / thin-lens bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_magnifier(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    if s.edge_rays {
        return eval_magnifier_edge_rays(s, out, rgba);
    }
    let lens = ThinLens::new(s.focal_length)?;
    let (mag_relaxed, mag_near) = magnifier(s.focal_length)?;
    let f = s.focal_length;
    let u = s.object_distance;
    let u_near = lens.object_distance_for(-NEAR_POINT).unwrap_or(f);
    let u_accomm = lens.object_distance_for(-0.16).unwrap_or(u_near);
    let (v, m, is_real, is_inverted, at_infinity) = match lens.image(u) {
        Ok(img) => (
            img.distance,
            img.magnification,
            img.is_real(),
            img.is_inverted(),
            false,
        ),
        Err(OpticsError::ImageAtInfinity) => (f64::NAN, f64::NAN, false, false, true),
        Err(e) => return Err(e),
    };

    let blur_m = if at_infinity {
        0.0
    } else if is_real {
        defocus_blur(s.aperture, v, MAGNIFIER_SCREEN_M).unwrap_or(0.0)
    } else {
        let abs_v = float::abs(v);
        if abs_v < 0.16 {
            defocus_blur(s.aperture * 0.25, abs_v, 0.16).unwrap_or(0.0)
        } else {
            0.0
        }
    };

    let obj_h = f * 0.36;
    let lens_h = f * 1.45;
    let v_c = if at_infinity {
        0.0
    } else {
        float::clamp_f64(v, -4.5 * f, 4.5 * f)
    };
    let x_min = -1.12
        * u.max(2.2 * f).max(if !is_real && !at_infinity {
            float::abs(v_c) * 1.15
        } else {
            0.0
        });
    let x_max = 1.12 * (2.6 * f).max(if is_real { v_c * 1.2 } else { 0.0 });
    let img_h = if at_infinity {
        obj_h
    } else {
        float::clamp_f64(obj_h * m, -lens_h * 1.15, lens_h * 1.15)
    };
    let y_span = (lens_h * 1.25).max(float::abs(img_h) * 1.22);

    begin_output(out);
    push_seg(out, x_min, 0.0, x_max, 0.0, 0, 0);
    push_seg(out, -f, 0.0, -u_near, 0.0, 15, 0);
    push_seg(out, 0.0, -lens_h, 0.0, lens_h, 1, 0);
    push_seg(out, -u, 0.0, -u, obj_h, 2, 2);
    push_seg(out, -u, obj_h, 0.0, obj_h, 5, 0);
    push_seg(out, 0.0, obj_h, x_max, obj_h - (obj_h / f) * x_max, 5, 0);
    push_seg(out, -u, obj_h, x_max, -(obj_h / u) * x_max, 6, 0);

    if float::abs(u - f) > 1e-6 * f {
        let y3 = obj_h * (-f) / (u - f);
        if float::abs(y3) <= lens_h * 1.1 {
            push_seg(out, -u, obj_h, 0.0, y3, 7, 0);
            push_seg(out, 0.0, y3, x_max, y3, 7, 0);
            if !is_real && !at_infinity {
                push_seg(out, 0.0, y3, v_c, img_h, 8, 1);
            }
        }
    }
    if !at_infinity {
        if is_real {
            push_seg(out, v_c, 0.0, v_c, img_h, 3, 2);
        } else {
            push_seg(out, 0.0, obj_h, v_c, img_h, 8, 1);
            push_seg(out, 0.0, 0.0, v_c, img_h, 8, 1);
            push_seg(out, v_c, 0.0, v_c, img_h, 4, 2);
        }
    }
    let seg_end = out.len();
    if !at_infinity {
        push_marker(out, v_c, img_h, 4, if is_real { 1.0 } else { 0.0 });
    }
    push_marker(out, -f, 0.0, 0, f);
    push_marker(out, f, 0.0, 1, f);
    push_marker(out, 0.0, 0.0, 2, 0.0);
    push_marker(out, -u, obj_h, 3, u);
    push_marker(out, -0.5 * (f + u_near), 0.0, 10, u_near);

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    finish_header(
        out,
        &[
            0.0,
            f,
            u,
            v,
            m,
            if is_real { 1.0 } else { 0.0 },
            if is_inverted { 1.0 } else { 0.0 },
            if at_infinity { 1.0 } else { 0.0 },
            lens.power(),
            blur_m,
            mag_relaxed,
            mag_near,
            NEAR_POINT,
            u_near,
            u_accomm,
            x_min,
            x_max,
            -y_span,
            y_span,
            VIEW_W as f64,
            VIEW_H as f64,
            1.0,
            seg_count,
            marker_count,
        ],
    );

    let visual_mag = if at_infinity { mag_relaxed } else { m };
    let blur_px = float::clamp_f64(blur_m * 110.0, 0.0, 4.5);
    render_magnifier_view(visual_mag, blur_px, rgba);
    Ok(())
}

/// Evaluates the anamorphic cylindrical-mirror bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_anamorphic(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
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
