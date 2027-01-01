//! L1-streaming periodic `+X` flat-bedrock transport pass using SIMD splash,
//! exact shadow fast-skip, and fused D8 row-pair slope reduction.

use simbiguity_math::float::atan;
use simbiguity_math::stencil::{max_d8_row_pair, EdgeMode};

use crate::transport::TAN_SHADOW_ANGLE;
use crate::werner::FastStepRng;
use crate::werner_flat_x::{build_geometric_cdf, FlatXStepResult};
use crate::werner_flat_x_hops::{compute_row_hops_pos_x_periodic, HopParams};
use crate::werner_flat_x_splash::{apply_splash_row_periodic_fast, apply_splash_row_periodic_simd};

#[derive(Default)]
struct StreamMetrics {
    max_abs_delta: f64,
    vol_sum: f64,
    max_h: f64,
    shadowed_total: usize,
    max_card_diff: f64,
    max_diag_diff: f64,
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn apply_row_splash_and_shadow_pos_x_periodic(
    nx: usize,
    drop: f64,
    l_prev: &[f64],
    l_curr: &[f64],
    l_next: &[f64],
    r_curr: &[f64],
    s_curr: &mut [f64],
    sh_curr: &mut [u8],
    max_abs_delta: &mut f64,
    vol_sum: &mut f64,
    max_h: &mut f64,
) -> usize {
    let any_steep = apply_splash_row_periodic_simd::<true>(
        nx,
        l_prev,
        l_curr,
        l_next,
        r_curr,
        s_curr,
        drop,
        max_abs_delta,
        vol_sum,
        max_h,
    );

    if !any_steep {
        sh_curr.fill(0);
        return 0;
    }

    let mut shadowed = 0usize;
    let mut ray_h = f64::NEG_INFINITY;
    for ix in 0..nx {
        let surf_h = s_curr[ix];
        let next_ray = ray_h - drop;
        if next_ray > surf_h + 1e-9 {
            sh_curr[ix] = 1;
            ray_h = next_ray;
            shadowed += 1;
        } else {
            sh_curr[ix] = 0;
            ray_h = surf_h;
        }
    }
    for ix in 0..nx {
        let next_ray = ray_h - drop;
        if next_ray <= s_curr[ix] + 1e-9 {
            break;
        }
        if sh_curr[ix] == 0 {
            sh_curr[ix] = 1;
            shadowed += 1;
        }
        ray_h = next_ray;
    }
    shadowed
}

#[inline(always)]
fn accumulate_row_pair_slope_periodic(
    s_top: &[f64],
    s_bot: &[f64],
    max_card_diff: &mut f64,
    max_diag_diff: &mut f64,
) {
    let (mc, md) = max_d8_row_pair(s_top, s_bot, EdgeMode::Periodic);
    if mc > *max_card_diff {
        *max_card_diff = mc;
    }
    if md > *max_diag_diff {
        *max_diag_diff = md;
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn process_streaming_interior_row(
    iz: usize,
    nx: usize,
    drop: f64,
    compute_shadow_and_slope: bool,
    l_prev: &[f64],
    l_curr: &[f64],
    l_next: &[f64],
    r_curr: &[f64],
    sand: &mut [f64],
    in_shadow: &mut [u8],
    metrics: &mut StreamMetrics,
) {
    let row = iz * nx;
    if compute_shadow_and_slope {
        metrics.shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
            nx,
            drop,
            l_prev,
            l_curr,
            l_next,
            r_curr,
            &mut sand[row..(row + nx)],
            &mut in_shadow[row..(row + nx)],
            &mut metrics.max_abs_delta,
            &mut metrics.vol_sum,
            &mut metrics.max_h,
        );
        if iz >= 2 {
            accumulate_row_pair_slope_periodic(
                &sand[(row - nx)..row],
                &sand[row..(row + nx)],
                &mut metrics.max_card_diff,
                &mut metrics.max_diag_diff,
            );
        }
    } else {
        apply_splash_row_periodic_fast(
            nx,
            l_prev,
            l_curr,
            l_next,
            r_curr,
            &mut sand[row..(row + nx)],
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_streaming_wrap_rows(
    nx: usize,
    nz: usize,
    drop: f64,
    compute_shadow_and_slope: bool,
    l_prev: &[f64],
    l_curr: &[f64],
    land_0: &[f64],
    land_1: &[f64],
    r_curr: &[f64],
    rem_0: &[f64],
    sand: &mut [f64],
    in_shadow: &mut [u8],
    metrics: &mut StreamMetrics,
) {
    let last_row = (nz - 1) * nx;
    if !compute_shadow_and_slope {
        apply_splash_row_periodic_fast(
            nx,
            l_prev,
            l_curr,
            land_0,
            r_curr,
            &mut sand[last_row..(last_row + nx)],
        );
        apply_splash_row_periodic_fast(nx, l_curr, land_0, land_1, rem_0, &mut sand[..nx]);
        return;
    }

    metrics.shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
        nx,
        drop,
        l_prev,
        l_curr,
        land_0,
        r_curr,
        &mut sand[last_row..(last_row + nx)],
        &mut in_shadow[last_row..(last_row + nx)],
        &mut metrics.max_abs_delta,
        &mut metrics.vol_sum,
        &mut metrics.max_h,
    );
    accumulate_row_pair_slope_periodic(
        &sand[(last_row - nx)..last_row],
        &sand[last_row..(last_row + nx)],
        &mut metrics.max_card_diff,
        &mut metrics.max_diag_diff,
    );

    metrics.shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
        nx,
        drop,
        l_curr,
        land_0,
        land_1,
        rem_0,
        &mut sand[..nx],
        &mut in_shadow[..nx],
        &mut metrics.max_abs_delta,
        &mut metrics.vol_sum,
        &mut metrics.max_h,
    );
    accumulate_row_pair_slope_periodic(
        &sand[last_row..(last_row + nx)],
        &sand[..nx],
        &mut metrics.max_card_diff,
        &mut metrics.max_diag_diff,
    );
    accumulate_row_pair_slope_periodic(
        &sand[..nx],
        &sand[nx..(2 * nx)],
        &mut metrics.max_card_diff,
        &mut metrics.max_diag_diff,
    );
}

/// Runs the fused L1-streaming periodic `+X` transport, splash, shadow, and
/// slope pass across all rows. When `compute_shadow_and_slope` is `false`
/// (because the caller already knows angle-of-repose relaxation will run next),
/// the per-row shadow sweep and D8 slope reduction are skipped.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_flat_x_streaming_periodic(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    mass_flux: f64,
    inv_cell: f64,
    hop_cells: usize,
    base_slab: f64,
    p_bed: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    compute_shadow_and_slope: bool,
    in_shadow: &mut [u8],
    sand: &mut [f64],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> FlatXStepResult {
    let n = nx * nz;
    let drop = (cell_size / wx.abs()) * TAN_SHADOW_ANGLE;
    let hp = HopParams {
        nx,
        hop_cells,
        inv_cell,
        base_slab,
        p_bed_u32,
        p_bare_u32,
        cdf_bed: build_geometric_cdf(p_bed),
    };

    let (land_0, rest_l) = landed_buf.split_at_mut(nx);
    let (land_1, rest_l) = rest_l.split_at_mut(nx);
    let (slot_a, rest_l) = rest_l.split_at_mut(nx);
    let (slot_b, rest_l) = rest_l.split_at_mut(nx);
    let slot_c = &mut rest_l[..nx];

    let (rem_0, rest_r) = removed_buf.split_at_mut(nx);
    let (mut r_curr, rest_r) = rest_r.split_at_mut(nx);
    let mut r_next = &mut rest_r[..nx];

    let (a0, m0) = compute_row_hops_pos_x_periodic(
        &hp,
        &sand[..nx],
        &in_shadow[..nx],
        rem_0,
        land_0,
        fast_rng,
    );
    let (a1, m1) = compute_row_hops_pos_x_periodic(
        &hp,
        &sand[nx..(2 * nx)],
        &in_shadow[nx..(2 * nx)],
        r_curr,
        land_1,
        fast_rng,
    );
    let mut active_count = a0 + a1;
    let mut any_moved = m0 | m1;

    slot_a.copy_from_slice(land_0);
    slot_b.copy_from_slice(land_1);
    let mut l_prev: &mut [f64] = slot_a;
    let mut l_curr: &mut [f64] = slot_b;
    let mut l_next: &mut [f64] = slot_c;
    let mut metrics = StreamMetrics::default();

    for iz in 1..(nz - 1) {
        let next_row = (iz + 1) * nx;
        let (ai, mi) = compute_row_hops_pos_x_periodic(
            &hp,
            &sand[next_row..(next_row + nx)],
            &in_shadow[next_row..(next_row + nx)],
            r_next,
            l_next,
            fast_rng,
        );
        active_count += ai;
        any_moved |= mi;

        process_streaming_interior_row(
            iz,
            nx,
            drop,
            compute_shadow_and_slope,
            l_prev,
            l_curr,
            l_next,
            r_curr,
            sand,
            in_shadow,
            &mut metrics,
        );

        core::mem::swap(&mut l_prev, &mut l_curr);
        core::mem::swap(&mut l_curr, &mut l_next);
        core::mem::swap(&mut r_curr, &mut r_next);
    }

    finalize_streaming_wrap_rows(
        nx,
        nz,
        drop,
        compute_shadow_and_slope,
        l_prev,
        l_curr,
        land_0,
        land_1,
        r_curr,
        rem_0,
        sand,
        in_shadow,
        &mut metrics,
    );

    let mean_flux = (active_count as f64 * mass_flux) / (n as f64);
    let (shadowed_count, max_slope_deg) = if compute_shadow_and_slope {
        let inv_diag = core::f64::consts::FRAC_1_SQRT_2 * inv_cell;
        let max_tan = (metrics.max_card_diff * inv_cell).max(metrics.max_diag_diff * inv_diag);
        (
            Some(metrics.shadowed_total),
            Some(atan(max_tan).to_degrees()),
        )
    } else {
        (None, None)
    };
    FlatXStepResult {
        mean_flux,
        moved: any_moved,
        max_abs_delta: metrics.max_abs_delta,
        vol_sum: metrics.vol_sum,
        max_h: metrics.max_h,
        shadowed_count,
        max_slope_deg,
    }
}
