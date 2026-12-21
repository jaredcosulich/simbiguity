//! Precomputed 3-octave warped gradient tables (`1×3`, `2×6`, `4×12`) and
//! `F64x2` row evaluation for [`crate::wood_fast`].

use simbiguity_math::F64x2;

use crate::noise::{fade_x2, lerp_x2, Noise};

/// Exact `floor` for finite `|x| < 2^50` (not `-0.0`). On SSE2 without SSE4.1
/// uses the 5-op `1.5·2^52` bias trick instead of the full 14-op generic floor;
/// on WASM `simd128`, NEON and SSE4.1 uses the single-instruction hardware floor.
#[inline(always)]
pub(super) fn floor_bounded_x2(x: F64x2) -> F64x2 {
    #[cfg(all(target_arch = "x86_64", not(target_feature = "sse4.1")))]
    {
        let magic = F64x2::splat(6_755_399_441_055_744.0);
        let r = (x + magic) - magic;
        let adj = F64x2::select(r.gt(x), F64x2::splat(1.0), F64x2::splat(0.0));
        r - adj
    }
    #[cfg(not(all(target_arch = "x86_64", not(target_feature = "sse4.1"))))]
    {
        x.floor()
    }
}

/// Four corner gradient vectors `[g00x, g00y, g10x, g10y, g01x, g01y, g11x, g11y]`
/// of one lattice cell, packed into a single 64-byte cache line.
#[derive(Clone, Copy)]
pub(crate) struct CellGrads([f64; 8]);

impl CellGrads {
    /// Zero-initialised placeholder cell for stack table allocation.
    pub(crate) const ZERO: CellGrads = CellGrads([0.0; 8]);
}

/// Precomputed per-cell gradient tables for the three octaves of the final
/// warped wood fBm (`1×3`, `2×6`, `4×12`).
pub(super) struct WarpedTables {
    c0: [CellGrads; 3],
    c1: [CellGrads; 12],
    c2: [CellGrads; 48],
}

impl WarpedTables {
    /// Populates the three warped-octave cell-gradient tables from `noise`.
    pub(super) fn new(noise: &Noise) -> WarpedTables {
        let mut t = WarpedTables {
            c0: [CellGrads([0.0; 8]); 3],
            c1: [CellGrads([0.0; 8]); 12],
            c2: [CellGrads([0.0; 8]); 48],
        };
        fill_cell_grads(noise, 1, 3, &mut t.c0);
        fill_cell_grads(noise, 2, 6, &mut t.c1);
        fill_cell_grads(noise, 4, 12, &mut t.c2);
        t
    }
}

/// Populates packed four-corner unit gradients for every cell of a `px × py`
/// periodic lattice.
pub(crate) fn fill_cell_grads(noise: &Noise, px: usize, py: usize, out: &mut [CellGrads]) {
    for iy in 0..py {
        let iy1 = if iy + 1 == py { 0 } else { iy + 1 };
        for ix in 0..px {
            let ix1 = if ix + 1 == px { 0 } else { ix + 1 };
            let g00 = noise.grad(ix, iy);
            let g10 = noise.grad(ix1, iy);
            let g01 = noise.grad(ix, iy1);
            let g11 = noise.grad(ix1, iy1);
            out[iy * px + ix] = CellGrads([g00.0, g00.1, g10.0, g10.1, g01.0, g01.1, g11.0, g11.1]);
        }
    }
}

#[inline(always)]
fn wrap_py(mut i: i32, py: i32) -> usize {
    if i < 0 {
        i += py;
    } else if i >= py {
        i -= py;
    }
    if (i as u32) < (py as u32) {
        i as usize
    } else {
        i.rem_euclid(py) as usize
    }
}

