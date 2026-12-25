//! Separable trilinear prolongation and scaled-transpose restriction operators
//! between adjacent multigrid levels.

use alloc::vec;
use core::ops::Range;

use simbiguity_core::parallel::{parallel_for_chunks_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use super::MgLevel;

/// Full-weighting restriction `coarse_b = scale · Pᵀ · fine_res`, computed
/// separably row-by-row so it is the exact transpose of [`prolong`].
#[inline(never)]
pub(super) fn restrict(
    fine: &MgLevel,
    coarse: &MgLevel,
    fine_res: &[f64],
    coarse_b: &mut [f64],
    row_buf: &mut [f64],
) {
    coarse_b.fill(0.0);
    let [fnx, fny, fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let scale = fine.restrict_scale;
    let rx = &mut row_buf[..cnx];

    for (fk, &zk) in iz.iter().enumerate().take(fnz) {
        for (fj, &yj) in iy.iter().enumerate().take(fny) {
            rx.fill(0.0);
            let f_row = &fine_res[fnx * (fj + fny * fk)..fnx * (fj + fny * fk) + fnx];
            for (&v, &xi) in f_row.iter().zip(ix.iter()) {
                if v != 0.0 {
                    rx[xi.c0] += xi.w0 * v;
                    if xi.w1 != 0.0 {
                        rx[xi.c1] += xi.w1 * v;
                    }
                }
            }
            let z_pairs = [(zk.c0, zk.w0), (zk.c1, zk.w1)];
            let y_pairs = [(yj.c0, yj.w0), (yj.c1, yj.w1)];
            for &(ck, wz) in &z_pairs {
                if wz == 0.0 {
                    continue;
                }
                for &(cj, wy) in &y_pairs {
                    if wy == 0.0 {
                        continue;
                    }
                    let w = scale * wy * wz;
                    let c_row = cnx * (cj + cny * ck);
                    axpy_row(&mut coarse_b[c_row..c_row + cnx], rx, w);
                }
            }
        }
    }

    for (cb, &inv_d) in coarse_b.iter_mut().zip(&coarse.inv_diag) {
        if inv_d == 0.0 {
            *cb = 0.0;
        }
    }
}

/// Executor-driven twin of [`restrict`], gathering by disjoint coarse z-slabs
/// while visiting contributing fine planes `fk` in ascending order so every
/// coarse cell accumulates the exact same terms in the exact same order.
pub(super) fn restrict_on(
    exec: &dyn Executor,
    fine: &MgLevel,
    coarse: &MgLevel,
    fine_res: &[f64],
    coarse_b: &mut [f64],
    row_buf: &mut [f64],
) {
    let [cnx, cny, cnz] = coarse.dims;
    if exec.threads() <= 1 || cnz <= 1 {
        restrict(fine, coarse, fine_res, coarse_b, row_buf);
        return;
    }
    let cs2 = cnx * cny;
    let chunks = Chunks::for_len(cnz, 2);
    parallel_for_chunks_mut(
        exec,
        coarse_b,
        &chunks,
        cs2,
        fine.diag.len(),
        |_, ckr, dst| {
            restrict_coarse_range(fine, coarse, fine_res, dst, ckr);
        },
    );
}

/// Computes [`restrict`] for coarse z-planes `ck_range`, writing into `dst`.
fn restrict_coarse_range(
    fine: &MgLevel,
    coarse: &MgLevel,
    fine_res: &[f64],
    dst: &mut [f64],
    ck_range: Range<usize>,
) {
    dst.fill(0.0);
    let [fnx, fny, fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let scale = fine.restrict_scale;
    let cs2 = cnx * cny;
    let base_cell = ck_range.start * cs2;

    let mut stack_buf = [0.0f64; 128];
    let mut heap_buf = if cnx > stack_buf.len() {
        vec![0.0; cnx]
    } else {
        alloc::vec::Vec::new()
    };
    let rx: &mut [f64] = if cnx <= stack_buf.len() {
        &mut stack_buf[..cnx]
    } else {
        &mut heap_buf[..cnx]
    };

    for (fk, &zk) in iz.iter().enumerate().take(fnz) {
        let hit0 = zk.w0 != 0.0 && ck_range.contains(&zk.c0);
        let hit1 = zk.w1 != 0.0 && ck_range.contains(&zk.c1);
        if !hit0 && !hit1 {
            continue;
        }
        for (fj, &yj) in iy.iter().enumerate().take(fny) {
            rx.fill(0.0);
            let f_row = &fine_res[fnx * (fj + fny * fk)..fnx * (fj + fny * fk) + fnx];
            for (&v, &xi) in f_row.iter().zip(ix.iter()) {
                if v != 0.0 {
                    rx[xi.c0] += xi.w0 * v;
                    if xi.w1 != 0.0 {
                        rx[xi.c1] += xi.w1 * v;
                    }
                }
            }
            let z_pairs = [(zk.c0, zk.w0, hit0), (zk.c1, zk.w1, hit1)];
            let y_pairs = [(yj.c0, yj.w0), (yj.c1, yj.w1)];
            for &(ck, wz, hit) in &z_pairs {
                if !hit {
                    continue;
                }
                let local_ck = ck - ck_range.start;
                for &(cj, wy) in &y_pairs {
                    if wy == 0.0 {
                        continue;
                    }
                    let w = scale * wy * wz;
                    let c_row = cnx * (cj + cny * local_ck);
                    axpy_row(&mut dst[c_row..c_row + cnx], rx, w);
                }
            }
        }
    }

    let inv_slice = &coarse.inv_diag[base_cell..base_cell + dst.len()];
    for (cb, &inv_d) in dst.iter_mut().zip(inv_slice) {
        if inv_d == 0.0 {
            *cb = 0.0;
        }
    }
}

/// Trilinear prolongation `fine_x += P · coarse_x`, computed separably
/// row-by-row using the same 1D tables as [`restrict`].
#[inline(never)]
pub(super) fn prolong(
    fine: &MgLevel,
    coarse: &MgLevel,
    coarse_x: &[f64],
    fine_x: &mut [f64],
    row_buf: &mut [f64],
) {
    let cnx = coarse.dims[0];
    prolong_fine_range(
        fine,
        coarse,
        coarse_x,
        fine_x,
        0..fine.dims[2],
        &mut row_buf[..cnx],
    );
}

/// Executor-driven twin of [`prolong`], splitting `fine_x` into disjoint
/// z-slabs that match [`prolong`] bit for bit.
pub(super) fn prolong_on(
    exec: &dyn Executor,
    fine: &MgLevel,
    coarse: &MgLevel,
    coarse_x: &[f64],
    fine_x: &mut [f64],
    row_buf: &mut [f64],
) {
    let [fnx, fny, fnz] = fine.dims;
    let cnx = coarse.dims[0];
    if exec.threads() <= 1 || fnz <= 1 {
        prolong(fine, coarse, coarse_x, fine_x, row_buf);
        return;
    }
    let fs2 = fnx * fny;
    let chunks = Chunks::for_len(fnz, 4);
    parallel_for_chunks_mut(
        exec,
        fine_x,
        &chunks,
        fs2,
        fine.diag.len(),
        |_, fkr, dst| {
            let mut stack_buf = [0.0f64; 128];
            let mut heap_buf = if cnx > stack_buf.len() {
                vec![0.0; cnx]
            } else {
                alloc::vec::Vec::new()
            };
            let cx: &mut [f64] = if cnx <= stack_buf.len() {
                &mut stack_buf[..cnx]
            } else {
                &mut heap_buf[..cnx]
            };
            prolong_fine_range(fine, coarse, coarse_x, dst, fkr, cx);
        },
    );
}

/// Evaluates [`prolong`] over fine z-planes `fk_range`, updating `dst` in place.
fn prolong_fine_range(
    fine: &MgLevel,
    coarse: &MgLevel,
    coarse_x: &[f64],
    dst: &mut [f64],
    fk_range: Range<usize>,
    cx: &mut [f64],
) {
    let [fnx, fny, _fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let uniform = fine.uniform_interior;
    let base_cell = fk_range.start * fnx * fny;

    for fk in fk_range {
        let zk = iz[fk];
        for (fj, &yj) in iy.iter().enumerate().take(fny) {
            let r00 = cnx * (yj.c0 + cny * zk.c0);
            let w00 = yj.w0 * zk.w0;
            scale_row(cx, &coarse_x[r00..r00 + cnx], w00);
            if yj.w1 != 0.0 {
                let r10 = cnx * (yj.c1 + cny * zk.c0);
                axpy_row(cx, &coarse_x[r10..r10 + cnx], yj.w1 * zk.w0);
            }
            if zk.w1 != 0.0 {
                let r01 = cnx * (yj.c0 + cny * zk.c1);
                axpy_row(cx, &coarse_x[r01..r01 + cnx], yj.w0 * zk.w1);
                if yj.w1 != 0.0 {
                    let r11 = cnx * (yj.c1 + cny * zk.c1);
                    axpy_row(cx, &coarse_x[r11..r11 + cnx], yj.w1 * zk.w1);
                }
            }

            let f_off = fnx * (fj + fny * fk);
            let local_off = f_off - base_cell;
            let f_row = &mut dst[local_off..local_off + fnx];
            if uniform {
                for (fv, &xi) in f_row.iter_mut().zip(ix.iter()) {
                    let val =
                        xi.w0 * cx[xi.c0] + if xi.w1 != 0.0 { xi.w1 * cx[xi.c1] } else { 0.0 };
                    *fv += val;
                }
            } else {
                let inv_row = &fine.inv_diag[f_off..f_off + fnx];
                for ((fv, &inv_d), &xi) in f_row.iter_mut().zip(inv_row.iter()).zip(ix.iter()) {
                    if inv_d != 0.0 {
                        let val =
                            xi.w0 * cx[xi.c0] + if xi.w1 != 0.0 { xi.w1 * cx[xi.c1] } else { 0.0 };
                        *fv += val;
                    }
                }
            }
        }
    }
}

/// `dst[i] = w * src[i]`, vectorised with [`F64x2`].
fn scale_row(dst: &mut [f64], src: &[f64], w: f64) {
    let n = dst.len();
    let wv = F64x2::splat(w);
    let mut i = 0;
    while i + 2 <= n {
        (wv * F64x2::load(&src[i..])).store(&mut dst[i..i + 2]);
        i += 2;
    }
    while i < n {
        dst[i] = w * src[i];
        i += 1;
    }
}

/// `dst[i] += w * src[i]`, vectorised with [`F64x2`].
fn axpy_row(dst: &mut [f64], src: &[f64], w: f64) {
    let n = dst.len();
    let wv = F64x2::splat(w);
    let mut i = 0;
    while i + 2 <= n {
        let next = F64x2::load(&dst[i..]) + wv * F64x2::load(&src[i..]);
        next.store(&mut dst[i..i + 2]);
        i += 2;
    }
    while i < n {
        dst[i] += w * src[i];
        i += 1;
    }
}
