//! Precomputed per-column lattice run plans and row-aligned `F64x2` noise
//! evaluators for [`crate::wood_fast`].

use alloc::vec::Vec;

use simbiguity_math::{float, F64x2};

use crate::noise::{cell, fade, lerp, lerp_x2, Noise};

/// Precomputed per-column lattice offsets and contiguous cell runs for one
/// horizontal noise octave across a `size`-wide tile.
pub(crate) struct XPlan {
    rx: Vec<f64>,
    tx: Vec<f64>,
    runs: Vec<(usize, usize, usize)>,
}

impl XPlan {
    /// Builds horizontal fractional coordinates, fade weights, and contiguous
    /// lattice-cell runs for a `size`-wide tile shifted by `u_off` at period `px`.
    pub(crate) fn new(size: usize, u_off: f64, px: u32) -> XPlan {
        let inv = 1.0 / (size as f64);
        let pxf = f64::from(px);
        let mut rx = Vec::with_capacity(size);
        let mut tx = Vec::with_capacity(size);
        let mut runs: Vec<(usize, usize, usize)> = Vec::with_capacity(px as usize + 2);
        for x in 0..size {
            let u = (x as f64 + 0.5) * inv;
            let coord = (u + u_off) * pxf;
            let fx = float::floor(coord);
            let r = coord - fx;
            rx.push(r);
            tx.push(fade(r));
            let ix0 = cell(fx, px)[0];
            if let Some(last) = runs.last_mut() {
                if last.2 == ix0 {
                    last.1 = x + 1;
                    continue;
                }
            }
            runs.push((x, x + 1, ix0));
        }
        XPlan { rx, tx, runs }
    }
}

/// Builds two doubling-frequency horizontal plans for a 2-octave fBm row.
pub(crate) fn fbm2_plans(n: usize, u_off: f64, fx: u32) -> [XPlan; 2] {
    [XPlan::new(n, u_off, fx), XPlan::new(n, u_off, fx * 2)]
}

/// Builds three doubling-frequency horizontal plans for a 3-octave fBm row.
pub(super) fn fbm3_plans(n: usize, u_off: f64, fx: u32) -> [XPlan; 3] {
    [
        XPlan::new(n, u_off, fx),
        XPlan::new(n, u_off, fx * 2),
        XPlan::new(n, u_off, fx * 4),
    ]
}

