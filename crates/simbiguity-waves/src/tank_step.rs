//! Nine-point leapfrog interior row steppers for [`crate::Tank`].
//!
//! Splits the damped/walled scalar border stepper from the bit-identical
//! 2-wide `F64x2` undamped interior stepper so open pools without walls skip
//! `sigma_dt` loads and floating-point divisions across the interior.

use simbiguity_math::simd::F64x2;

/// Advances all interior rows `1..ny - 1` of the ripple tank field into `next`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advance_field_rows(
    nx: usize,
    ny: usize,
    c2: f64,
    sponge_margin: usize,
    has_walls: bool,
    wall: &[bool],
    cur: &[f64],
    prev: &[f64],
    sigma_dt: &[f64],
    next: &mut [f64],
) {
    let margin = sponge_margin.max(1);
    let fast = !has_walls && nx >= 4 && ny >= 3;
    let inner_j_start = margin.min(ny - 1);
    let inner_j_end = ny.saturating_sub(margin).max(inner_j_start);
    let inner_i_start = margin.min(nx - 1);
    let inner_i_end = nx.saturating_sub(margin).max(inner_i_start);
    let wall_slice = if has_walls { Some(wall) } else { None };

    for j in 1..ny - 1 {
        let row = j * nx;
        let up = &cur[row - nx..row];
        let mid = &cur[row..row + nx];
        let dn = &cur[row + nx..row + 2 * nx];
        let prev_row = &prev[row..row + nx];
        let sig_row = &sigma_dt[row..row + nx];
        let out_row = &mut next[row..row + nx];
        let w_row = wall_slice.map(|w| &w[row..row + nx]);

        if fast && j >= inner_j_start && j < inner_j_end && inner_i_start < inner_i_end {
            step_row_scalar(
                1,
                inner_i_start,
                c2,
                None,
                up,
                mid,
                dn,
                prev_row,
                sig_row,
                out_row,
            );
            let tail = step_row_undamped(
                inner_i_start,
                inner_i_end,
                c2,
                up,
                mid,
                dn,
                prev_row,
                out_row,
            );
            step_row_scalar(
                tail,
                nx - 1,
                c2,
                None,
                up,
                mid,
                dn,
                prev_row,
                sig_row,
                out_row,
            );
        } else {
            step_row_scalar(
                1,
                nx - 1,
                c2,
                w_row,
                up,
                mid,
                dn,
                prev_row,
                sig_row,
                out_row,
            );
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn step_row_scalar(
    start: usize,
    end: usize,
    c2: f64,
    wall: Option<&[bool]>,
    up: &[f64],
    mid: &[f64],
    dn: &[f64],
    prev: &[f64],
    sig: &[f64],
    out: &mut [f64],
) {
    if start == 0
        || end <= start
        || end >= mid.len()
        || up.len() <= end
        || dn.len() <= end
        || prev.len() < end
        || sig.len() < end
        || out.len() < end
    {
        return;
    }
    let up = &up[..=end];
    let mid = &mid[..=end];
    let dn = &dn[..=end];
    let prev = &prev[..end];
    let sig = &sig[..end];
    let out = &mut out[..end];
    for i in start..end {
        if let Some(w) = wall {
            if w[i] {
                out[i] = 0.0;
                continue;
            }
        }
        let u = mid[i];
        let edges = mid[i + 1] + mid[i - 1] + dn[i] + up[i];
        let corners = dn[i + 1] + dn[i - 1] + up[i + 1] + up[i - 1];
        let lap = (2.0 / 3.0) * edges + (1.0 / 6.0) * corners - (10.0 / 3.0) * u;
        let loss = sig[i];
        out[i] = (2.0 * u - (1.0 - loss) * prev[i] + c2 * lap) / (1.0 + loss);
    }
}

/// Bit-identical 2-wide `F64x2` nine-point leapfrog update for undamped
/// interior cells (`sigma_dt == 0`, no walls), returning the first unprocessed
/// column index (`end` or `end - 1`).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn step_row_undamped(
    start: usize,
    end: usize,
    c2: f64,
    up: &[f64],
    mid: &[f64],
    dn: &[f64],
    prev: &[f64],
    out: &mut [f64],
) -> usize {
    if start == 0
        || end <= start
        || end >= mid.len()
        || up.len() <= end
        || dn.len() <= end
        || prev.len() < end
        || out.len() < end
    {
        return start;
    }
    let up = &up[..=end];
    let mid = &mid[..=end];
    let dn = &dn[..=end];
    let prev = &prev[..end];
    let out = &mut out[..end];

    let v_two_thirds = F64x2::splat(2.0 / 3.0);
    let v_one_sixth = F64x2::splat(1.0 / 6.0);
    let v_ten_thirds = F64x2::splat(10.0 / 3.0);
    let v_two = F64x2::splat(2.0);
    let v_c2 = F64x2::splat(c2);

    let mut i = start;
    while i + 1 < end {
        let u = F64x2::new(mid[i], mid[i + 1]);
        let edges = F64x2::new(mid[i + 1], mid[i + 2])
            + F64x2::new(mid[i - 1], mid[i])
            + F64x2::new(dn[i], dn[i + 1])
            + F64x2::new(up[i], up[i + 1]);
        let corners = F64x2::new(dn[i + 1], dn[i + 2])
            + F64x2::new(dn[i - 1], dn[i])
            + F64x2::new(up[i + 1], up[i + 2])
            + F64x2::new(up[i - 1], up[i]);
        let lap = v_two_thirds * edges + v_one_sixth * corners - v_ten_thirds * u;
        let p = F64x2::new(prev[i], prev[i + 1]);
        let next_v = v_two * u - p + v_c2 * lap;
        let na = next_v.to_array();
        out[i] = na[0];
        out[i + 1] = na[1];
        i += 2;
    }
    i
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `step_row_undamped` produces bit-identical `f64` outputs to
    /// `step_row_scalar` when `sigma_dt == 0` and no walls are present,
    /// including odd-length ranges where the trailing column falls back.
    #[test]
    fn step_row_undamped_is_bit_identical_to_scalar() {
        let nx = 17;
        let up: alloc::vec::Vec<f64> = (0..nx).map(|i| (i as f64 * 0.13).sin() * 0.02).collect();
        let mid: alloc::vec::Vec<f64> = (0..nx).map(|i| (i as f64 * 0.21).cos() * 0.03).collect();
        let dn: alloc::vec::Vec<f64> = (0..nx).map(|i| (i as f64 * 0.17).sin() * 0.025).collect();
        let prev: alloc::vec::Vec<f64> = (0..nx).map(|i| (i as f64 * 0.19).cos() * 0.02).collect();
        let sig = vec![0.0_f64; nx];
        let c2 = 0.36;

        let mut out_scalar = vec![0.0_f64; nx];
        step_row_scalar(
            1,
            nx - 1,
            c2,
            None,
            &up,
            &mid,
            &dn,
            &prev,
            &sig,
            &mut out_scalar,
        );

        let mut out_simd = vec![0.0_f64; nx];
        let tail = step_row_undamped(1, nx - 1, c2, &up, &mid, &dn, &prev, &mut out_simd);
        step_row_scalar(
            tail,
            nx - 1,
            c2,
            None,
            &up,
            &mid,
            &dn,
            &prev,
            &sig,
            &mut out_simd,
        );

        for i in 0..nx {
            assert_eq!(
                out_simd[i].to_bits(),
                out_scalar[i].to_bits(),
                "bit mismatch at column {i}"
            );
        }
    }

    /// Guard paths for degenerate or out-of-bounds ranges return cleanly without panicking.
    #[test]
    fn step_row_helpers_ignore_degenerate_bounds() {
        let row = [0.0_f64; 4];
        let mut out = [1.0_f64; 4];
        assert_eq!(
            step_row_undamped(0, 3, 0.36, &row, &row, &row, &row, &mut out),
            0
        );
        assert_eq!(
            step_row_undamped(3, 2, 0.36, &row, &row, &row, &row, &mut out),
            3
        );
        step_row_scalar(0, 3, 0.36, None, &row, &row, &row, &row, &row, &mut out);
        assert_eq!(out, [1.0; 4]);
    }
}
