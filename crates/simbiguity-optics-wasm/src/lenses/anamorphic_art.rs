//! Shared anamorphic artwork, table-bounds geometry, and bilinear RGBA
//! sampling used by both the cylindrical and conical mirror benches.

use simbiguity_math::float;

use super::render::{grid_dist, sample_lines};

/// Pixel side length of each anamorphic square RGBA frame (table & reflection).
pub(super) const ANAMORPHIC_SIZE: usize = 256;

const ANAM_LINES: &[(&[u8], f32, f32)] = &[(b"UP", -0.74, 0.20), (b"WHOLE", 0.74, 0.16)];

/// World-space square bounds on the table (`y = 0`) that enclose the mirror
/// foot and the entire anamorphic smear.
#[derive(Debug, Clone, Copy)]
pub(super) struct TableBounds {
    pub(super) x_min: f64,
    pub(super) z_min: f64,
    pub(super) span: f64,
}

/// Evaluates the procedural test card (`UP` / `WHOLE`, corner squares, ring,
/// and star) at normalised artwork coordinates `(u, v) ∈ [0, 1]²`.
#[inline(never)]
pub(super) fn sample_anamorphic_artwork(u: f32, v: f32) -> [u8; 3] {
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

/// Bilinearly samples an `n × n` RGBA table buffer at continuous pixel
/// coordinates `(fx, fy)` (where pixel centres sit at `i + 0.5`).
#[inline(never)]
pub(super) fn sample_table_bilinear(table_buf: &[u8], n: usize, fx: f64, fy: f64) -> [u8; 3] {
    let max_c = (n - 1) as f64;
    let cx = float::clamp_f64(fx - 0.5, 0.0, max_c);
    let cy = float::clamp_f64(fy - 0.5, 0.0, max_c);
    let x0 = cx as usize;
    let y0 = cy as usize;
    let x1 = (x0 + 1).min(n - 1);
    let y1 = (y0 + 1).min(n - 1);
    let tx = (cx - x0 as f64) as f32;
    let ty = (cy - y0 as f64) as f32;
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;
    let read = |x: usize, y: usize| -> [u8; 3] {
        match table_buf.get((y * n + x) * 4..).and_then(|s| s.get(..3)) {
            Some(s) => [s[0], s[1], s[2]],
            None => [56, 64, 77],
        }
    };
    let c00 = read(x0, y0);
    let c10 = read(x1, y0);
    let c01 = read(x0, y1);
    let c11 = read(x1, y1);
    let mix = |i: usize| -> u8 {
        (c00[i] as f32 * w00
            + c10[i] as f32 * w10
            + c01[i] as f32 * w01
            + c11[i] as f32 * w11
            + 0.5)
            .clamp(0.0, 255.0) as u8
    };
    [mix(0), mix(1), mix(2)]
}
