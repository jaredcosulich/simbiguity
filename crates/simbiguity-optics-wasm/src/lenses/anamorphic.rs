//! Anamorphic cylindrical-mirror geometry, inverse reflection solver, and
//! RGBA renderer for both the smeared table view and the restored reflection.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::CylinderMirror;

use super::render::{grid_dist, sample_lines, scale_rgb, write_px};

/// Pixel side length of each anamorphic square RGBA frame (table & reflection).
pub(super) const ANAMORPHIC_SIZE: usize = 200;

/// Maximum azimuth angle (radians) painted onto the front face of the cylinder.
const CYL_PHI_MAX: f64 = 1.02;
/// Bottom vertical fraction of the cylinder height used for the artwork.
const CYL_Y_LO_FRAC: f64 = 0.14;
/// Top vertical fraction of the cylinder height used for the artwork.
const CYL_Y_HI_FRAC: f64 = 0.88;

const ANAM_LINES: &[(&[u8], f32, f32)] = &[(b"UP", -0.74, 0.20), (b"WHOLE", 0.74, 0.16)];

/// World-space square bounds on the table (`y = 0`) that enclose the cylinder
/// foot and the entire anamorphic smear.
#[derive(Debug, Clone, Copy)]
pub(super) struct TableBounds {
    pub(super) x_min: f64,
    pub(super) z_min: f64,
    pub(super) span: f64,
}

/// Maps normalised artwork coordinates `(u, v) ∈ [0, 1]²` to a point on `cyl`.
pub(super) fn cylinder_surface_point(cyl: CylinderMirror, u: f64, v: f64) -> Vec3 {
    let phi = (2.0 * u - 1.0) * CYL_PHI_MAX;
    let y = cyl.base.y + cyl.height * (CYL_Y_LO_FRAC + (CYL_Y_HI_FRAC - CYL_Y_LO_FRAC) * (1.0 - v));
    Vec3::new(
        cyl.base.x + cyl.radius * float::sin(phi),
        y,
        cyl.base.z + cyl.radius * float::cos(phi),
    )
}

#[inline(never)]
fn cyl_reflection_residual(
    r: f64,
    ex: f64,
    ez: f64,
    rx: f64,
    rz: f64,
    phi: f64,
) -> (f64, f64, f64, f64, f64) {
    let (s, c) = float::sin_cos(phi);
    let (px, pz) = (r * s, r * c);
    let (in_x, in_z) = (px - ex, pz - ez);
    let d_e = float::sqrt(in_x * in_x + in_z * in_z);
    let (dx, dz) = (in_x / d_e, in_z / d_e);
    let dot_n = dx * s + dz * c;
    let (ref_x, ref_z) = (dx - 2.0 * dot_n * s, dz - 2.0 * dot_n * c);
    let (tx_v, tz_v) = (rx - px, rz - pz);
    (
        ref_x * tz_v - ref_z * tx_v,
        ref_x * tx_v + ref_z * tz_v,
        dot_n,
        d_e,
        float::sqrt(tx_v * tx_v + tz_v * tz_v),
    )
}

/// Exact inverse of [`CylinderMirror::table_point`] for an eye on `+z`.
#[inline(never)]
pub(super) fn invert_cylinder_table_point(
    cyl: CylinderMirror,
    eye: Vec3,
    tx: f64,
    tz: f64,
) -> Option<(f64, f64)> {
    let (rx, rz, r) = (tx - cyl.base.x, tz - cyl.base.z, cyl.radius);
    if rx * rx + rz * rz <= r * r * 1.0001 {
        return None;
    }
    let (ex, ez) = (eye.x - cyl.base.x, eye.z - cyl.base.z);
    let limit = 1.48_f64;
    let mut bracket: Option<(f64, f64, f64)> = None;
    let mut prev_phi = -limit;
    let (mut prev_c, mut prev_a, mut prev_dn, _, _) =
        cyl_reflection_residual(r, ex, ez, rx, rz, prev_phi);
    for i in 1..=16usize {
        let cur_phi = -limit + (2.0 * limit) * (i as f64 / 16.0);
        let (cur_c, cur_a, cur_dn, _, _) = cyl_reflection_residual(r, ex, ez, rx, rz, cur_phi);
        if prev_dn < 0.0 && cur_dn < 0.0 && prev_c * cur_c <= 0.0 && (prev_a > 0.0 || cur_a > 0.0) {
            bracket = Some((prev_phi, cur_phi, prev_c));
            break;
        }
        prev_phi = cur_phi;
        prev_c = cur_c;
        prev_a = cur_a;
        prev_dn = cur_dn;
    }

    let (mut lo, mut hi, mut f_lo) = bracket?;
    for _ in 0..26 {
        let mid = 0.5 * (lo + hi);
        let (f_mid, _, _, _, _) = cyl_reflection_residual(r, ex, ez, rx, rz, mid);
        if f_lo * f_mid <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
            f_lo = f_mid;
        }
    }
    let phi = 0.5 * (lo + hi);
    let (_, align, dot_n, d_e, d_t) = cyl_reflection_residual(r, ex, ez, rx, rz, phi);
    if align <= 0.0 || dot_n >= 0.0 {
        return None;
    }
    let y = (eye.y - cyl.base.y) * d_t / (d_e + d_t);
    let u = 0.5 * (phi / CYL_PHI_MAX + 1.0);
    let v = 1.0 - ((y / cyl.height) - CYL_Y_LO_FRAC) / (CYL_Y_HI_FRAC - CYL_Y_LO_FRAC);
    Some((u, v))
}