/// Accumulates `amp * gradient(u_w, v_w, px, py)` into `out` across one
/// even-padded row. Set `POW2_X = true` when `px` is a power of two, `first = true`
/// on the first octave (skipping zero-fill), and `norm != 1.0` on the final octave
/// to fuse division by `norm`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn eval_warped_octave_row<const POW2_X: bool>(
    cells: &[CellGrads],
    px: usize,
    py: usize,
    u_w: &[f64],
    v_w: &[f64],
    amp: f64,
    first: bool,
    norm: f64,
    out: &mut [f64],
) {
    let px_v = F64x2::splat(px as f64);
    let py_v = F64x2::splat(py as f64);
    let amp_v = F64x2::splat(amp);
    let div = norm != 1.0;
    let norm_v = F64x2::splat(norm);
    let one = F64x2::splat(1.0);
    let sqrt2 = F64x2::splat(core::f64::consts::SQRT_2);
    let xmask = (px - 1) as i32;
    let px_i = px as i32;
    let py_i = py as i32;

    let pairs = u_w.len() / 2;
    let p2 = pairs * 2;
    let u_p = &u_w[..p2];
    let v_p = &v_w[..p2];
    let o_p = &mut out[..p2];
    for i in 0..pairs {
        let k = i * 2;
        let x = F64x2::new(u_p[k], u_p[k + 1]) * px_v;
        let y = F64x2::new(v_p[k], v_p[k + 1]) * py_v;
        let fx = floor_bounded_x2(x);
        let fy = floor_bounded_x2(y);
        let rx = x - fx;
        let ry = y - fy;
        let rx1 = rx - one;
        let ry1 = ry - one;
        let [fx0, fx1] = fx.to_array();
        let [fy0, fy1] = fy.to_array();
        let x0 = if POW2_X {
            (fx0 as i32 & xmask) as usize
        } else {
            wrap_py(fx0 as i32, px_i)
        };
        let x1 = if POW2_X {
            (fx1 as i32 & xmask) as usize
        } else {
            wrap_py(fx1 as i32, px_i)
        };
        let b0 = wrap_py(fy0 as i32, py_i) * px + x0;
        let b1 = wrap_py(fy1 as i32, py_i) * px + x1;
        let a = &cells[b0].0;
        let b = &cells[b1].0;
        let d00 = F64x2::new(a[0], b[0]) * rx + F64x2::new(a[1], b[1]) * ry;
        let d10 = F64x2::new(a[2], b[2]) * rx1 + F64x2::new(a[3], b[3]) * ry;
        let d01 = F64x2::new(a[4], b[4]) * rx + F64x2::new(a[5], b[5]) * ry1;
        let d11 = F64x2::new(a[6], b[6]) * rx1 + F64x2::new(a[7], b[7]) * ry1;
        let tx = fade_x2(rx);
        let ty = fade_x2(ry);
        let g = sqrt2 * lerp_x2(lerp_x2(d00, d10, tx), lerp_x2(d01, d11, tx), ty);
        let acc = if first {
            g
        } else {
            F64x2::new(o_p[k], o_p[k + 1]) + amp_v * g
        };
        let v = (if div { acc / norm_v } else { acc }).to_array();
        o_p[k] = v[0];
        o_p[k + 1] = v[1];
    }
}

/// Transforms warp displacement rows `(wu, wv)` in place into domain-warped
/// coordinates `(u + strength * wu, v + strength * wv)`.
pub(crate) fn warp_coords_row(
    u_row: &[f64],
    v: f64,
    strength: f64,
    wu: &mut [f64],
    wv: &mut [f64],
) {
    let strength_v = F64x2::splat(strength);
    let v_v = F64x2::splat(v);
    for ((uc, wuc), wvc) in u_row
        .chunks_exact(2)
        .zip(wu.chunks_exact_mut(2))
        .zip(wv.chunks_exact_mut(2))
    {
        let uw = (F64x2::new(uc[0], uc[1]) + strength_v * F64x2::new(wuc[0], wuc[1])).to_array();
        let vw = (v_v + strength_v * F64x2::new(wvc[0], wvc[1])).to_array();
        wuc[0] = uw[0];
        wuc[1] = uw[1];
        wvc[0] = vw[0];
        wvc[1] = vw[1];
    }
}

