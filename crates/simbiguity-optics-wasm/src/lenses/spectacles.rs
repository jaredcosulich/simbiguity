//! Spectacles bench evaluator (`reading` and `distance` prescriptions) that
//! packs header metrics, diagram ray segments, and markers into `OUT_F64` and
//! renders the bare-eye vs. corrected RGBA view.

use alloc::vec::Vec;
use simbiguity_math::float;
use simbiguity_optics::lens::{defocus_blur, distance_glasses, reading_glasses, NEAR_POINT};
use simbiguity_optics::{OpticsError, ThinLens};

use super::eval::{begin_output, finish_header, push_marker, push_seg, HEADER_LEN};
use super::render::{render_spectacles_view, VIEW_H, VIEW_W};
use super::LensesSession;

const EYE_DEPTH_M: f64 = 0.017;
const EYE_PUPIL_M: f64 = 0.004;

/// Evaluates the reading / distance spectacles bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_spectacles(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    let power = if s.spectacles_distance {
        distance_glasses(s.eye_point)?
    } else {
        reading_glasses(s.eye_point)?
    };
    let f_spec = if float::abs(power) > 1e-9 {
        1.0 / power
    } else {
        f64::INFINITY
    };
    let u_obj = if s.spectacles_distance {
        10.0
    } else {
        NEAR_POINT
    };

    let p_eye = 1.0 / EYE_DEPTH_M + 1.0 / s.eye_point;
    let v_ret = if s.worn {
        EYE_DEPTH_M
    } else if s.spectacles_distance {
        1.0 / p_eye
    } else {
        1.0 / (p_eye - 1.0 / NEAR_POINT).max(1.0)
    };
    let blur_m = if s.worn {
        0.0
    } else {
        defocus_blur(EYE_PUPIL_M, v_ret, EYE_DEPTH_M).unwrap_or(0.0)
    };
    let (v_img, m_img) = if s.worn && f_spec.is_finite() {
        match ThinLens::new(f_spec).and_then(|l| l.image(u_obj)) {
            Ok(img) => (img.distance, img.magnification),
            Err(_) => (-s.eye_point, 1.0),
        }
    } else {
        (-u_obj, 1.0)
    };

    let x_eye = 0.36;
    let x_ret = 1.0;
    let x_focus = if s.worn {
        x_ret
    } else {
        x_ret + float::clamp_f64((v_ret - EYE_DEPTH_M) / EYE_DEPTH_M * 3.8, -0.34, 0.36)
    };

    begin_output(out);
    push_seg(out, -1.05, 0.0, 1.42, 0.0, 0, 0);
    push_seg(
        out,
        0.0,
        -0.42,
        0.0,
        0.42,
        if power < 0.0 { 9 } else { 1 },
        if s.worn { 0 } else { 1 },
    );
    push_seg(out, x_eye, -0.34, x_eye, 0.34, 9, 0);
    push_seg(out, x_ret, -0.38, x_ret, 0.38, 9, 0);
    if !s.spectacles_distance {
        push_seg(out, -0.92, 0.0, -0.92, 0.22, 2, 2);
    }
    for sign in [-1.0_f64, 1.0_f64] {
        let y_spec = sign * 0.24;
        let y_eye = sign
            * if s.worn {
                if power > 0.0 {
                    0.20
                } else {
                    0.28
                }
            } else if s.spectacles_distance {
                0.24
            } else {
                0.27
            };
        if s.spectacles_distance {
            push_seg(out, -1.0, y_spec, 0.0, y_spec, 5, 0);
        } else {
            push_seg(out, -0.92, 0.0, 0.0, y_spec, 5, 0);
        }
        push_seg(out, 0.0, y_spec, x_eye, y_eye, 6, 0);
        push_seg(out, x_eye, y_eye, x_focus, 0.0, 7, 0);
        if x_focus < x_ret {
            let y_at_ret = (-y_eye / (x_focus - x_eye)) * (x_ret - x_focus);
            push_seg(out, x_focus, 0.0, x_ret, y_at_ret, 8, 1);
        }
    }
    let seg_end = out.len();
    push_marker(out, 0.0, 0.0, 2, power);
    push_marker(out, x_ret, 0.0, 5, 0.0);
    push_marker(out, x_focus, 0.0, 6, if s.worn { 1.0 } else { 0.0 });
    push_marker(out, -0.92, 0.22, 3, u_obj);

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    finish_header(
        out,
        &[
            1.0,
            f_spec,
            u_obj,
            v_img,
            m_img,
            0.0,
            0.0,
            if f_spec.is_infinite() { 1.0 } else { 0.0 },
            power,
            blur_m,
            0.0,
            0.0,
            s.eye_point,
            if s.worn { 1.0 } else { 0.0 },
            if s.spectacles_distance { 1.0 } else { 0.0 },
            -1.12,
            1.48,
            -0.58,
            0.58,
            VIEW_W as f64,
            VIEW_H as f64,
            1.0,
            seg_count,
            marker_count,
        ],
    );

    render_spectacles_view(s.spectacles_distance, s.worn, blur_m * 36000.0, rgba);
    Ok(())
}
