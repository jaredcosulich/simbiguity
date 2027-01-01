//! Native-only precomputed lattice fBm plane, SIMD Worley cell-table, and SIMD
//! normal/roughness/AO baking helpers for [`super`]. Gated out on `wasm32` so
//! outdoor WASM bridges stay within byte budgets while native builds avoid
//! redundant per-texel hashing and scalar square roots.

use alloc::vec::Vec;

use simbiguity_math::float;
use simbiguity_math::simd::F32x4;

use super::hash_u32;

#[inline(always)]
fn wrap_unit_cell(coord: f32, p: u32) -> (u32, u32, f32) {
    let x = coord * (p as f32);
    let ix = x as u32;
    let fx = x - ix as f32;
    let s = fx * fx * (3.0 - 2.0 * fx);
    let i0 = if ix < p { ix } else { ix % p };
    let i1 = if i0 + 1 == p { 0 } else { i0 + 1 };
    (i0, i1, s)
}

#[inline(always)]
fn accumulate_fbm_row<const FIRST: bool, const LAST: bool>(
    dst_row: &mut [f32],
    wx: &[(usize, usize, f32)],
    row0: &[f32],
    row1: &[f32],
    sy: f32,
    amp: f32,
    total_norm: f32,
) {
    let len = dst_row.len();
    let sy_v = F32x4::splat(sy);
    let amp_v = F32x4::splat(amp);
    let norm_v = F32x4::splat(total_norm);
    let mut lx = 0usize;
    while lx + 4 <= len {
        let (x00, x10, sx0) = wx[lx];
        let (x01, x11, sx1) = wx[lx + 1];
        let (x02, x12, sx2) = wx[lx + 2];
        let (x03, x13, sx3) = wx[lx + 3];
        let a = F32x4::new(row0[x00], row0[x01], row0[x02], row0[x03]);
        let b = F32x4::new(row0[x10], row0[x11], row0[x12], row0[x13]);
        let c = F32x4::new(row1[x00], row1[x01], row1[x02], row1[x03]);
        let d = F32x4::new(row1[x10], row1[x11], row1[x12], row1[x13]);
        let sx = F32x4::new(sx0, sx1, sx2, sx3);
        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        let term = amp_v * (top + (bot - top) * sy_v);
        let out_v = if FIRST && LAST {
            term / norm_v
        } else if FIRST {
            term
        } else if LAST {
            (F32x4::load(&dst_row[lx..lx + 4]) + term) / norm_v
        } else {
            F32x4::load(&dst_row[lx..lx + 4]) + term
        };
        out_v.store(&mut dst_row[lx..lx + 4]);
        lx += 4;
    }
    while lx < len {
        let (x0, x1, sx) = wx[lx];
        let a = row0[x0];
        let b = row0[x1];
        let c = row1[x0];
        let d = row1[x1];
        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        let term = amp * (top + (bot - top) * sy);
        if FIRST && LAST {
            dst_row[lx] = term / total_norm;
        } else if FIRST {
            dst_row[lx] = term;
        } else if LAST {
            dst_row[lx] = (dst_row[lx] + term) / total_norm;
        } else {
            dst_row[lx] += term;
        }
        lx += 1;
    }
}

/// Fills `out[..ts * ts]` with deterministic periodic 2D fBm matching per-texel
/// value noise evaluation bit-for-bit, precomputing each octave's `p × p` hash
/// lattice and 1D cell-wrap coordinates once per tile.
#[inline(never)]
pub(super) fn fill_periodic_fbm_plane(
    ts: usize,
    base_period: u32,
    octaves: u32,
    seed: u32,
    hash_grid: &mut Vec<f32>,
    out: &mut [f32],
) {
    let count = ts * ts;
    if octaves == 0 {
        out[..count].fill(0.5);
        return;
    }
    let inv = 1.0 / ts as f32;
    let mut amp = 0.5f32;
    let mut total_norm = 0.0f32;
    {
        let mut a = 0.5f32;
        for _ in 0..octaves {
            total_norm += a;
            a *= 0.5;
        }
    }
    let mut p = base_period.max(2);
    let mut wx = [(0usize, 0usize, 0.0f32); 256];

    for o in 0..octaves {
        let is_first = o == 0;
        let is_last = o + 1 == octaves;
        let oct_seed = seed.wrapping_add(o * 131);
        let pu = p as usize;
        hash_grid.clear();
        hash_grid.reserve(pu * pu);
        for y in 0..p {
            for x in 0..p {
                hash_grid.push(hash_u32(x, y, oct_seed));
            }
        }
        for (lx, slot) in wx.iter_mut().take(ts).enumerate() {
            let (x0, x1, sx) = wrap_unit_cell((lx as f32 + 0.5) * inv, p);
            *slot = (x0 as usize, x1 as usize, sx);
        }
        let wx_slice = &wx[..ts];
        for ly in 0..ts {
            let (y0, y1, sy) = wrap_unit_cell((ly as f32 + 0.5) * inv, p);
            let row0 = &hash_grid[(y0 as usize) * pu..(y0 as usize + 1) * pu];
            let row1 = &hash_grid[(y1 as usize) * pu..(y1 as usize + 1) * pu];
            let dst_row = &mut out[ly * ts..(ly + 1) * ts];
            match (is_first, is_last) {
                (true, true) => {
                    accumulate_fbm_row::<true, true>(
                        dst_row, wx_slice, row0, row1, sy, amp, total_norm,
                    );
                }
                (true, false) => {
                    accumulate_fbm_row::<true, false>(
                        dst_row, wx_slice, row0, row1, sy, amp, total_norm,
                    );
                }
                (false, true) => {
                    accumulate_fbm_row::<false, true>(
                        dst_row, wx_slice, row0, row1, sy, amp, total_norm,
                    );
                }
                (false, false) => {
                    accumulate_fbm_row::<false, false>(
                        dst_row, wx_slice, row0, row1, sy, amp, total_norm,
                    );
                }
            }
        }
        p = p.saturating_mul(2);
        amp *= 0.5;
    }
}