/// Evaluates `bend = noise.warped(u, v, 1, 3, 3, 0.5, 0.25)` across one
/// even-padded row, transforming `wu` and `wv` in place into `(u_w, v_w)`.
pub(super) fn eval_warped_row(
    warped: &WarpedTables,
    u_row: &[f64],
    v: f64,
    wu: &mut [f64],
    wv: &mut [f64],
    bend: &mut [f64],
) {
    warp_coords_row(u_row, v, 0.25, wu, wv);
    eval_warped_octave_row::<true>(&warped.c0, 1, 3, wu, wv, 1.0, true, 1.0, bend);
    eval_warped_octave_row::<true>(&warped.c1, 2, 6, wu, wv, 0.5, false, 1.0, bend);
    eval_warped_octave_row::<true>(&warped.c2, 4, 12, wu, wv, 0.25, false, 1.75, bend);
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_math::float;

    use super::*;
    use crate::wood_fast::noise_rows::{eval_fbm3_row, fbm3_plans};

    /// `floor_bounded_x2` must match scalar `float::floor` bit-for-bit across
    /// positive, negative, integer, half-integer and large bounded inputs.
    #[test]
    fn floor_bounded_x2_matches_scalar_floor_across_signs_and_integers() {
        let samples = [
            0.0,
            0.25,
            0.5,
            0.75,
            1.0,
            1.999_999,
            -0.000_001,
            -0.5,
            -1.0,
            -1.5,
            1e12 + 0.3,
            -1e12 - 0.3,
        ];
        for pair in samples.chunks_exact(2) {
            let got = floor_bounded_x2(F64x2::new(pair[0], pair[1])).to_array();
            assert_eq!(
                got[0].to_bits(),
                float::floor(pair[0]).to_bits(),
                "x={}",
                pair[0]
            );
            assert_eq!(
                got[1].to_bits(),
                float::floor(pair[1]).to_bits(),
                "x={}",
                pair[1]
            );
        }
    }

    /// `wrap_py` must match Euclidean remainder for in-range, one-period
    /// out-of-range, and multi-period negative/positive indices.
    #[test]
    fn wrap_py_handles_all_ranges_including_multi_period_offsets() {
        for py in [3i32, 6, 12] {
            for i in [
                -3 * py - 1,
                -py - 1,
                -py,
                -1,
                0,
                py - 1,
                py,
                py + 1,
                3 * py + 2,
            ] {
                assert_eq!(wrap_py(i, py), i.rem_euclid(py) as usize, "i={i} py={py}");
            }
        }
    }

    /// `eval_warped_row` must match scalar `Noise::warped` bit-for-bit across
    /// odd and even tile widths.
    #[test]
    fn eval_warped_row_matches_noise_warped_bit_for_bit() {
        let noise = Noise::new(91);
        let warped = WarpedTables::new(&noise);
        for size in [1usize, 15, 32] {
            let n_even = (size + 1) & !1;
            let inv = 1.0 / (size as f64);
            let mut u_row = vec![0.0; n_even];
            for (x, slot) in u_row[..size].iter_mut().enumerate() {
                *slot = (x as f64 + 0.5) * inv;
            }
            let wu_plans = fbm3_plans(size, 0.37, 1);
            let wv_plans = fbm3_plans(size, 0.73, 1);
            let mut wu = vec![0.0; n_even];
            let mut wv = vec![0.0; n_even];
            let mut bend = vec![0.0; n_even];
            let v = 0.37;
            eval_fbm3_row(&noise, &wu_plans, 1, 3, v + 0.11, &mut wu);
            eval_fbm3_row(&noise, &wv_plans, 1, 3, v + 0.59, &mut wv);
            eval_warped_row(&warped, &u_row, v, &mut wu, &mut wv, &mut bend);
            for (x, &got) in bend[..size].iter().enumerate() {
                let want = noise.warped(u_row[x], v, 1, 3, 3, 0.5, 0.25);
                assert_eq!(got.to_bits(), want.to_bits(), "size={size} x={x}");
            }
        }
    }
}
