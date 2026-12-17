//! Grid-transfer and coarsening helpers for the 3D geometric multigrid
//! preconditioner in [`super::multigrid3d`].

use alloc::vec;
use alloc::vec::Vec;

use super::multigrid3d::assemble_laplace_3d_system;

/// 1D cell-centered trilinear interpolation weights mapping a fine index to up
/// to two coarse indices; shared by [`prolong_3d`] and [`restrict_3d`] so
/// restriction is the exact scaled transpose of prolongation.
#[derive(Debug, Clone, Copy)]
pub(super) struct AxisInterp {
    pub(super) c0: usize,
    pub(super) w0: f64,
    pub(super) c1: usize,
    pub(super) w1: f64,
}

/// One level of the 3D geometric multigrid hierarchy.
pub(super) struct MgLevel3d {
    pub(super) dims: [usize; 3],
    pub(super) fixed: Vec<u8>,
    pub(super) diag: Vec<f64>,
    pub(super) inv_diag: Vec<f64>,
    pub(super) plus: [Vec<f64>; 3],
    pub(super) interp: [Vec<AxisInterp>; 3],
    pub(super) restrict_scale: f64,
}

/// Precomputes 1D clamped cell-centered interpolation weights (`0.75`/`0.25`)
/// along an axis of length `nf` coarsened to `nc`.
pub(super) fn build_axis_interp_3d(nf: usize, nc: usize) -> Vec<AxisInterp> {
    if nf <= 1 || nc <= 1 {
        return vec![
            AxisInterp {
                c0: 0,
                w0: 1.0,
                c1: 0,
                w1: 0.0,
            };
            nf
        ];
    }
    let mut out = Vec::with_capacity(nf);
    for i in 0..nf {
        let parent = (i / 2).min(nc - 1);
        let (c1, w0, w1) = if i % 2 == 0 {
            if parent > 0 {
                (parent - 1, 0.75, 0.25)
            } else {
                (0, 1.0, 0.0)
            }
        } else if parent + 1 < nc {
            (parent + 1, 0.75, 0.25)
        } else {
            (parent, 1.0, 0.0)
        };
        out.push(AxisInterp {
            c0: parent,
            w0,
            c1,
            w1,
        });
    }
    out
}

/// Coarsens the Dirichlet `fixed` mask with Dirichlet priority: a coarse cell
/// is fixed whenever any of its up to `2 × 2 × 2` fine children is fixed.
pub(super) fn coarsen_fixed_3d(
    fine: &[u8],
    fine_dims: [usize; 3],
    coarse_dims: [usize; 3],
) -> Vec<u8> {
    let [fw, fh, fd] = fine_dims;
    let [cw, ch, cd] = coarse_dims;
    let mut out = vec![0u8; cw * ch * cd];
    for cz in 0..cd {
        let fz_lo = if fd > 1 { cz * 2 } else { 0 };
        let fz_hi = if fd > 1 { (fz_lo + 2).min(fd) } else { 1 };
        for cy in 0..ch {
            let fy_lo = if fh > 1 { cy * 2 } else { 0 };
            let fy_hi = if fh > 1 { (fy_lo + 2).min(fh) } else { 1 };
            for cx in 0..cw {
                let fx_lo = if fw > 1 { cx * 2 } else { 0 };
                let fx_hi = if fw > 1 { (fx_lo + 2).min(fw) } else { 1 };
                let mut is_fixed = 0u8;
                for fz in fz_lo..fz_hi {
                    for fy in fy_lo..fy_hi {
                        let base = fw * (fy + fh * fz);
                        for fx in fx_lo..fx_hi {
                            is_fixed |= fine[base + fx];
                        }
                    }
                }
                out[cx + cw * (cy + ch * cz)] = u8::from(is_fixed != 0);
            }
        }
    }
    out
}

/// Builds a coarse [`MgLevel3d`] stencil from its coarsened Dirichlet mask.
pub(super) fn assemble_coarse_level_3d(dims: [usize; 3], fixed: Vec<u8>) -> MgLevel3d {
    let [w, h, d] = dims;
    let zeros = vec![0.0; w * h * d];
    let sys = assemble_laplace_3d_system(w, h, d, &zeros, &fixed);
    let inv_diag = sys
        .diag
        .iter()
        .map(|&v| if v > 0.0 { 1.0 / v } else { 0.0 })
        .collect();
    MgLevel3d {
        dims,
        fixed,
        diag: sys.diag,
        inv_diag,
        plus: sys.plus,
        interp: [Vec::new(), Vec::new(), Vec::new()],
        restrict_scale: 1.0,
    }
}