/// Accumulates one row-aligned gradient noise octave into `out` across every
/// contiguous cell run in `plan`.
///
/// When `first` is `true`, writes `g` directly without reading `out` (skipping
/// a zero-fill pass). When `norm != 1.0`, divides the accumulated value by
/// `norm` in place (fusing normalisation into the last octave).
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn eval_gradient_octave_row(
    noise: &Noise,
    plan: &XPlan,
    px: usize,
    y_coord: f64,
    py: u32,
    amp: f64,
    first: bool,
    norm: f64,
    out: &mut [f64],
) {
    let fy = float::floor(y_coord);
    let ry = y_coord - fy;
    let ry1 = ry - 1.0;
    let ty_s = fade(ry);
    let ys = cell(fy, py);
    let ty = F64x2::splat(ty_s);
    let one = F64x2::splat(1.0);
    let sqrt2 = F64x2::splat(core::f64::consts::SQRT_2);
    let amp_v = F64x2::splat(amp);
    let div = norm != 1.0;
    let norm_v = F64x2::splat(norm);

    for &(start, end, ix0) in &plan.runs {
        let ix1 = if ix0 + 1 == px { 0 } else { ix0 + 1 };
        let g00 = noise.grad(ix0, ys[0]);
        let g10 = noise.grad(ix1, ys[0]);
        let g01 = noise.grad(ix0, ys[1]);
        let g11 = noise.grad(ix1, ys[1]);
        let [cy00_s, cy10_s, cy01_s, cy11_s] = [g00.1 * ry, g10.1 * ry, g01.1 * ry1, g11.1 * ry1];
        let [gx00, gx10, gx01, gx11] = [g00.0, g10.0, g01.0, g11.0].map(F64x2::splat);
        let [cy00, cy10, cy01, cy11] = [cy00_s, cy10_s, cy01_s, cy11_s].map(F64x2::splat);

        let pairs = (end - start) / 2;
        let p2 = pairs * 2;
        let rx_s = &plan.rx[start..start + p2];
        let tx_s = &plan.tx[start..start + p2];
        let o_s = &mut out[start..start + p2];
        for i in 0..pairs {
            let k = i * 2;
            let rx_v = F64x2::new(rx_s[k], rx_s[k + 1]);
            let rx1_v = rx_v - one;
            let tx_v = F64x2::new(tx_s[k], tx_s[k + 1]);
            let d00 = gx00 * rx_v + cy00;
            let d10 = gx10 * rx1_v + cy10;
            let d01 = gx01 * rx_v + cy01;
            let d11 = gx11 * rx1_v + cy11;
            let g = sqrt2 * lerp_x2(lerp_x2(d00, d10, tx_v), lerp_x2(d01, d11, tx_v), ty);
            let acc = if first {
                g
            } else {
                F64x2::new(o_s[k], o_s[k + 1]) + amp_v * g
            };
            let v = (if div { acc / norm_v } else { acc }).to_array();
            o_s[k] = v[0];
            o_s[k + 1] = v[1];
        }
        if (end - start) % 2 == 1 {
            let x = end - 1;
            let rx_s = plan.rx[x];
            let rx1_s = rx_s - 1.0;
            let tx_s = plan.tx[x];
            let d00 = g00.0 * rx_s + cy00_s;
            let d10 = g10.0 * rx1_s + cy10_s;
            let d01 = g01.0 * rx_s + cy01_s;
            let d11 = g11.0 * rx1_s + cy11_s;
            let g =
                core::f64::consts::SQRT_2 * lerp(lerp(d00, d10, tx_s), lerp(d01, d11, tx_s), ty_s);
            let acc = if first { g } else { out[x] + amp * g };
            out[x] = if div { acc / norm } else { acc };
        }
    }
}

/// Evaluates a 2-octave gradient fBm with gain `gain` across one even-padded row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_fbm2_row(
    noise: &Noise,
    plans: &[XPlan; 2],
    fx: usize,
    fy: u32,
    gain: f64,
    v_arg: f64,
    out: &mut [f64],
) {
    let py1 = fy * 2;
    eval_gradient_octave_row(
        noise,
        &plans[0],
        fx,
        v_arg * f64::from(fy),
        fy,
        1.0,
        true,
        1.0,
        out,
    );
    eval_gradient_octave_row(
        noise,
        &plans[1],
        fx * 2,
        v_arg * f64::from(py1),
        py1,
        gain,
        false,
        1.0 + gain,
        out,
    );
}

/// Evaluates a 3-octave gain-0.5 gradient fBm across one even-padded row.
pub(super) fn eval_fbm3_row(
    noise: &Noise,
    plans: &[XPlan; 3],
    fx: usize,
    fy: u32,
    v_arg: f64,
    out: &mut [f64],
) {
    let py1 = fy * 2;
    let py2 = fy * 4;
    eval_gradient_octave_row(
        noise,
        &plans[0],
        fx,
        v_arg * f64::from(fy),
        fy,
        1.0,
        true,
        1.0,
        out,
    );
    eval_gradient_octave_row(
        noise,
        &plans[1],
        fx * 2,
        v_arg * f64::from(py1),
        py1,
        0.5,
        false,
        1.0,
        out,
    );
    eval_gradient_octave_row(
        noise,
        &plans[2],
        fx * 4,
        v_arg * f64::from(py2),
        py2,
        0.25,
        false,
        1.75,
        out,
    );
}

