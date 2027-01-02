//! Conical anamorphic mirror geometry, inverse radial ring mapping, and RGBA
//! renderer for both the smeared table ring and the restored top-down view.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::ConeMirror;

use super::anamorphic_art::{
    sample_anamorphic_artwork, sample_table_bilinear, TableBounds, ANAMORPHIC_SIZE,
};
use super::render::{grid_dist, scale_rgb, write_px};

/// Fraction of the cone's base radius covered by the active reflection artwork.
pub(super) const CONE_ART_FRAC: f64 = 0.88;
/// Inner radial cut-off (fraction of `rho_max`) avoiding the singular apex tip.
pub(super) const CONE_APEX_MIN_FRAC: f64 = 0.04;
const LUT_STEPS: usize = 256;

/// Base radius `height * tan(half_angle)` of `cone` on the table (`y = 0`).
pub(super) fn cone_base_radius(cone: ConeMirror) -> f64 {
    cone.height * float::tan(cone.half_angle)
}

/// Maps normalised top-down disc coordinates `(dx, dy)` (`dx² + dy² <= 1`) to a
/// point on the shiny outer slope of `cone`.
pub(super) fn cone_surface_point(cone: ConeMirror, dx: f64, dy: f64) -> Vec3 {
    let base_r = cone_base_radius(cone);
    let rho_max = CONE_ART_FRAC * base_r;
    let x = dx * rho_max;
    let z = dy * rho_max;
    let rho = float::sqrt(x * x + z * z);
    let y = cone.apex.y - rho / float::tan(cone.half_angle);
    Vec3::new(cone.apex.x + x, y, cone.apex.z + z)
}

/// Radial table distance produced by [`ConeMirror::table_point`] for a point on
/// the cone at radius `rho` from the vertical axis, viewed from `eye`.
pub(super) fn cone_radial_table_r(cone: ConeMirror, eye: Vec3, rho: f64) -> Option<f64> {
    let y = cone.apex.y - rho / float::tan(cone.half_angle);
    let p = Vec3::new(cone.apex.x + rho, y, cone.apex.z);
    let tp = cone.table_point(eye, p - eye).ok()?;
    let dx = tp.x - cone.apex.x;
    let dz = tp.z - cone.apex.z;
    Some(float::sqrt(dx * dx + dz * dz))
}

/// Builds a strictly decreasing lookup table of table radii across
/// `rho ∈ [rho_lo, rho_max]`, sampling [`ConeMirror::table_point`] directly.
pub(super) fn build_cone_radial_lut(cone: ConeMirror, eye: Vec3) -> [f64; LUT_STEPS + 1] {
    let base_r = cone_base_radius(cone);
    let rho_max = CONE_ART_FRAC * base_r;
    let rho_lo = CONE_APEX_MIN_FRAC * rho_max;
    let mut lut = [base_r; LUT_STEPS + 1];
    for (i, slot) in lut.iter_mut().enumerate() {
        let frac = i as f64 / LUT_STEPS as f64;
        let rho = rho_lo + frac * (rho_max - rho_lo);
        *slot = cone_radial_table_r(cone, eye, rho).unwrap_or(base_r);
    }
    lut
}

