//! 2D geometric multigrid V-cycle and neighbour averaging helpers for [`super::LaplaceGrid2d`].

use alloc::vec;
use alloc::vec::Vec;

/// Reusable coarse-grid storage for zero-allocation 2D multigrid V-cycles.
#[derive(Debug, Clone)]
pub(super) struct MultigridLevel2d {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) u: Vec<f64>,
    pub(super) rhs: Vec<f64>,
    pub(super) res: Vec<f64>,
    pub(super) fixed: Vec<u8>,
}

pub(super) fn build_mg_levels_2d(mut w: usize, mut h: usize) -> Vec<MultigridLevel2d> {
    let mut levels = Vec::new();
    while w >= 8 && h >= 8 {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
        let len = w * h;
        levels.push(MultigridLevel2d {
            width: w,
            height: h,
            u: vec![0.0; len],
            rhs: vec![0.0; len],
            res: vec![0.0; len],
            fixed: vec![0; len],
        });
    }
    levels
}

#[inline(never)]
pub(super) fn neighbour_avg_2d(u: &[f64], w: usize, h: usize, x: usize, y: usize) -> f64 {
    let i = y * w + x;
    if x > 0 && x + 1 < w && y > 0 && y + 1 < h {
        return 0.25 * (u[i - 1] + u[i + 1] + u[i - w] + u[i + w]);
    }
    let mut sum = 0.0;
    let mut count = 0.0;
    if x > 0 {
        sum += u[i - 1];
        count += 1.0;
    }
    if x + 1 < w {
        sum += u[i + 1];
        count += 1.0;
    }
    if y > 0 {
        sum += u[i - w];
        count += 1.0;
    }
    if y + 1 < h {
        sum += u[i + w];
        count += 1.0;
    }
    sum / count
}

#[inline(never)]
pub(super) fn rb_gs_2d_with_rhs(u: &mut [f64], rhs: &[f64], fixed: &[u8], w: usize, h: usize) {
    for colour in 0..2usize {
        for y in 0..h {
            let row = y * w;
            let mut x = (y + colour) & 1;
            let inner_y = y > 0 && y + 1 < h;
            while x < w {
                let i = row + x;
                if fixed[i] == 0 {
                    let avg = if inner_y && x > 0 && x + 1 < w {
                        0.25 * (u[i - 1] + u[i + 1] + u[i - w] + u[i + w])
                    } else {
                        neighbour_avg_2d(u, w, h, x, y)
                    };
                    u[i] = avg + rhs[i];
                }
                x += 2;
            }
        }
    }
}

#[inline(never)]
pub(super) fn compute_residual_2d_zero_rhs(
    u: &[f64],
    fixed: &[u8],
    w: usize,
    h: usize,
    out_r: &mut [f64],
) {
    for y in 0..h {
        let row = y * w;
        let inner_y = y > 0 && y + 1 < h;
        for x in 0..w {
            let i = row + x;
            out_r[i] = if fixed[i] != 0 {
                0.0
            } else {
                let avg = if inner_y && x > 0 && x + 1 < w {
                    0.25 * (u[i - 1] + u[i + 1] + u[i - w] + u[i + w])
                } else {
                    neighbour_avg_2d(u, w, h, x, y)
                };
                avg - u[i]
            };
        }
    }
}

pub(super) fn compute_residual_2d_with_rhs(
    u: &[f64],
    rhs: &[f64],
    fixed: &[u8],
    w: usize,
    h: usize,
    out_r: &mut [f64],
) {
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let i = row + x;
            if fixed[i] != 0 {
                out_r[i] = 0.0;
            } else {
                out_r[i] = rhs[i] + neighbour_avg_2d(u, w, h, x, y) - u[i];
            }
        }
    }
}

#[inline(never)]
pub(super) fn restrict_2d(
    fine_r: &[f64],
    fine_fixed: &[u8],
    fw: usize,
    fh: usize,
    coarse: &mut MultigridLevel2d,
) {
    let cw = coarse.width;
    let ch = coarse.height;
    coarse.u.fill(0.0);

    for cy in 0..ch {
        let fy0 = cy * 2;
        let fy1 = (fy0 + 1).min(fh - 1);
        for cx in 0..cw {
            let fx0 = cx * 2;
            let fx1 = (fx0 + 1).min(fw - 1);
            let ci = cy * cw + cx;

            let i00 = fy0 * fw + fx0;
            let i10 = fy0 * fw + fx1;
            let i01 = fy1 * fw + fx0;
            let i11 = fy1 * fw + fx1;

            // If any fine cell in the 2x2 block is fixed (including top/bottom
            // electrodes on even grid sizes), pin the coarse correction to 0.
            if (fine_fixed[i00] | fine_fixed[i10] | fine_fixed[i01] | fine_fixed[i11]) != 0 {
                coarse.fixed[ci] = 1;
                coarse.rhs[ci] = 0.0;
                continue;
            }

            coarse.fixed[ci] = 0;
            // Cell-centered 2x2 average scaled by 4 for the 2x coarse spacing (2h)^2 = 4 h^2.
            coarse.rhs[ci] = fine_r[i00] + fine_r[i10] + fine_r[i01] + fine_r[i11];
        }
    }
}