/// Precomputes the `cells × cells` periodic Worley cell jitter/id table
/// `(0.70 * ox, 0.70 * oy, cell_id)` once per tile (`cells <= 16`).
#[inline(never)]
pub(super) fn build_worley_table(cells: u32, seed: u32) -> [[f32; 3]; 256] {
    let c = cells.clamp(2, 16);
    let mut table = [[0.0f32; 3]; 256];
    for cy in 0..c {
        let row = (cy * c) as usize;
        for cx in 0..c {
            table[row + cx as usize] = [
                0.70 * hash_u32(cx, cy, seed),
                0.70 * hash_u32(cx, cy, seed.wrapping_add(57)),
                hash_u32(cx, cy, seed.wrapping_add(113)),
            ];
        }
    }
    table
}

#[inline(always)]
fn eval_worley_quad(gx_v: F32x4, pts: &[(f32, f32, f32); 9], dst: &mut [(f32, f32, f32)]) {
    let mut d1_sq = F32x4::splat(81.0);
    let mut d2_sq = F32x4::splat(81.0);
    let mut best_id = F32x4::splat(0.5);
    for &(fx, dy_sq, cid) in pts {
        let px = F32x4::splat(fx) - gx_v;
        let d_sq = px * px + F32x4::splat(dy_sq);
        let lt1 = d_sq.lt(d1_sq);
        let lt2 = d_sq.lt(d2_sq);
        d2_sq = F32x4::select(lt1, d1_sq, F32x4::select(lt2, d_sq, d2_sq));
        d1_sq = F32x4::select(lt1, d_sq, d1_sq);
        best_id = F32x4::select(lt1, F32x4::splat(cid), best_id);
    }
    let zero = F32x4::splat(0.0);
    let one = F32x4::splat(1.0);
    let d1 = d1_sq.sqrt();
    let d2 = d2_sq.sqrt();
    let out_d1 = d1.min(one).to_array();
    let out_edge = (d2 - d1).clamp(zero, one).to_array();
    let out_id = best_id.to_array();
    for k in 0..4 {
        dst[k] = (out_d1[k], out_edge[k], out_id[k]);
    }
}

/// Evaluates an entire row of periodic Worley `(f1, f2 - f1, cell_hash)`
/// texels at fixed `v` by caching the 9 neighbor feature points `(fx, dy_sq, cid)`
/// across consecutive texels in the same cell `ix`, vectorising 4 same-cell
/// texels at a time in [`F32x4`].
#[inline(never)]
pub(super) fn fill_worley_row(
    ts: usize,
    v: f32,
    cells: u32,
    table: &[[f32; 3]; 256],
    out: &mut [(f32, f32, f32)],
) {
    let c = cells.clamp(2, 16) as i32;
    let cu = c as usize;
    let cf = c as f32;
    let inv = 1.0 / ts as f32;
    let gy = v * cf;
    let iy = gy as i32;
    let cy_arr = [
        (if iy == 0 { c - 1 } else { iy - 1 }) as usize * cu,
        iy as usize * cu,
        (if iy + 1 == c { 0 } else { iy + 1 }) as usize * cu,
    ];
    let py_arr = [
        (iy - 1) as f32 + 0.15,
        iy as f32 + 0.15,
        (iy + 1) as f32 + 0.15,
    ];
    let mut cached_ix = i32::MIN;
    let mut pts = [(0.0f32, 0.0f32, 0.0f32); 9];
    let mut lx = 0usize;
    while lx < ts {
        let gx0 = ((lx as f32 + 0.5) * inv) * cf;
        let ix = gx0 as i32;
        if ix != cached_ix {
            cached_ix = ix;
            let cx_arr = [
                (if ix == 0 { c - 1 } else { ix - 1 }) as usize,
                ix as usize,
                (if ix + 1 == c { 0 } else { ix + 1 }) as usize,
            ];
            let px_arr = [
                (ix - 1) as f32 + 0.15,
                ix as f32 + 0.15,
                (ix + 1) as f32 + 0.15,
            ];
            let mut k = 0usize;
            for r in 0..3 {
                let row = cy_arr[r];
                let py_base = py_arr[r];
                for q in 0..3 {
                    let [ox7, oy7, cid] = table[(row + cx_arr[q]) & 255];
                    let py = (py_base + oy7) - gy;
                    pts[k] = (px_arr[q] + ox7, py * py, cid);
                    k += 1;
                }
            }
        }
        if lx + 4 <= ts {
            let gx3 = (((lx + 3) as f32 + 0.5) * inv) * cf;
            if (gx3 as i32) == ix {
                let gx1 = (((lx + 1) as f32 + 0.5) * inv) * cf;
                let gx2 = (((lx + 2) as f32 + 0.5) * inv) * cf;
                eval_worley_quad(F32x4::new(gx0, gx1, gx2, gx3), &pts, &mut out[lx..lx + 4]);
                lx += 4;
                continue;
            }
        }
        let mut d1_sq = 81.0f32;
        let mut d2_sq = 81.0f32;
        let mut best_id = 0.5f32;
        for &(fx, dy_sq, cid) in &pts {
            let px = fx - gx0;
            let d_sq = px * px + dy_sq;
            if d_sq < d1_sq {
                d2_sq = d1_sq;
                d1_sq = d_sq;
                best_id = cid;
            } else if d_sq < d2_sq {
                d2_sq = d_sq;
            }
        }
        let d1 = float::sqrt(f64::from(d1_sq)) as f32;
        let d2 = float::sqrt(f64::from(d2_sq)) as f32;
        out[lx] = (d1.min(1.0), (d2 - d1).clamp(0.0, 1.0), best_id);
        lx += 1;
    }
}

