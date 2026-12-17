//! Deterministic central-difference 2D gradient and first-order upwind advection
//! kernels.

use crate::simd::F64x2;

use super::{checked_grid_len, edge_left, edge_right, row_neighbors, EdgeMode, Halo};

/// Central-difference 2D gradient `(df/dx, df/dy)` with cell spacing `1 / inv_dx`.
///
/// Under [`EdgeMode::Clamp`], boundary cells use one-sided differences with
/// stride `inv_dx` and interior cells use centered differences with stride
/// `0.5 * inv_dx`; under [`EdgeMode::Periodic`], every cell wraps and uses
/// `0.5 * inv_dx`.
pub fn gradient_2d(
    src: &[f64],
    grad_x: &mut [f64],
    grad_y: &mut [f64],
    width: usize,
    height: usize,
    inv_dx: f64,
    halo: Halo,
) {
    if !super::HAS_HW_SIMD {
        gradient_2d_scalar(src, grad_x, grad_y, width, height, inv_dx, halo);
        return;
    }
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || grad_x.len() < n || grad_y.len() < n {
        return;
    }

    let half_inv_dx = 0.5 * inv_dx;
    let half_inv_dx_v = F64x2::splat(half_inv_dx);

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let y_scale = if height == 1 {
            0.0
        } else if halo.y == EdgeMode::Clamp && (y == 0 || y + 1 == height) {
            inv_dx
        } else {
            half_inv_dx
        };
        let y_scale_v = F64x2::splat(y_scale);

        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let gx = &mut grad_x[row..row + width];
        let gy = &mut grad_y[row..row + width];

        if width == 1 {
            gx[0] = 0.0;
            gy[0] = (dn[0] - up[0]) * y_scale;
            continue;
        }

        let last = width - 1;
        gx[0] = match halo.x {
            EdgeMode::Clamp => (cur[1] - cur[0]) * inv_dx,
            EdgeMode::Periodic => (cur[1] - cur[last]) * half_inv_dx,
        };
        gy[0] = (dn[0] - up[0]) * y_scale;

        let inner = width - 2;
        let simd_len = inner & !1;
        if simd_len > 0 {
            let cur_l = &cur[0..simd_len];
            let cur_r = &cur[2..2 + simd_len];
            let up_c = &up[1..1 + simd_len];
            let dn_c = &dn[1..1 + simd_len];
            let gx_c = &mut gx[1..1 + simd_len];
            let gy_c = &mut gy[1..1 + simd_len];

            let mut i = 0;
            while i + 2 <= simd_len {
                let l = F64x2::from_array([cur_l[i], cur_l[i + 1]]);
                let r = F64x2::from_array([cur_r[i], cur_r[i + 1]]);
                let u = F64x2::from_array([up_c[i], up_c[i + 1]]);
                let d = F64x2::from_array([dn_c[i], dn_c[i + 1]]);
                let [gx0, gx1] = ((r - l) * half_inv_dx_v).to_array();
                let [gy0, gy1] = ((d - u) * y_scale_v).to_array();
                gx_c[i] = gx0;
                gx_c[i + 1] = gx1;
                gy_c[i] = gy0;
                gy_c[i + 1] = gy1;
                i += 2;
            }
        }

        if simd_len < inner {
            let x = 1 + simd_len;
            gx[x] = (cur[x + 1] - cur[x - 1]) * half_inv_dx;
            gy[x] = (dn[x] - up[x]) * y_scale;
        }

        gx[last] = match halo.x {
            EdgeMode::Clamp => (cur[last] - cur[last - 1]) * inv_dx,
            EdgeMode::Periodic => (cur[0] - cur[last - 1]) * half_inv_dx,
        };
        gy[last] = (dn[last] - up[last]) * y_scale;
    }
}

