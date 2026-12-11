//! WASM bridge exports for V1 cortical retinotopy, forward/inverse lesions and comparison.

use core::slice;
use simbiguity_perception::{
    cortical_distance_mm, cortical_to_visual, find_equivalent_lesions, lesions_from_scotoma,
    magnification_mm_per_deg, scotoma_iou, scotoma_mask, visual_to_cortical, BlindSpot,
    CorticalLesion, CorticalPoint, Eye, Hemisphere, PerceptionError, RetinotopyParams, VisualPoint,
};

use crate::{set_error, set_out};

fn decode_hemi(code: u32) -> Hemisphere {
    if code == 0 {
        Hemisphere::Left
    } else {
        Hemisphere::Right
    }
}

fn encode_hemi(hemi: Hemisphere) -> f64 {
    match hemi {
        Hemisphere::Left => 0.0,
        Hemisphere::Right => 1.0,
    }
}

fn decode_eye(code: u32) -> Option<Eye> {
    match code {
        1 => Some(Eye::Left),
        2 => Some(Eye::Right),
        _ => None,
    }
}

fn build_probe_grid(grid_radius_deg: f64, grid_step_deg: f64) -> Vec<VisualPoint> {
    let steps = (grid_radius_deg / grid_step_deg).round().max(1.0) as i32;
    let mut pts = Vec::new();
    for iy in -steps..=steps {
        let y = iy as f64 * grid_step_deg;
        for ix in -steps..=steps {
            let x = ix as f64 * grid_step_deg;
            if x * x + y * y <= grid_radius_deg * grid_radius_deg + 1e-6 {
                pts.push(VisualPoint::new(x, y));
            }
        }
    }
    pts
}

/// Evaluates forward retinotopy for one cortical lesion: returns visual projection
/// of its centre (if inside V1), magnification at that eccentricity, cortical
/// distance for 10 deg, and all blinded probe points on the visual-field grid.
///
/// Output layout in `OUT_BUF`:
/// - `[0..6]`: `[proj_x_or_nan, proj_y_or_nan, proj_ecc_or_nan, mag_mm_per_deg_or_nan, dist_10deg_mm, blinded_count]`
/// - next `blinded_count * 3`: interleaved `[x_deg, y_deg, flag]`
///   where `flag`: `1` = lesion only, `2` = blind spot only, `3` = both.
#[no_mangle]
pub unsafe extern "C" fn perception_retinotopy_forward(
    hemi: u32,
    u_mm: f64,
    v_mm: f64,
    radius_mm: f64,
    monocular_eye: u32,
    grid_radius_deg: f64,
    grid_step_deg: f64,
) -> i32 {
    let hemisphere = decode_hemi(hemi);
    let lesion =
        match CorticalLesion::try_new(hemisphere, CorticalPoint::new(u_mm, v_mm), radius_mm) {
            Ok(l) => l,
            Err(e) => return set_error(e),
        };
    let params = RetinotopyParams::horton_hoyt();
    let eye = decode_eye(monocular_eye);
    let blind_spot = eye.map(BlindSpot::standard);
    let grid = build_probe_grid(
        grid_radius_deg.clamp(5.0, 60.0),
        grid_step_deg.clamp(0.25, 5.0),
    );

    let (px, py, pe, pmag) = match cortical_to_visual(hemisphere, lesion.center) {
        Ok(vp) => {
            let ecc = vp.eccentricity_deg();
            let mag = magnification_mm_per_deg(ecc).unwrap_or(f64::NAN);
            (vp.x_deg, vp.y_deg, ecc, mag)
        }
        Err(_) => (f64::NAN, f64::NAN, f64::NAN, f64::NAN),
    };
    let dist_10 = cortical_distance_mm(10.0).unwrap_or(f64::NAN);

    let mut hits = Vec::new();
    for vp in grid {
        let in_lesion = lesion.blinds_visual_point(vp, params);
        let in_bs = blind_spot.is_some_and(|bs| bs.contains(vp));
        let flag = (if in_lesion { 1 } else { 0 }) | (if in_bs { 2 } else { 0 });
        if flag != 0 {
            hits.push((vp.x_deg, vp.y_deg, flag as f64));
        }
    }

    let mut out = Vec::with_capacity(6 + hits.len() * 3);
    out.extend_from_slice(&[px, py, pe, pmag, dist_10, hits.len() as f64]);
    for (x, y, f) in hits {
        out.push(x);
        out.push(y);
        out.push(f);
    }
    let count = out.len() as i32;
    set_out(out);
    count
}

/// Maps a visual point `(x_deg, y_deg)` to V1 `[hemi, u_mm, v_mm, magnification_mm_per_deg]`.
#[no_mangle]
pub unsafe extern "C" fn perception_retinotopy_point(x_deg: f64, y_deg: f64) -> i32 {
    let vp = VisualPoint::new(x_deg, y_deg);
    let (hemi, cp) = match visual_to_cortical(vp) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let mag = match magnification_mm_per_deg(vp.eccentricity_deg()) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    set_out(vec![encode_hemi(hemi), cp.u_mm, cp.v_mm, mag]);
    4
}