#[inline(always)]
pub(super) fn quantize_u8_fast(v: f32) -> u8 {
    ((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32).min(255) as u8
}

/// Native [`F32x4`] SIMD normal/roughness/AO packer, bit-identical to the
/// scalar `bake_normal_rough_ao` loop (IEEE-754 `f32` `sqrt` matches
/// `f64::sqrt(f64::from(x)) as f32` for every `f32`).
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn bake_normal_rough_ao_simd(
    ts: usize,
    dst_w: usize,
    x0: usize,
    y0: usize,
    strength: f32,
    heights: &[f32],
    roughs: &[f32],
    aos: &[f32],
    out_px: &mut [u8],
) {
    let str_v = F32x4::splat(strength);
    let one_v = F32x4::splat(1.0);
    let neg_one_v = F32x4::splat(-1.0);
    let half_v = F32x4::splat(0.5);

    for ly in 0..ts {
        let ym = if ly == 0 { ts - 1 } else { ly - 1 };
        let yp = if ly + 1 == ts { 0 } else { ly + 1 };
        let row_cur = ly * ts;
        let row_ym = ym * ts;
        let row_yp = yp * ts;
        let row_dst = (y0 + ly) * dst_w + x0;

        let write_scalar = |lx: usize, out_px: &mut [u8]| {
            let xm = if lx == 0 { ts - 1 } else { lx - 1 };
            let xp = if lx + 1 == ts { 0 } else { lx + 1 };
            let gx = (heights[row_cur + xp] - heights[row_cur + xm]) * strength;
            let gy = (heights[row_yp + lx] - heights[row_ym + lx]) * strength;
            let inv_l = 1.0 / float::sqrt(f64::from(gx * gx + gy * gy + 1.0)) as f32;
            let nx = (-gx * inv_l).clamp(-1.0, 1.0);
            let ny = (-gy * inv_l).clamp(-1.0, 1.0);
            let li = row_cur + lx;
            let dst = (row_dst + lx) * 4;
            out_px[dst] = quantize_u8_fast(nx * 0.5 + 0.5);
            out_px[dst + 1] = quantize_u8_fast(ny * 0.5 + 0.5);
            out_px[dst + 2] = quantize_u8_fast(roughs[li]);
            out_px[dst + 3] = quantize_u8_fast(aos[li]);
        };

        write_scalar(0, out_px);
        let mut lx = 1usize;
        while lx + 4 < ts {
            let gx = (F32x4::load(&heights[row_cur + lx + 1..row_cur + lx + 5])
                - F32x4::load(&heights[row_cur + lx - 1..row_cur + lx + 3]))
                * str_v;
            let gy = (F32x4::load(&heights[row_yp + lx..row_yp + lx + 4])
                - F32x4::load(&heights[row_ym + lx..row_ym + lx + 4]))
                * str_v;
            let inv_l = one_v / (gx * gx + gy * gy + one_v).sqrt();
            let nx = ((-gx * inv_l).clamp(neg_one_v, one_v) * half_v + half_v).to_array();
            let ny = ((-gy * inv_l).clamp(neg_one_v, one_v) * half_v + half_v).to_array();
            for k in 0..4 {
                let li = row_cur + lx + k;
                let dst = (row_dst + lx + k) * 4;
                out_px[dst] = quantize_u8_fast(nx[k]);
                out_px[dst + 1] = quantize_u8_fast(ny[k]);
                out_px[dst + 2] = quantize_u8_fast(roughs[li]);
                out_px[dst + 3] = quantize_u8_fast(aos[li]);
            }
            lx += 4;
        }
        while lx < ts {
            write_scalar(lx, out_px);
            lx += 1;
        }
    }
}
