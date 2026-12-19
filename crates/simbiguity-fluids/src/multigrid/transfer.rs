//! Separable trilinear prolongation and scaled-transpose restriction operators
//! between adjacent multigrid levels.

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
    let [fnx, fny, fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let uniform = fine.uniform_interior;
    let cx = &mut row_buf[..cnx];

    for (fk, &zk) in iz.iter().enumerate().take(fnz) {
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
            let f_row = &mut fine_x[f_off..f_off + fnx];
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