/// Scalar reference twin of [`gradient_2d`].
pub fn gradient_2d_scalar(
    src: &[f64],
    grad_x: &mut [f64],
    grad_y: &mut [f64],
    width: usize,
    height: usize,
    inv_dx: f64,
    halo: Halo,
) {
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || grad_x.len() < n || grad_y.len() < n {
        return;
    }

    let half_inv_dx = 0.5 * inv_dx;
    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let y_scale = if height == 1 {
            0.0
        } else if halo.y == EdgeMode::Clamp && (y == 0 || y + 1 == height) {
            inv_dx
        } else {
            half_inv_dx
        };

        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let gx = &mut grad_x[row..row + width];
        let gy = &mut grad_y[row..row + width];

        for x in 0..width {
            gx[x] = if width == 1 {
                0.0
            } else if x == 0 {
                match halo.x {
                    EdgeMode::Clamp => (cur[1] - cur[0]) * inv_dx,
                    EdgeMode::Periodic => (cur[1] - cur[width - 1]) * half_inv_dx,
                }
            } else if x + 1 == width {
                match halo.x {
                    EdgeMode::Clamp => (cur[x] - cur[x - 1]) * inv_dx,
                    EdgeMode::Periodic => (cur[0] - cur[x - 1]) * half_inv_dx,
                }
            } else {
                (cur[x + 1] - cur[x - 1]) * half_inv_dx
            };
            gy[x] = (dn[x] - up[x]) * y_scale;
        }
    }
}