/// Computes square table bounds enclosing the cylinder foot and the smear.
pub(super) fn compute_table_bounds(cyl: CylinderMirror, eye: Vec3) -> TableBounds {
    let mut max_abs_x = cyl.radius * 1.6;
    let mut min_z = -cyl.radius * 1.3;
    let mut max_z = cyl.radius * 1.6;
    for j in 0..=10 {
        let v = j as f64 / 10.0;
        for i in 0..=14 {
            let u = i as f64 / 14.0;
            let p = cylinder_surface_point(cyl, u, v);
            if let Ok(t) = cyl.table_point(eye, p - eye) {
                max_abs_x = max_abs_x.max(float::abs(t.x - cyl.base.x));
                min_z = min_z.min(t.z);
                max_z = max_z.max(t.z);
            }
        }
    }
    let span = (2.0 * (max_abs_x + 0.02)).max(max_z - min_z + 0.04);
    TableBounds {
        x_min: cyl.base.x - 0.5 * span,
        z_min: 0.5 * (min_z + max_z) - 0.5 * span,
        span,
    }
}

#[inline(never)]
fn sample_anamorphic_artwork(u: f32, v: f32) -> [u8; 3] {
    let (x, y) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    if x.abs() > 0.90 || y.abs() > 0.90 {
        return [36, 56, 92];
    }
    if x.abs() > 0.66 && y.abs() > 0.66 {
        return match (x > 0.0, y > 0.0) {
            (false, false) => [204, 61, 51],
            (true, false) => [36, 143, 133],
            (false, true) => [219, 158, 41],
            (true, true) => [56, 92, 173],
        };
    }
    let mut rgb = if grid_dist(u * 8.0) < 0.045 || grid_dist(v * 8.0) < 0.045 {
        [219, 207, 184]
    } else {
        [247, 240, 222]
    };
    let r2 = x * x + y * y;
    let r = r2.sqrt();
    if (0.50..=0.58).contains(&r) {
        rgb = [38, 64, 107];
    } else if r < 0.50 {
        let cos2 = if r2 > 1e-6 {
            ((x * x - y * y) / r2).abs()
        } else {
            1.0
        };
        if r < 0.24 + 0.23 * cos2 {
            rgb = if y < 0.0 {
                [219, 87, 46]
            } else {
                [235, 178, 46]
            };
        }
        if r < 0.12 {
            rgb = [36, 56, 92];
        }
    }
    if sample_lines(ANAM_LINES, x, y) {
        [26, 31, 41]
    } else {
        rgb
    }
}

