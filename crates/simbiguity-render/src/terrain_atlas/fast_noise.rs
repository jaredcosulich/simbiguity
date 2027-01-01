//! Native-only precomputed lattice fBm plane and Worley cell-table helpers for
//! [`super`]. Gated out on `wasm32` so outdoor WASM bridges stay within byte
//! budgets while native builds avoid redundant per-texel hashing.

use alloc::vec::Vec;

use simbiguity_math::float;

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
    out[..count].fill(0.0);
    let inv = 1.0 / ts as f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut p = base_period.max(2);
    let mut wx = [(0u32, 0u32, 0.0f32); 256];

    for o in 0..octaves {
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
            *slot = wrap_unit_cell((lx as f32 + 0.5) * inv, p);
        }
        for ly in 0..ts {
            let (y0, y1, sy) = wrap_unit_cell((ly as f32 + 0.5) * inv, p);
            let row0 = &hash_grid[(y0 as usize) * pu..(y0 as usize + 1) * pu];
            let row1 = &hash_grid[(y1 as usize) * pu..(y1 as usize + 1) * pu];
            let dst_row = &mut out[ly * ts..(ly + 1) * ts];
            for (dst, &(x0, x1, sx)) in dst_row.iter_mut().zip(wx.iter().take(ts)) {
                let a = row0[x0 as usize];
                let b = row0[x1 as usize];
                let c = row1[x0 as usize];
                let d = row1[x1 as usize];
                let top = a + (b - a) * sx;
                let bot = c + (d - c) * sx;
                *dst += amp * (top + (bot - top) * sy);
            }
        }
        norm += amp;
        p = p.saturating_mul(2);
        amp *= 0.5;
    }

    if norm > 0.0 {
        for v in &mut out[..count] {
            *v /= norm;
        }
    } else {
        out[..count].fill(0.5);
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

/// Evaluates an entire row of periodic Worley `(f1, f2 - f1, cell_hash)`
/// texels at fixed `v` by caching the 9 neighbor feature points `(fx, dy_sq, cid)`
/// across consecutive texels in the same cell `ix`, using squared distances
/// (2 `sqrt`s instead of 9).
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
    for (lx, dst) in out.iter_mut().take(ts).enumerate() {
        let gx = ((lx as f32 + 0.5) * inv) * cf;
        let ix = gx as i32;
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
        let mut d1_sq = 81.0f32;
        let mut d2_sq = 81.0f32;
        let mut best_id = 0.5f32;
        for &(fx, dy_sq, cid) in &pts {
            let px = fx - gx;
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
        *dst = (d1.min(1.0), (d2 - d1).clamp(0.0, 1.0), best_id);
    }
}