/// Inverse retinotopy: fits cortical lesion(s) to drawn visual-field scotoma
/// points (`[x0, y0, x1, y1, ...]`) and searches for an equivalent distinct
/// lesion producing the same blind patch.
///
/// Output layout in `OUT_BUF`:
/// - `[0]`: `candidate_count`
/// - per candidate (6 floats): `[hemi, u_mm, v_mm, radius_mm, iou, extends_beyond_flag]`
#[no_mangle]
pub unsafe extern "C" fn perception_retinotopy_inverse(
    points_xy_ptr: *const f64,
    point_count: usize,
    monocular_eye: u32,
    grid_radius_deg: f64,
    grid_step_deg: f64,
) -> i32 {
    if point_count == 0 {
        return set_error(PerceptionError::EmptySample);
    }
    let raw = slice::from_raw_parts(points_xy_ptr, point_count * 2);
    let mut pts = Vec::with_capacity(point_count);
    for i in 0..point_count {
        pts.push(VisualPoint::new(raw[2 * i], raw[2 * i + 1]));
    }
    let params = RetinotopyParams::horton_hoyt();
    let fitted = match lesions_from_scotoma(&pts, params) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let eye = decode_eye(monocular_eye);
    let grid = build_probe_grid(
        grid_radius_deg.clamp(5.0, 60.0),
        grid_step_deg.clamp(0.5, 5.0),
    );

    let mut all_candidates = Vec::new();
    for lesion in fitted {
        let eq = find_equivalent_lesions(lesion, &grid, eye, params);
        all_candidates.extend(eq);
    }

    let mut out = Vec::with_capacity(1 + all_candidates.len() * 6);
    out.push(all_candidates.len() as f64);
    for c in &all_candidates {
        out.push(encode_hemi(c.lesion.hemisphere));
        out.push(c.lesion.center.u_mm);
        out.push(c.lesion.center.v_mm);
        out.push(c.lesion.radius_mm);
        out.push(c.match_iou);
        out.push(if c.extends_beyond_v1_or_blind_spot {
            1.0
        } else {
            0.0
        });
    }
    set_out(out);
    all_candidates.len() as i32
}

/// Compares two cortical lesions on the same visual-field grid, returning their
/// Jaccard IoU (`1.0` = identical blind patch) and every affected grid point.
///
/// Output layout in `OUT_BUF`:
/// - `[0..4]`: `[iou, count_a, count_b, point_count]`
/// - next `point_count * 3`: interleaved `[x_deg, y_deg, mask]`
///   where `mask` bit 0 = lesion A, bit 1 = lesion B, bit 2 = physiological blind spot.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn perception_retinotopy_compare(
    hemi: u32,
    u1: f64,
    v1: f64,
    r1: f64,
    u2: f64,
    v2: f64,
    r2: f64,
    monocular_eye: u32,
    grid_radius_deg: f64,
    grid_step_deg: f64,
) -> i32 {
    let hemisphere = decode_hemi(hemi);
    let l1 = match CorticalLesion::try_new(hemisphere, CorticalPoint::new(u1, v1), r1) {
        Ok(l) => l,
        Err(e) => return set_error(e),
    };
    let l2 = match CorticalLesion::try_new(hemisphere, CorticalPoint::new(u2, v2), r2) {
        Ok(l) => l,
        Err(e) => return set_error(e),
    };
    let params = RetinotopyParams::horton_hoyt();
    let eye = decode_eye(monocular_eye);
    let blind_spot = eye.map(BlindSpot::standard);
    let grid = build_probe_grid(
        grid_radius_deg.clamp(5.0, 60.0),
        grid_step_deg.clamp(0.25, 5.0),
    );

    let mask_a = scotoma_mask(&[l1], &grid, eye, params);
    let mask_b = scotoma_mask(&[l2], &grid, eye, params);
    let iou = scotoma_iou(&mask_a, &mask_b);

    let count_a = mask_a.iter().filter(|&&b| b).count();
    let count_b = mask_b.iter().filter(|&&b| b).count();

    let mut pts = Vec::new();
    for &vp in &grid {
        let a = l1.blinds_visual_point(vp, params);
        let b = l2.blinds_visual_point(vp, params);
        let bs = blind_spot.is_some_and(|s| s.contains(vp));
        let bits = (if a { 1 } else { 0 }) | (if b { 2 } else { 0 }) | (if bs { 4 } else { 0 });
        if bits != 0 {
            pts.push((vp.x_deg, vp.y_deg, bits as f64));
        }
    }

    let n_pts = pts.len() as i32;
    let mut out = Vec::with_capacity(4 + pts.len() * 3);
    out.extend_from_slice(&[iou, count_a as f64, count_b as f64, pts.len() as f64]);
    for (x, y, m) in pts {
        out.push(x);
        out.push(y);
        out.push(m);
    }
    set_out(out);
    n_pts
}