/// Scaled-transpose full-weighting restriction `coarse_b = scale · Pᵀ · fine_res`.
pub(super) fn restrict_3d(
    fine: &MgLevel3d,
    coarse: &MgLevel3d,
    fine_res: &[f64],
    coarse_b: &mut [f64],
    row_buf: &mut [f64],
) {
    coarse_b.fill(0.0);
    let [fw, fh, fd] = fine.dims;
    let [cw, ch, _cd] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let rx = &mut row_buf[..cw];

    for (fz, &zk) in iz.iter().enumerate().take(fd) {
        for (fy, &yj) in iy.iter().enumerate().take(fh) {
            rx.fill(0.0);
            let f_row = &fine_res[fw * (fy + fh * fz)..fw * (fy + fh * fz) + fw];
            for (&v, &xi) in f_row.iter().zip(ix.iter()) {
                if v != 0.0 {
                    rx[xi.c0] += xi.w0 * v;
                    if xi.w1 != 0.0 {
                        rx[xi.c1] += xi.w1 * v;
                    }
                }
            }
            for &(cz, wz) in &[(zk.c0, zk.w0), (zk.c1, zk.w1)] {
                if wz == 0.0 {
                    continue;
                }
                for &(cy, wy) in &[(yj.c0, yj.w0), (yj.c1, yj.w1)] {
                    if wy == 0.0 {
                        continue;
                    }
                    let w = fine.restrict_scale * wy * wz;
                    let c_row = cw * (cy + ch * cz);
                    for (dst, &src) in coarse_b[c_row..c_row + cw].iter_mut().zip(rx.iter()) {
                        *dst += w * src;
                    }
                }
            }
        }
    }

    for (cb, &f) in coarse_b.iter_mut().zip(&coarse.fixed) {
        if f != 0 {
            *cb = 0.0;
        }
    }
}

/// Separable trilinear prolongation `fine_x += P · coarse_x` over free fine cells.
pub(super) fn prolong_3d(
    fine: &MgLevel3d,
    coarse: &MgLevel3d,
    coarse_x: &[f64],
    fine_x: &mut [f64],
    row_buf: &mut [f64],
) {
    let [fw, fh, fd] = fine.dims;
    let [cw, ch, _cd] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let cx = &mut row_buf[..cw];

    for (fz, &zk) in iz.iter().enumerate().take(fd) {
        for (fy, &yj) in iy.iter().enumerate().take(fh) {
            let r00 = cw * (yj.c0 + ch * zk.c0);
            let w00 = yj.w0 * zk.w0;
            for (dst, &src) in cx.iter_mut().zip(&coarse_x[r00..r00 + cw]) {
                *dst = w00 * src;
            }
            if yj.w1 != 0.0 {
                let r10 = cw * (yj.c1 + ch * zk.c0);
                let w10 = yj.w1 * zk.w0;
                for (dst, &src) in cx.iter_mut().zip(&coarse_x[r10..r10 + cw]) {
                    *dst += w10 * src;
                }
            }
            if zk.w1 != 0.0 {
                let r01 = cw * (yj.c0 + ch * zk.c1);
                let w01 = yj.w0 * zk.w1;
                for (dst, &src) in cx.iter_mut().zip(&coarse_x[r01..r01 + cw]) {
                    *dst += w01 * src;
                }
                if yj.w1 != 0.0 {
                    let r11 = cw * (yj.c1 + ch * zk.c1);
                    let w11 = yj.w1 * zk.w1;
                    for (dst, &src) in cx.iter_mut().zip(&coarse_x[r11..r11 + cw]) {
                        *dst += w11 * src;
                    }
                }
            }
            let f_off = fw * (fy + fh * fz);
            for ((fv, &fix), &xi) in fine_x[f_off..f_off + fw]
                .iter_mut()
                .zip(&fine.fixed[f_off..f_off + fw])
                .zip(ix.iter())
            {
                if fix == 0 {
                    *fv += xi.w0 * cx[xi.c0] + if xi.w1 != 0.0 { xi.w1 * cx[xi.c1] } else { 0.0 };
                }
            }
        }
    }
}