/// Renders both anamorphic RGBA buffers (`2 × ANAMORPHIC_SIZE² × 4` bytes).
#[inline(never)]
pub(super) fn render_anamorphic_views(
    cyl: CylinderMirror,
    eye: Vec3,
    bounds: TableBounds,
    out: &mut Vec<u8>,
) {
    let n = ANAMORPHIC_SIZE;
    let refl_offset = n * n * 4;
    out.clear();
    out.resize(refl_offset * 2, 255);
    let (table_buf, refl_buf) = out.split_at_mut(refl_offset);

    for (idx, px) in table_buf.chunks_exact_mut(4).enumerate() {
        let tx = bounds.x_min + (((idx % n) as f64 + 0.5) / n as f64) * bounds.span;
        let tz = bounds.z_min + (((idx / n) as f64 + 0.5) / n as f64) * bounds.span;
        let (dx, dz) = (tx - cyl.base.x, tz - cyl.base.z);
        let dist = float::sqrt(dx * dx + dz * dz);
        let rgb = if dist <= cyl.radius {
            let t = (dist / cyl.radius) as f32;
            let hi = (140.0 + 89.0 * (1.0 - t) + 25.0 * (dx / cyl.radius) as f32).clamp(0.0, 255.0);
            if t > 0.88 {
                [61, 69, 84]
            } else {
                [(hi * 0.90) as u8, (hi * 0.93) as u8, hi as u8]
            }
        } else if let Some((u, v)) = invert_cylinder_table_point(cyl, eye, tx, tz) {
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                sample_anamorphic_artwork(u as f32, v as f32)
            } else {
                [224, 214, 196]
            }
        } else if grid_dist((dist / cyl.radius) as f32) < 0.03 {
            [199, 186, 168]
        } else {
            [224, 214, 196]
        };
        write_px(px, rgb);
    }

    for (idx, px) in refl_buf.chunks_exact_mut(4).enumerate() {
        let u_pix = ((idx % n) as f64 + 0.5) / n as f64;
        let v_pix = ((idx / n) as f64 + 0.5) / n as f64;
        let (u_art, v_art) = ((u_pix - 0.08) / 0.84, (v_pix - 0.08) / 0.84);
        if !(0.0..=1.0).contains(&u_art) || !(0.0..=1.0).contains(&v_art) {
            let ex = float::abs(u_pix - 0.5) as f32;
            let ey = float::abs(v_pix - 0.5) as f32;
            let bg = if ex < 0.45 && ey < 0.46 {
                let sh = (166.0 - 115.0 * (ex / 0.45)).clamp(0.0, 255.0);
                [(sh * 0.88) as u8, (sh * 0.92) as u8, sh as u8]
            } else {
                [31, 36, 46]
            };
            write_px(px, bg);
            continue;
        }
        let cyl_pt = cylinder_surface_point(cyl, u_art, v_art);
        let rgb = match cyl.table_point(eye, cyl_pt - eye) {
            Ok(tp) => {
                let sx = float::clamp_f64(
                    ((tp.x - bounds.x_min) / bounds.span) * n as f64,
                    0.0,
                    (n - 1) as f64,
                ) as usize;
                let sy = float::clamp_f64(
                    ((tp.z - bounds.z_min) / bounds.span) * n as f64,
                    0.0,
                    (n - 1) as f64,
                ) as usize;
                match table_buf.get((sy * n + sx) * 4..).and_then(|s| s.get(..3)) {
                    Some(s) => [s[0], s[1], s[2]],
                    None => [56, 64, 77],
                }
            }
            Err(_) => [56, 64, 77],
        };
        let e = float::abs(2.0 * u_art - 1.0) as f32;
        write_px(
            px,
            scale_rgb(rgb, (255.0 * (1.0 - 0.14 * e * e * e)) as u32),
        );
    }
}

/// Measures the maximum round-trip pixel error (in reflection-image pixels)
/// when tracing mirror points onto the table via [`CylinderMirror::table_point`]
/// and inverting them back to the mirror canvas.
#[cfg(test)]
pub(super) fn anamorphic_round_trip_max_px_error(cyl: CylinderMirror, eye: Vec3) -> f64 {
    let n = ANAMORPHIC_SIZE as f64;
    let mut max_err = 0.0_f64;
    for j in 1..20 {
        let v = j as f64 / 20.0;
        for i in 1..20 {
            let u = i as f64 / 20.0;
            let p = cylinder_surface_point(cyl, u, v);
            let Ok(tp) = cyl.table_point(eye, p - eye) else {
                return f64::INFINITY;
            };
            let Some((u2, v2)) = invert_cylinder_table_point(cyl, eye, tp.x, tp.z) else {
                return f64::INFINITY;
            };
            let du = (u2 - u) * n * 0.84;
            let dv = (v2 - v) * n * 0.84;
            let err = float::sqrt(du * du + dv * dv);
            if err > max_err {
                max_err = err;
            }
        }
    }
    max_err
}