/// Inverts [`ConeMirror::table_point`] using the precomputed radial table `lut`,
/// returning normalised artwork coordinates `(u, v) ∈ [0, 1]²` when `(tx, tz)`
/// falls inside the smeared table ring.
#[inline(never)]
pub(super) fn invert_cone_table_point(
    cone: ConeMirror,
    lut: &[f64; LUT_STEPS + 1],
    tx: f64,
    tz: f64,
) -> Option<(f64, f64)> {
    let rx = tx - cone.apex.x;
    let rz = tz - cone.apex.z;
    let r_t = float::sqrt(rx * rx + rz * rz);
    let r_outer = lut[0];
    let r_inner = lut[LUT_STEPS];
    if r_t < r_inner || r_t > r_outer || r_t <= 1e-12 {
        return None;
    }
    // `lut` is strictly decreasing: `lut[0] >= r_t >= lut[LUT_STEPS]`.
    let mut lo = 0usize;
    let mut hi = LUT_STEPS;
    while lo + 1 < hi {
        let mid = (lo + hi) >> 1;
        if lut[mid] > r_t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let r0 = lut[lo];
    let r1 = lut[hi];
    let seg_t = if float::abs(r0 - r1) > 1e-12 {
        float::clamp_f64((r0 - r_t) / (r0 - r1), 0.0, 1.0)
    } else {
        0.0
    };
    let frac = (lo as f64 + seg_t) / LUT_STEPS as f64;
    let r_norm = CONE_APEX_MIN_FRAC + frac * (1.0 - CONE_APEX_MIN_FRAC);
    let dx = r_norm * (rx / r_t);
    let dy = r_norm * (rz / r_t);
    Some((0.5 * (dx + 1.0), 0.5 * (dy + 1.0)))
}

/// Computes square table bounds enclosing the cone foot and its outer ring smear.
pub(super) fn compute_cone_table_bounds(cone: ConeMirror, r_outer: f64) -> TableBounds {
    let half = (r_outer * 1.08).max(cone_base_radius(cone) * 1.6);
    TableBounds {
        x_min: cone.apex.x - half,
        z_min: cone.apex.z - half,
        span: 2.0 * half,
    }
}

/// Renders both conical-anamorphic RGBA buffers (`2 × ANAMORPHIC_SIZE² × 4`
/// bytes): the inside-out smeared table ring and the restored top-down view in
/// the cone mirror.
#[inline(never)]
pub(super) fn render_cone_anamorphic_views(
    cone: ConeMirror,
    eye: Vec3,
    lut: &[f64; LUT_STEPS + 1],
    bounds: TableBounds,
    out: &mut Vec<u8>,
) {
    let n = ANAMORPHIC_SIZE;
    let refl_offset = n * n * 4;
    out.clear();
    out.resize(refl_offset * 2, 255);
    let (table_buf, refl_buf) = out.split_at_mut(refl_offset);
    let base_r = cone_base_radius(cone);

    for (idx, px) in table_buf.chunks_exact_mut(4).enumerate() {
        let tx = bounds.x_min + (((idx % n) as f64 + 0.5) / n as f64) * bounds.span;
        let tz = bounds.z_min + (((idx / n) as f64 + 0.5) / n as f64) * bounds.span;
        let (dx, dz) = (tx - cone.apex.x, tz - cone.apex.z);
        let dist = float::sqrt(dx * dx + dz * dz);
        let rgb = if dist <= base_r {
            let t = (dist / base_r) as f32;
            let hi = (128.0 + 110.0 * (1.0 - t) + 22.0 * (dx / base_r) as f32).clamp(0.0, 255.0);
            if t > 0.90 {
                [61, 69, 84]
            } else if t < 0.08 {
                [242, 245, 252]
            } else {
                [(hi * 0.90) as u8, (hi * 0.93) as u8, hi as u8]
            }
        } else if let Some((u, v)) = invert_cone_table_point(cone, lut, tx, tz) {
            sample_anamorphic_artwork(u as f32, v as f32)
        } else if grid_dist((dist / base_r) as f32) < 0.03 {
            [199, 186, 168]
        } else {
            [224, 214, 196]
        };
        write_px(px, rgb);
    }

    for (idx, px) in refl_buf.chunks_exact_mut(4).enumerate() {
        let u_pix = ((idx % n) as f64 + 0.5) / n as f64;
        let v_pix = ((idx / n) as f64 + 0.5) / n as f64;
        let dx = (u_pix - 0.5) / 0.44;
        let dy = (v_pix - 0.5) / 0.44;
        let r_norm = float::sqrt(dx * dx + dy * dy);
        if r_norm > 1.0 {
            let bg = if r_norm < 1.05 {
                let sh = (172.0 - 90.0 * ((r_norm - 1.0) / 0.05) as f32).clamp(0.0, 255.0);
                [(sh * 0.88) as u8, (sh * 0.92) as u8, sh as u8]
            } else {
                [31, 36, 46]
            };
            write_px(px, bg);
            continue;
        }
        if r_norm < CONE_APEX_MIN_FRAC {
            write_px(px, [222, 228, 238]);
            continue;
        }
        let mut acc = [0u32; 3];
        let mut hits = 0u32;
        let d_sub = 0.25 / (n as f64 * 0.44);
        for &oy in &[-d_sub, d_sub] {
            for &ox in &[-d_sub, d_sub] {
                let sdx = dx + ox;
                let sdy = dy + oy;
                let sr = float::sqrt(sdx * sdx + sdy * sdy);
                if !(CONE_APEX_MIN_FRAC..=1.0).contains(&sr) {
                    continue;
                }
                let cone_pt = cone_surface_point(cone, sdx, sdy);
                if let Ok(tp) = cone.table_point(eye, cone_pt - eye) {
                    let fx = ((tp.x - bounds.x_min) / bounds.span) * n as f64;
                    let fy = ((tp.z - bounds.z_min) / bounds.span) * n as f64;
                    let c = sample_table_bilinear(table_buf, n, fx, fy);
                    acc[0] += c[0] as u32;
                    acc[1] += c[1] as u32;
                    acc[2] += c[2] as u32;
                    hits += 1;
                }
            }
        }
        let rgb = match core::num::NonZeroU32::new(hits) {
            Some(n) => [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8],
            None => [56, 64, 77],
        };
        let edge = r_norm as f32;
        write_px(
            px,
            scale_rgb(rgb, (255.0 * (1.0 - 0.12 * edge * edge * edge)) as u32),
        );
    }
}

/// Measures the maximum round-trip pixel error (in reflection-image pixels)
/// when tracing cone points onto the table via [`ConeMirror::table_point`]
/// and inverting them back to the top-down reflection canvas.
#[cfg(test)]
pub(super) fn cone_anamorphic_round_trip_max_px_error(cone: ConeMirror, eye: Vec3) -> f64 {
    let lut = build_cone_radial_lut(cone, eye);
    let n = ANAMORPHIC_SIZE as f64;
    let mut max_err = 0.0_f64;
    for r_idx in 1..16 {
        let r_norm = CONE_APEX_MIN_FRAC + (1.0 - CONE_APEX_MIN_FRAC) * (r_idx as f64 / 16.0);
        for a_idx in 0..16 {
            let ang = core::f64::consts::TAU * (a_idx as f64 / 16.0);
            let dx = r_norm * float::cos(ang);
            let dy = r_norm * float::sin(ang);
            let p = cone_surface_point(cone, dx, dy);
            let Ok(tp) = cone.table_point(eye, p - eye) else {
                return f64::INFINITY;
            };
            let Some((u2, v2)) = invert_cone_table_point(cone, &lut, tp.x, tp.z) else {
                return f64::INFINITY;
            };
            let u = 0.5 * (dx + 1.0);
            let v = 0.5 * (dy + 1.0);
            let du = (u2 - u) * n * 0.88;
            let dv = (v2 - v) * n * 0.88;
            let err = float::sqrt(du * du + dv * dv);
            if err > max_err {
                max_err = err;
            }
        }
    }
    max_err
}
