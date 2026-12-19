//! Symmetric `f64` geometric multigrid V-cycle preconditioner with reusable
//! level scratch buffers.

use alloc::vec::Vec;

use super::mg_level::MgLevel;

/// Exact symmetric `f64` V-cycle preconditioner with reusable scratch buffers.
pub(super) fn v_cycle(
    levels: &[MgLevel],
    depth: usize,
    rhs: &[f64],
    x: &mut [f64],
    r_bufs: &mut [Vec<f64>],
    e_bufs: &mut [Vec<f64>],
) {
    let lvl = &levels[depth];
    if depth + 1 == levels.len() {
        lvl.smooth_rb(rhs, x, 10, false);
        lvl.smooth_rb(rhs, x, 10, true);
        return;
    }

    lvl.smooth_rb(rhs, x, 1, false);

    let coarse = &levels[depth + 1];
    let cnx = coarse.nx;
    let nx = lvl.nx;
    let ny = lvl.ny;

    let (r_head, r_tail) = r_bufs.split_at_mut(1);
    let (e_head, e_tail) = e_bufs.split_at_mut(1);
    let r_c = &mut r_head[0];
    let e_c = &mut e_head[0];
    r_c.fill(0.0);
    e_c.fill(0.0);

    for r in 0..ny {
        let row = r * nx;
        let crow = (r >> 1) * cnx;
        if r > 0 && r + 1 < ny {
            if !lvl.fixed[row] {
                let ax = lvl.diag[row] * x[row]
                    - lvl.ce[row] * x[row + 1]
                    - lvl.cs[row] * x[row - nx]
                    - lvl.cn[row] * x[row + nx];
                r_c[crow] += rhs[row] - ax;
            }
            if let Some((gx, gy, d, _)) = (r >= 2 && r + 2 < ny)
                .then_some(lvl.uniform_interior)
                .flatten()
            {
                let i1 = row + 1;
                if !lvl.fixed[i1] {
                    r_c[crow] += rhs[i1] - lvl.apply_cell(i1, nx, x);
                }
                for c in 2..(nx - 2) {
                    let i = row + c;
                    let ax = d * x[i] - gx * (x[i - 1] + x[i + 1]) - gy * (x[i - nx] + x[i + nx]);
                    r_c[crow + (c >> 1)] += rhs[i] - ax;
                }
                let ip = row + nx - 2;
                if !lvl.fixed[ip] {
                    r_c[crow + ((nx - 2) >> 1)] += rhs[ip] - lvl.apply_cell(ip, nx, x);
                }
            } else {
                for c in 1..(nx - 1) {
                    let i = row + c;
                    if !lvl.fixed[i] {
                        r_c[crow + (c >> 1)] += rhs[i] - lvl.apply_cell(i, nx, x);
                    }
                }
            }
            let il = row + nx - 1;
            if !lvl.fixed[il] {
                let ax = lvl.diag[il] * x[il]
                    - lvl.cw[il] * x[il - 1]
                    - lvl.cs[il] * x[il - nx]
                    - lvl.cn[il] * x[il + nx];
                r_c[crow + ((nx - 1) >> 1)] += rhs[il] - ax;
            }
        } else {
            for c in 0..nx {
                let i = row + c;
                if lvl.fixed[i] {
                    continue;
                }
                let mut ax = lvl.diag[i] * x[i];
                if c > 0 {
                    ax -= lvl.cw[i] * x[i - 1];
                }
                if c + 1 < nx {
                    ax -= lvl.ce[i] * x[i + 1];
                }
                if r > 0 {
                    ax -= lvl.cs[i] * x[i - nx];
                }
                if r + 1 < ny {
                    ax -= lvl.cn[i] * x[i + nx];
                }
                r_c[crow + (c >> 1)] += rhs[i] - ax;
            }
        }
    }

    v_cycle(levels, depth + 1, r_c, e_c, r_tail, e_tail);

    for r in 0..ny {
        let row = r * nx;
        let crow = (r >> 1) * cnx;
        for c in 0..nx {
            let i = row + c;
            if !lvl.fixed[i] {
                x[i] += e_c[crow + (c >> 1)];
            }
        }
    }

    lvl.smooth_rb(rhs, x, 1, true);
}