/// Two-lane SIMD first-order upwind spatial derivatives `(dc/dx, dc/dy)` for
/// velocity `(vx, vy)`, bit-identical to branching `if v >= 0 { (c - prev) * inv_dx } else { (next - c) * inv_dx }`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub fn upwind_grad_2d_x2(
    c: F64x2,
    l: F64x2,
    r: F64x2,
    u: F64x2,
    d: F64x2,
    vx: F64x2,
    vy: F64x2,
    inv_dx: F64x2,
) -> (F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let dx = F64x2::select(vx.ge(zero), (c - l) * inv_dx, (r - c) * inv_dx);
    let dy = F64x2::select(vy.ge(zero), (c - u) * inv_dx, (d - c) * inv_dx);
    (dx, dy)
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn upwind_cell_scalar(
    c: f64,
    l: f64,
    r: f64,
    u: f64,
    d: f64,
    vx: f64,
    vy: f64,
    dt: f64,
    inv_dx: f64,
    diff_coeff: f64,
    has_diff: bool,
) -> f64 {
    let gx = if vx >= 0.0 {
        (c - l) * inv_dx
    } else {
        (r - c) * inv_dx
    };
    let gy = if vy >= 0.0 {
        (c - u) * inv_dx
    } else {
        (d - c) * inv_dx
    };
    let adv = c - dt * (vx * gx + vy * gy);
    if has_diff {
        adv + diff_coeff * (l + r + u + d - 4.0 * c)
    } else {
        adv
    }
}

/// First-order explicit 2D upwind advection
/// `out = c - dt * (vx * dc/dx + vy * dc/dy)` with boundary policy `halo`.
#[allow(clippy::too_many_arguments)]
pub fn upwind_advect_2d(
    src: &[f64],
    vx: &[f64],
    vy: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    dt: f64,
    inv_dx: f64,
    halo: Halo,
) {
    upwind_advect_diffuse_2d(src, vx, vy, out, width, height, dt, inv_dx, 0.0, halo);
}

/// Scalar reference twin of [`upwind_advect_2d`].
#[allow(clippy::too_many_arguments)]
pub fn upwind_advect_2d_scalar(
    src: &[f64],
    vx: &[f64],
    vy: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    dt: f64,
    inv_dx: f64,
    halo: Halo,
) {
    upwind_advect_diffuse_2d_scalar(src, vx, vy, out, width, height, dt, inv_dx, 0.0, halo);
}

/// Fused first-order 2D upwind advection + 5-point diffusion:
/// `out = c - dt * (vx * dc/dx + vy * dc/dy) + diff_coeff * (l + r + u + d - 4 * c)`.
///
/// When `diff_coeff == 0.0`, omits the diffusion term completely so results
/// match pure upwind advection bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn upwind_advect_diffuse_2d(
    src: &[f64],
    vx: &[f64],
    vy: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    dt: f64,
    inv_dx: f64,
    diff_coeff: f64,
    halo: Halo,
) {
    if !super::HAS_HW_SIMD {
        upwind_advect_diffuse_2d_scalar(
            src, vx, vy, out, width, height, dt, inv_dx, diff_coeff, halo,
        );
        return;
    }
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || vx.len() < n || vy.len() < n || out.len() < n {
        return;
    }

    let has_diff = diff_coeff != 0.0;
    let dtv = F64x2::splat(dt);
    let inv_dx_v = F64x2::splat(inv_dx);
    let diff_v = F64x2::splat(diff_coeff);
    let four = F64x2::splat(4.0);

    if width == 1 {
        for y in 0..height {
            let (y_up, y_dn) = row_neighbors(y, height, halo.y);
            let c = src[y];
            out[y] = upwind_cell_scalar(
                c, c, c, src[y_up], src[y_dn], vx[y], vy[y], dt, inv_dx, diff_coeff, has_diff,
            );
        }
        return;
    }

    let inner = width - 2;
    let simd_len = inner & !1;
    let last = width - 1;

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let vx_r = &vx[row..row + width];
        let vy_r = &vy[row..row + width];
        let dst = &mut out[row..row + width];

        dst[0] = upwind_cell_scalar(
            cur[0],
            edge_left(cur, width, halo.x),
            cur[1],
            up[0],
            dn[0],
            vx_r[0],
            vy_r[0],
            dt,
            inv_dx,
            diff_coeff,
            has_diff,
        );

        if simd_len > 0 {
            let cur_l = &cur[0..simd_len];
            let cur_c = &cur[1..1 + simd_len];
            let cur_r = &cur[2..2 + simd_len];
            let up_c = &up[1..1 + simd_len];
            let dn_c = &dn[1..1 + simd_len];
            let vx_c = &vx_r[1..1 + simd_len];
            let vy_c = &vy_r[1..1 + simd_len];
            let dst_c = &mut dst[1..1 + simd_len];

            let mut i = 0;
            while i + 2 <= simd_len {
                let c = F64x2::from_array([cur_c[i], cur_c[i + 1]]);
                let l = F64x2::from_array([cur_l[i], cur_l[i + 1]]);
                let r = F64x2::from_array([cur_r[i], cur_r[i + 1]]);
                let u = F64x2::from_array([up_c[i], up_c[i + 1]]);
                let d = F64x2::from_array([dn_c[i], dn_c[i + 1]]);
                let vxv = F64x2::from_array([vx_c[i], vx_c[i + 1]]);
                let vyv = F64x2::from_array([vy_c[i], vy_c[i + 1]]);
                let (gx, gy) = upwind_grad_2d_x2(c, l, r, u, d, vxv, vyv, inv_dx_v);
                let adv = c - dtv * (vxv * gx + vyv * gy);
                let val = if has_diff {
                    adv + diff_v * (l + r + u + d - four * c)
                } else {
                    adv
                };
                let [o0, o1] = val.to_array();
                dst_c[i] = o0;
                dst_c[i + 1] = o1;
                i += 2;
            }
        }

        if simd_len < inner {
            let x = 1 + simd_len;
            dst[x] = upwind_cell_scalar(
                cur[x],
                cur[x - 1],
                cur[x + 1],
                up[x],
                dn[x],
                vx_r[x],
                vy_r[x],
                dt,
                inv_dx,
                diff_coeff,
                has_diff,
            );
        }

        dst[last] = upwind_cell_scalar(
            cur[last],
            cur[last - 1],
            edge_right(cur, width, halo.x),
            up[last],
            dn[last],
            vx_r[last],
            vy_r[last],
            dt,
            inv_dx,
            diff_coeff,
            has_diff,
        );
    }
}

