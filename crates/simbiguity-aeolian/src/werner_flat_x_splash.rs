//! Periodic and closed impact-splash (reptation) passes for flat-bedrock
//! uniform-wind X-aligned transport.

use simbiguity_math::simd::F64x2;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn apply_splash_edge(
    gain: f64,
    removed: f64,
    sand_cell: &mut f64,
    max_abs: &mut f64,
    vol: &mut f64,
    mh: &mut f64,
) -> f64 {
    let d = gain - removed;
    let abs_d = d.abs();
    if abs_d > *max_abs {
        *max_abs = abs_d;
    }
    let next = (*sand_cell + d).max(0.0);
    *sand_cell = next;
    *vol += next;
    if next > *mh {
        *mh = next;
    }
    next
}

/// Fast periodic splash update without steepness or summary stat tracking,
/// used when the caller already knows angle-of-repose relaxation will run next.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn apply_splash_row_periodic_fast(
    nx: usize,
    l_prev: &[f64],
    l_curr: &[f64],
    l_next: &[f64],
    r_curr: &[f64],
    s_curr: &mut [f64],
) {
    let gain0 = 0.68 * l_curr[0] + 0.08 * (l_curr[nx - 1] + l_curr[1] + l_prev[0] + l_next[0]);
    s_curr[0] = (s_curr[0] + (gain0 - r_curr[0])).max(0.0);

    let w_c = F64x2::splat(0.68);
    let w_n = F64x2::splat(0.08);
    let zero = F64x2::splat(0.0);
    let inner = nx - 2;
    let simd_len = inner & !1;
    let mut off = 0;
    while off < simd_len {
        let ix = 1 + off;
        let c = F64x2::from_array([l_curr[ix], l_curr[ix + 1]]);
        let l = F64x2::from_array([l_curr[ix - 1], l_curr[ix]]);
        let r = F64x2::from_array([l_curr[ix + 1], l_curr[ix + 2]]);
        let u = F64x2::from_array([l_prev[ix], l_prev[ix + 1]]);
        let dn = F64x2::from_array([l_next[ix], l_next[ix + 1]]);
        let gain = w_c * c + w_n * (l + r + u + dn);
        let d = gain - F64x2::from_array([r_curr[ix], r_curr[ix + 1]]);
        let [n0, n1] = (F64x2::from_array([s_curr[ix], s_curr[ix + 1]]) + d)
            .max(zero)
            .to_array();
        s_curr[ix] = n0;
        s_curr[ix + 1] = n1;
        off += 2;
    }
    if simd_len < inner {
        let ix = 1 + simd_len;
        let gain =
            0.68 * l_curr[ix] + 0.08 * (l_curr[ix - 1] + l_curr[ix + 1] + l_prev[ix] + l_next[ix]);
        s_curr[ix] = (s_curr[ix] + (gain - r_curr[ix])).max(0.0);
    }
    let last = nx - 1;
    let gain_last =
        0.68 * l_curr[last] + 0.08 * (l_curr[last - 1] + l_curr[0] + l_prev[last] + l_next[last]);
    s_curr[last] = (s_curr[last] + (gain_last - r_curr[last])).max(0.0);
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn apply_splash_row_periodic_simd<const CHECK_STEEP: bool>(
    nx: usize,
    l_prev: &[f64],
    l_curr: &[f64],
    l_next: &[f64],
    r_curr: &[f64],
    s_curr: &mut [f64],
    drop: f64,
    max_abs_delta: &mut f64,
    vol_sum: &mut f64,
    max_h: &mut f64,
) -> bool {
    let mut vol = *vol_sum;
    let mut max_abs = *max_abs_delta;
    let mut mh = *max_h;

    let gain0 = 0.68 * l_curr[0] + 0.08 * (l_curr[nx - 1] + l_curr[1] + l_prev[0] + l_next[0]);
    let s0 = apply_splash_edge(
        gain0,
        r_curr[0],
        &mut s_curr[0],
        &mut max_abs,
        &mut vol,
        &mut mh,
    );

    let w_c = F64x2::splat(0.68);
    let w_n = F64x2::splat(0.08);
    let zero = F64x2::splat(0.0);
    let drop_v = F64x2::splat(drop);
    let mut max_abs_v = F64x2::splat(max_abs);
    let mut max_h_v = F64x2::splat(mh);
    let mut max_margin_v = F64x2::splat(0.0);
    let mut prev_s = s0;

    let inner = nx - 2;
    let simd_len = inner & !1;
    let mut off = 0;
    while off < simd_len {
        let ix = 1 + off;
        let c = F64x2::from_array([l_curr[ix], l_curr[ix + 1]]);
        let l = F64x2::from_array([l_curr[ix - 1], l_curr[ix]]);
        let r = F64x2::from_array([l_curr[ix + 1], l_curr[ix + 2]]);
        let u = F64x2::from_array([l_prev[ix], l_prev[ix + 1]]);
        let dn = F64x2::from_array([l_next[ix], l_next[ix + 1]]);
        let gain = w_c * c + w_n * (l + r + u + dn);
        let d = gain - F64x2::from_array([r_curr[ix], r_curr[ix + 1]]);
        max_abs_v = max_abs_v.max(d.abs());
        let next = (F64x2::from_array([s_curr[ix], s_curr[ix + 1]]) + d).max(zero);
        max_h_v = max_h_v.max(next);
        let [n0, n1] = next.to_array();
        if CHECK_STEEP {
            let prev_v = F64x2::new(prev_s, n0);
            max_margin_v = max_margin_v.max((prev_v - drop_v) - next);
            prev_s = n1;
        }
        s_curr[ix] = n0;
        s_curr[ix + 1] = n1;
        vol = (vol + n0) + n1;
        off += 2;
    }

    let [ma0, ma1] = max_abs_v.to_array();
    max_abs = max_abs.max(ma0).max(ma1);
    let [mh0, mh1] = max_h_v.to_array();
    mh = mh.max(mh0).max(mh1);
    let mut any_steep = if CHECK_STEEP {
        let [sm0, sm1] = max_margin_v.to_array();
        sm0 > 0.0 || sm1 > 0.0
    } else {
        false
    };

    if simd_len < inner {
        let ix = 1 + simd_len;
        let gain =
            0.68 * l_curr[ix] + 0.08 * (l_curr[ix - 1] + l_curr[ix + 1] + l_prev[ix] + l_next[ix]);
        let next = apply_splash_edge(
            gain,
            r_curr[ix],
            &mut s_curr[ix],
            &mut max_abs,
            &mut vol,
            &mut mh,
        );
        if CHECK_STEEP && (prev_s - drop) > next + 1e-9 {
            any_steep = true;
        }
        prev_s = next;
    }

    let last = nx - 1;
    let gain_last =
        0.68 * l_curr[last] + 0.08 * (l_curr[last - 1] + l_curr[0] + l_prev[last] + l_next[last]);
    let s_last = apply_splash_edge(
        gain_last,
        r_curr[last],
        &mut s_curr[last],
        &mut max_abs,
        &mut vol,
        &mut mh,
    );
    if CHECK_STEEP && ((prev_s - drop) > s_last + 1e-9 || (s_last - drop) > s0 + 1e-9) {
        any_steep = true;
    }

    *vol_sum = vol;
    *max_abs_delta = max_abs;
    *max_h = mh;
    any_steep
}

pub(crate) fn apply_flat_x_splash_periodic<const USE_SIMD: bool>(
    nx: usize,
    nz: usize,
    landed_buf: &[f64],
    removed_buf: &[f64],
    sand: &mut [f64],
) -> (f64, f64, f64) {
    let mut max_abs_delta = 0.0f64;
    let mut vol_sum = 0.0f64;
    let mut max_h = 0.0f64;
    for iz in (1..nz).chain(core::iter::once(0)) {
        let row = iz * nx;
        let prev_row = if iz > 0 { row - nx } else { (nz - 1) * nx };
        let next_row = if iz + 1 < nz { row + nx } else { 0 };
        if USE_SIMD {
            let _ = apply_splash_row_periodic_simd::<false>(
                nx,
                &landed_buf[prev_row..prev_row + nx],
                &landed_buf[row..row + nx],
                &landed_buf[next_row..next_row + nx],
                &removed_buf[row..row + nx],
                &mut sand[row..row + nx],
                0.0,
                &mut max_abs_delta,
                &mut vol_sum,
                &mut max_h,
            );
        } else {
            for ix in 0..nx {
                let idx = row + ix;
                let left = if ix > 0 { idx - 1 } else { row + nx - 1 };
                let right = if ix + 1 < nx { idx + 1 } else { row };
                let gain = 0.68 * landed_buf[idx]
                    + 0.08
                        * (landed_buf[left]
                            + landed_buf[right]
                            + landed_buf[prev_row + ix]
                            + landed_buf[next_row + ix]);
                apply_splash_edge(
                    gain,
                    removed_buf[idx],
                    &mut sand[idx],
                    &mut max_abs_delta,
                    &mut vol_sum,
                    &mut max_h,
                );
            }
        }
    }
    (max_abs_delta, vol_sum, max_h)
}

/// Applies periodic splash updates across the full grid without steepness or
/// summary stat tracking when repose relaxation will run immediately after.
pub(crate) fn apply_flat_x_splash_periodic_fast(
    nx: usize,
    nz: usize,
    landed_buf: &[f64],
    removed_buf: &[f64],
    sand: &mut [f64],
) {
    if nx < 2 || nz < 2 {
        let _ = apply_flat_x_splash_periodic::<false>(nx, nz, landed_buf, removed_buf, sand);
        return;
    }
    for iz in 0..nz {
        let row = iz * nx;
        let row_prev = if iz == 0 { (nz - 1) * nx } else { row - nx };
        let row_next = if iz + 1 == nz { 0 } else { row + nx };
        apply_splash_row_periodic_fast(
            nx,
            &landed_buf[row_prev..row_prev + nx],
            &landed_buf[row..row + nx],
            &landed_buf[row_next..row_next + nx],
            &removed_buf[row..row + nx],
            &mut sand[row..row + nx],
        );
    }
}

pub(crate) fn apply_flat_x_splash_closed(
    nx: usize,
    nz: usize,
    landed_buf: &[f64],
    removed_buf: &[f64],
    sand: &mut [f64],
) -> (f64, f64, f64) {
    let mut max_abs_delta = 0.0f64;
    let mut vol_sum = 0.0f64;
    let mut max_h = 0.0f64;
    for iz in 0..nz {
        let row = iz * nx;
        let has_u = iz > 0;
        let has_d = iz + 1 < nz;
        for ix in 0..nx {
            let idx = row + ix;
            let has_l = ix > 0;
            let has_r = ix + 1 < nx;
            let nbr_count =
                usize::from(has_l) + usize::from(has_r) + usize::from(has_u) + usize::from(has_d);
            let mut gain = (1.0 - 0.08 * (nbr_count as f64)) * landed_buf[idx];
            if has_l {
                gain += 0.08 * landed_buf[idx - 1];
            }
            if has_r {
                gain += 0.08 * landed_buf[idx + 1];
            }
            if has_u {
                gain += 0.08 * landed_buf[idx - nx];
            }
            if has_d {
                gain += 0.08 * landed_buf[idx + nx];
            }
            apply_splash_edge(
                gain,
                removed_buf[idx],
                &mut sand[idx],
                &mut max_abs_delta,
                &mut vol_sum,
                &mut max_h,
            );
        }
    }
    (max_abs_delta, vol_sum, max_h)
}