#[inline(never)]
pub(super) fn prolongate_add_2d(
    coarse: &MultigridLevel2d,
    fine_fixed: &[u8],
    fw: usize,
    fh: usize,
    fine_u: &mut [f64],
) {
    let cw = coarse.width;
    let ch = coarse.height;
    for fy in 0..fh {
        let cy = (fy / 2).min(ch - 1);
        let cy_nbr = if (fy & 1) == 0 {
            cy.saturating_sub(1)
        } else {
            (cy + 1).min(ch - 1)
        };
        let row = fy * fw;
        let crow_a = cy * cw;
        let crow_b = cy_nbr * cw;
        for fx in 0..fw {
            let fi = row + fx;
            if fine_fixed[fi] != 0 {
                continue;
            }
            let cx = (fx / 2).min(cw - 1);
            let cx_nbr = if (fx & 1) == 0 {
                cx.saturating_sub(1)
            } else {
                (cx + 1).min(cw - 1)
            };
            // Standard cell-centered bilinear weights: 9/16, 3/16, 3/16, 1/16
            let corr = 0.0625
                * (9.0 * coarse.u[crow_a + cx]
                    + 3.0 * coarse.u[crow_a + cx_nbr]
                    + 3.0 * coarse.u[crow_b + cx]
                    + coarse.u[crow_b + cx_nbr]);
            fine_u[fi] += corr;
        }
    }
}

pub(super) fn mg_solve_coarse_2d(levels: &mut [MultigridLevel2d], depth: usize) {
    let is_coarsest = depth + 1 >= levels.len();
    if is_coarsest {
        let lvl = &mut levels[depth];
        for _ in 0..24 {
            rb_gs_2d_with_rhs(&mut lvl.u, &lvl.rhs, &lvl.fixed, lvl.width, lvl.height);
        }
        return;
    }

    // Pre-smooth current level (V(2,2) cycle)
    {
        let lvl = &mut levels[depth];
        rb_gs_2d_with_rhs(&mut lvl.u, &lvl.rhs, &lvl.fixed, lvl.width, lvl.height);
        rb_gs_2d_with_rhs(&mut lvl.u, &lvl.rhs, &lvl.fixed, lvl.width, lvl.height);
    }

    // Compute residual at `depth` into its pre-allocated buffer and restrict into `depth + 1`
    let (head, tail) = levels.split_at_mut(depth + 1);
    let curr = &mut head[depth];
    let next = &mut tail[0];
    compute_residual_2d_with_rhs(
        &curr.u,
        &curr.rhs,
        &curr.fixed,
        curr.width,
        curr.height,
        &mut curr.res,
    );
    restrict_2d(&curr.res, &curr.fixed, curr.width, curr.height, next);

    // Solve next coarser level
    mg_solve_coarse_2d(levels, depth + 1);

    // Prolongate correction back to `depth`
    {
        let (head, tail) = levels.split_at_mut(depth + 1);
        let curr = &mut head[depth];
        let next = &tail[0];
        prolongate_add_2d(next, &curr.fixed, curr.width, curr.height, &mut curr.u);
    }

    // Post-smooth current level
    {
        let lvl = &mut levels[depth];
        rb_gs_2d_with_rhs(&mut lvl.u, &lvl.rhs, &lvl.fixed, lvl.width, lvl.height);
        rb_gs_2d_with_rhs(&mut lvl.u, &lvl.rhs, &lvl.fixed, lvl.width, lvl.height);
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn rb_sor_2d_fast(
    u: &mut [f64],
    fixed: &[u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    omega: f64,
) {
    let ix0 = x0.max(1);
    let ix1 = x1.min(w - 1);
    let iy0 = y0.max(1);
    let iy1 = y1.min(h - 1);

    for colour in 0..2usize {
        for y in iy0..iy1 {
            let row = y * w;
            let mut x = ix0 + ((ix0 + y + colour) & 1);
            while x < ix1 {
                let i = row + x;
                if fixed[i] == 0 {
                    let target = 0.25 * (u[i - 1] + u[i + 1] + u[i - w] + u[i + w]);
                    u[i] += omega * (target - u[i]);
                }
                x += 2;
            }
        }
        for &y in &[0usize, h - 1] {
            if y >= y0 && y < y1 {
                let row = y * w;
                let mut x = x0 + ((x0 + y + colour) & 1);
                while x < x1 {
                    let i = row + x;
                    if fixed[i] == 0 {
                        u[i] += omega * (neighbour_avg_2d(u, w, h, x, y) - u[i]);
                    }
                    x += 2;
                }
            }
        }
        for &x in &[0usize, w - 1] {
            if x >= x0 && x < x1 {
                for y in iy0..iy1 {
                    if ((x + y + colour) & 1) == 0 {
                        let i = y * w + x;
                        if fixed[i] == 0 {
                            u[i] += omega * (neighbour_avg_2d(u, w, h, x, y) - u[i]);
                        }
                    }
                }
            }
        }
    }
}