/// Scalar reference twin of [`upwind_advect_diffuse_2d`].
#[allow(clippy::too_many_arguments)]
pub fn upwind_advect_diffuse_2d_scalar(
    src: &[f64],
    vx: &[f64],
    vy: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    dt: f64,
    inv_dx: f64,
    diff_coeff: f64,
    halo: Halo,
) {
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || vx.len() < n || vy.len() < n || out.len() < n {
        return;
    }
    let has_diff = diff_coeff != 0.0;

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let vx_r = &vx[row..row + width];
        let vy_r = &vy[row..row + width];
        let dst = &mut out[row..row + width];

        for x in 0..width {
            let l = if x > 0 {
                cur[x - 1]
            } else {
                edge_left(cur, width, halo.x)
            };
            let r = if x + 1 < width {
                cur[x + 1]
            } else {
                edge_right(cur, width, halo.x)
            };
            dst[x] = upwind_cell_scalar(
                cur[x], l, r, up[x], dn[x], vx_r[x], vy_r[x], dt, inv_dx, diff_coeff, has_diff,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// Verifies `gradient_2d`, `upwind_grad_2d_x2`, `upwind_advect_2d`, and
    /// `upwind_advect_diffuse_2d` match their scalar twins bit-for-bit across
    /// mixed-sign velocities, degenerate widths/heights, and both halo modes.
    #[test]
    fn gradient_and_upwind_kernels_match_scalar_bit_for_bit() {
        let halos = [
            Halo::CLAMP,
            Halo::PERIODIC,
            Halo::new(EdgeMode::Periodic, EdgeMode::Clamp),
        ];
        for halo in halos {
            for (w, h) in [(1, 1), (1, 4), (4, 1), (2, 3), (5, 4), (8, 5)] {
                let n = w * h;
                let src: alloc::vec::Vec<f64> = (0..n).map(|i| (i as f64) * 0.21 - 1.3).collect();
                let vx: alloc::vec::Vec<f64> = (0..n)
                    .map(|i| if i % 2 == 0 { 1.25 } else { -0.75 })
                    .collect();
                let vy: alloc::vec::Vec<f64> = (0..n)
                    .map(|i| if i % 3 == 0 { -0.5 } else { 0.9 })
                    .collect();

                let mut gx_s = vec![0.0; n];
                let mut gy_s = vec![0.0; n];
                let mut gx_r = vec![0.0; n];
                let mut gy_r = vec![0.0; n];
                gradient_2d(&src, &mut gx_s, &mut gy_s, w, h, 0.5, halo);
                gradient_2d_scalar(&src, &mut gx_r, &mut gy_r, w, h, 0.5, halo);
                assert!(gx_s
                    .iter()
                    .zip(&gx_r)
                    .chain(gy_s.iter().zip(&gy_r))
                    .all(|(a, b)| a.to_bits() == b.to_bits()));

                let mut out_s = vec![0.0; n];
                let mut out_r = vec![0.0; n];
                upwind_advect_2d(&src, &vx, &vy, &mut out_s, w, h, 0.05, 0.5, halo);
                upwind_advect_2d_scalar(&src, &vx, &vy, &mut out_r, w, h, 0.05, 0.5, halo);
                assert!(out_s
                    .iter()
                    .zip(&out_r)
                    .all(|(a, b)| a.to_bits() == b.to_bits()));

                upwind_advect_diffuse_2d(&src, &vx, &vy, &mut out_s, w, h, 0.05, 0.5, 0.08, halo);
                upwind_advect_diffuse_2d_scalar(
                    &src, &vx, &vy, &mut out_r, w, h, 0.05, 0.5, 0.08, halo,
                );
                assert!(out_s
                    .iter()
                    .zip(&out_r)
                    .all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }

        // Direct test of `upwind_grad_2d_x2` across opposite velocity signs per lane.
        let (dx, dy) = upwind_grad_2d_x2(
            F64x2::new(5.0, 5.0),
            F64x2::new(2.0, 2.0),
            F64x2::new(9.0, 9.0),
            F64x2::new(1.0, 1.0),
            F64x2::new(11.0, 11.0),
            F64x2::new(1.0, -1.0),
            F64x2::new(-1.0, 0.0),
            F64x2::splat(0.5),
        );
        assert_eq!(dx.to_array(), [1.5, 2.0]);
        assert_eq!(dy.to_array(), [3.0, 2.0]);
    }
}