/// Evaluates one row of tileable value noise using precomputed cell runs.
#[inline(never)]
pub(super) fn eval_value_row(
    noise: &Noise,
    plan: &XPlan,
    px: usize,
    y_coord: f64,
    py: u32,
    out: &mut [f64],
) {
    let fy = float::floor(y_coord);
    let ty_s = fade(y_coord - fy);
    let ys = cell(fy, py);
    let ty = F64x2::splat(ty_s);

    for &(start, end, ix0) in &plan.runs {
        let ix1 = if ix0 + 1 == px { 0 } else { ix0 + 1 };
        let c00_s = f64::from(noise.hash(ix0, ys[0])) / 255.0;
        let c10_s = f64::from(noise.hash(ix1, ys[0])) / 255.0;
        let c01_s = f64::from(noise.hash(ix0, ys[1])) / 255.0;
        let c11_s = f64::from(noise.hash(ix1, ys[1])) / 255.0;
        let [c00, c10, c01, c11] = [c00_s, c10_s, c01_s, c11_s].map(F64x2::splat);

        for (txc, oc) in plan.tx[start..end]
            .chunks_exact(2)
            .zip(out[start..end].chunks_exact_mut(2))
        {
            let tx_v = F64x2::new(txc[0], txc[1]);
            let v = lerp_x2(lerp_x2(c00, c10, tx_v), lerp_x2(c01, c11, tx_v), ty).to_array();
            oc[0] = v[0];
            oc[1] = v[1];
        }
        if (end - start) % 2 == 1 {
            let x = end - 1;
            let tx_s = plan.tx[x];
            out[x] = lerp(lerp(c00_s, c10_s, tx_s), lerp(c01_s, c11_s, tx_s), ty_s);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `XPlan::new` must partition `0..size` into non-overlapping contiguous
    /// runs whose boundaries span the whole row for odd and even widths.
    #[test]
    fn xplan_runs_cover_every_column_contiguously() {
        for &(size, u_off, px) in &[(1, 0.0, 1), (15, 0.37, 2), (32, 0.73, 12)] {
            let plan = XPlan::new(size, u_off, px);
            assert_eq!(plan.rx.len(), size);
            assert_eq!(plan.tx.len(), size);
            let mut cursor = 0;
            for &(start, end, ix0) in &plan.runs {
                assert_eq!(start, cursor);
                assert!(end > start);
                assert!(ix0 < px as usize);
                cursor = end;
            }
            assert_eq!(cursor, size);
        }
    }

    /// `eval_fbm3_row` and `eval_value_row` must match scalar `Noise::fbm` and
    /// `Noise::value` bit-for-bit across odd and even tile widths, exercising
    /// both paired SIMD lanes and trailing odd run elements.
    #[test]
    fn eval_fbm3_row_and_value_row_match_scalar_noise_bit_for_bit() {
        let noise = Noise::new(73);
        for size in [1usize, 15, 32] {
            let n_even = (size + 1) & !1;
            let inv = 1.0 / (size as f64);
            let plans = fbm3_plans(size, 0.37, 2);
            let mut fbm_out = vec![0.0; n_even];
            eval_fbm3_row(&noise, &plans, 2, 96, 0.29 + 0.11, &mut fbm_out);

            let pore_plan = XPlan::new(size, 0.0, 12);
            let mut val_out = vec![0.0; n_even];
            eval_value_row(&noise, &pore_plan, 12, 0.43 * 220.0, 220, &mut val_out);

            for x in 0..size {
                let u = (x as f64 + 0.5) * inv;
                let want_fbm = noise.fbm(u + 0.37, 0.29 + 0.11, 2, 96, 3, 0.5);
                assert_eq!(
                    fbm_out[x].to_bits(),
                    want_fbm.to_bits(),
                    "fbm size={size} x={x}"
                );
                let want_val = noise.value(u * 12.0, 0.43 * 220.0, 12, 220);
                assert_eq!(
                    val_out[x].to_bits(),
                    want_val.to_bits(),
                    "val size={size} x={x}"
                );
            }
        }
    }
}
