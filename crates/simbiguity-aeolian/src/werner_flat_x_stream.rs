//! L1-streaming periodic `+X` flat-bedrock transport pass using SIMD splash,
//! exact shadow fast-skip, and fused D8 row-pair slope reduction.

use simbiguity_math::float::atan;
use simbiguity_math::simd::F64x2;
use simbiguity_math::stencil::{max_d8_row_pair, EdgeMode};

use crate::transport::TAN_SHADOW_ANGLE;
use crate::werner::FastStepRng;
use crate::werner_flat_x::{build_geometric_cdf, FlatXStepResult, MAX_BOUNCES};
use crate::werner_flat_x_splash::apply_splash_row_periodic_simd;

#[derive(Clone, Copy)]
struct HopParams {
    nx: usize,
    hop_cells: usize,
    inv_cell: f64,
    base_slab: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    cdf_bed: [u32; 7],
}

#[inline(always)]
fn sample_bounces(u: u32, cdf: &[u32; 7]) -> usize {
    let mut b = 1usize + usize::from(u > cdf[0]) + usize::from(u > cdf[1]);
    if u > cdf[2] {
        b += 1
            + usize::from(u > cdf[3])
            + usize::from(u > cdf[4])
            + usize::from(u > cdf[5])
            + usize::from(u > cdf[6]);
    }
    b
}

#[inline(always)]
fn compute_row_hops_cdf_fast_simd(
    p: &HopParams,
    sand_row: &[f64],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> bool {
    let nx = p.nx;
    let hop_cells = p.hop_cells;
    let h0 = sand_row[0];
    let s0 = ((h0 - sand_row[nx - 1]) * p.inv_cell).clamp(-0.25, 0.25);
    let slab0 = (p.base_slab * (1.0 + 0.6 * s0)).min(h0);
    let b0 = sample_bounces(fast_rng.next_u32(), &p.cdf_bed);
    rem_row[0] = slab0;
    land_row[b0 * hop_cells] += slab0;

    let inv_cell_v = F64x2::splat(p.inv_cell);
    let neg_025 = F64x2::splat(-0.25);
    let pos_025 = F64x2::splat(0.25);
    let one = F64x2::splat(1.0);
    let k06 = F64x2::splat(0.6);
    let base_slab_v = F64x2::splat(p.base_slab);

    let max_hop = MAX_BOUNCES * hop_cells;
    let safe_end = nx.saturating_sub(max_hop);
    let mut ix = 1;
    while ix + 2 <= safe_end {
        let h_curr = F64x2::from_array([sand_row[ix], sand_row[ix + 1]]);
        let h_prev = F64x2::from_array([sand_row[ix - 1], sand_row[ix]]);
        let slope = ((h_curr - h_prev) * inv_cell_v).clamp(neg_025, pos_025);
        let [sa, sb] = (base_slab_v * (one + k06 * slope)).min(h_curr).to_array();
        let ba = sample_bounces(fast_rng.next_u32(), &p.cdf_bed);
        let bb = sample_bounces(fast_rng.next_u32(), &p.cdf_bed);
        rem_row[ix] = sa;
        rem_row[ix + 1] = sb;
        land_row[ix + ba * hop_cells] += sa;
        land_row[ix + 1 + bb * hop_cells] += sb;
        ix += 2;
    }
    while ix + 2 <= nx {
        let h_curr = F64x2::from_array([sand_row[ix], sand_row[ix + 1]]);
        let h_prev = F64x2::from_array([sand_row[ix - 1], sand_row[ix]]);
        let slope = ((h_curr - h_prev) * inv_cell_v).clamp(neg_025, pos_025);
        let [sa, sb] = (base_slab_v * (one + k06 * slope)).min(h_curr).to_array();
        let mut lxa = ix + sample_bounces(fast_rng.next_u32(), &p.cdf_bed) * hop_cells;
        if lxa >= nx {
            lxa -= nx;
        }
        let mut lxb = ix + 1 + sample_bounces(fast_rng.next_u32(), &p.cdf_bed) * hop_cells;
        if lxb >= nx {
            lxb -= nx;
        }
        rem_row[ix] = sa;
        rem_row[ix + 1] = sb;
        land_row[lxa] += sa;
        land_row[lxb] += sb;
        ix += 2;
    }
    if ix < nx {
        let h_loose = sand_row[ix];
        let slope = ((h_loose - sand_row[ix - 1]) * p.inv_cell).clamp(-0.25, 0.25);
        let slab = (p.base_slab * (1.0 + 0.6 * slope)).min(h_loose);
        let mut lx = ix + sample_bounces(fast_rng.next_u32(), &p.cdf_bed) * hop_cells;
        if lx >= nx {
            lx -= nx;
        }
        rem_row[ix] = slab;
        land_row[lx] += slab;
    }
    true
}

#[inline(always)]
fn compute_row_hops_pos_x_periodic(
    p: &HopParams,
    sand_row: &[f64],
    shadow_row: &[u8],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> (usize, bool) {
    let nx = p.nx;
    let hop_cells = p.hop_cells;
    land_row.fill(0.0);

    let no_shadow = !shadow_row.iter().any(|&s| s != 0);
    if no_shadow && nx > MAX_BOUNCES * hop_cells && !sand_row.iter().any(|&h| h <= 1e-9) {
        if p.base_slab * 0.85 > 1e-15 {
            let moved = compute_row_hops_cdf_fast_simd(p, sand_row, rem_row, land_row, fast_rng);
            return (nx, moved);
        }
        let mut moved = false;
        let mut prev_h = sand_row[nx - 1];
        for ix in 0..nx {
            let h_loose = sand_row[ix];
            let slope = ((h_loose - prev_h) * p.inv_cell).clamp(-0.25, 0.25);
            prev_h = h_loose;
            let slab = (p.base_slab * (1.0 + 0.6 * slope)).min(h_loose);
            if slab <= 1e-15 {
                rem_row[ix] = 0.0;
                continue;
            }
            let mut lx = ix + sample_bounces(fast_rng.next_u32(), &p.cdf_bed) * hop_cells;
            if lx >= nx {
                lx -= nx;
            }
            rem_row[ix] = slab;
            land_row[lx] += slab;
            moved = true;
        }
        return (nx, moved);
    }

    let mut active = 0usize;
    let mut moved = false;
    let mut prev_h = sand_row[nx - 1];
    for ix in 0..nx {
        let h_loose = sand_row[ix];
        let hu = prev_h;
        prev_h = h_loose;
        if shadow_row[ix] != 0 || h_loose <= 1e-12 {
            rem_row[ix] = 0.0;
            continue;
        }
        active += 1;
        let slope_boost = 1.0 + 0.6 * ((h_loose - hu) * p.inv_cell).clamp(-0.25, 0.25);
        let slab = (p.base_slab * slope_boost).min(h_loose);
        if slab <= 1e-15 {
            rem_row[ix] = 0.0;
            continue;
        }

        let mut lx = ix;
        for bounce in 0..MAX_BOUNCES {
            lx += hop_cells;
            if lx >= nx {
                lx -= nx;
            }
            if shadow_row[lx] != 0 || bounce + 1 == MAX_BOUNCES {
                break;
            }
            let thresh = if sand_row[lx] > 1e-9 {
                p.p_bed_u32
            } else {
                p.p_bare_u32
            };
            if fast_rng.next_u32() <= thresh {
                break;
            }
        }
        if lx != ix {
            rem_row[ix] = slab;
            land_row[lx] += slab;
            moved = true;
        } else {
            rem_row[ix] = 0.0;
        }
    }
    (active, moved)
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
fn finalize_streaming_wrap_rows(
    nx: usize,
    nz: usize,
    drop: f64,
    l_prev: &[f64],
    l_curr: &[f64],
    land_0: &[f64],
    land_1: &[f64],
    r_curr: &[f64],
    rem_0: &[f64],
    sand: &mut [f64],
    in_shadow: &mut [u8],
    max_abs_delta: &mut f64,
    vol_sum: &mut f64,
    max_h: &mut f64,
    max_card_diff: &mut f64,
    max_diag_diff: &mut f64,
) -> usize {
    let last_row = (nz - 1) * nx;
    let mut shadowed_total = apply_row_splash_and_shadow_pos_x_periodic(
        nx,
        drop,
        l_prev,
        l_curr,
        land_0,
        r_curr,
        &mut sand[last_row..(last_row + nx)],
        &mut in_shadow[last_row..(last_row + nx)],
        max_abs_delta,
        vol_sum,
        max_h,
    );
    accumulate_row_pair_slope_periodic(
        &sand[(last_row - nx)..last_row],
        &sand[last_row..(last_row + nx)],
        max_card_diff,
        max_diag_diff,
    );

    shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
        nx,
        drop,
        l_curr,
        land_0,
        land_1,
        rem_0,
        &mut sand[..nx],
        &mut in_shadow[..nx],
        max_abs_delta,
        vol_sum,
        max_h,
    );
    accumulate_row_pair_slope_periodic(
        &sand[last_row..(last_row + nx)],
        &sand[..nx],
        max_card_diff,
        max_diag_diff,
    );
    accumulate_row_pair_slope_periodic(
        &sand[..nx],
        &sand[nx..(2 * nx)],
        max_card_diff,
        max_diag_diff,
    );
    shadowed_total
}

/// Runs the fused L1-streaming periodic `+X` transport, splash, shadow, and
/// slope pass across all rows.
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

    let mut max_abs_delta = 0.0f64;
    let mut vol_sum = 0.0f64;
    let mut max_h = 0.0f64;
    let mut shadowed_total = 0usize;
    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;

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

        let row = iz * nx;
        shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
            nx,
            drop,
            l_prev,
            l_curr,
            l_next,
            r_curr,
            &mut sand[row..(row + nx)],
            &mut in_shadow[row..(row + nx)],
            &mut max_abs_delta,
            &mut vol_sum,
            &mut max_h,
        );
        if iz >= 2 {
            accumulate_row_pair_slope_periodic(
                &sand[(row - nx)..row],
                &sand[row..(row + nx)],
                &mut max_card_diff,
                &mut max_diag_diff,
            );
        }

        core::mem::swap(&mut l_prev, &mut l_curr);
        core::mem::swap(&mut l_curr, &mut l_next);
        core::mem::swap(&mut r_curr, &mut r_next);
    }

    shadowed_total += finalize_streaming_wrap_rows(
        nx,
        nz,
        drop,
        l_prev,
        l_curr,
        land_0,
        land_1,
        r_curr,
        rem_0,
        sand,
        in_shadow,
        &mut max_abs_delta,
        &mut vol_sum,
        &mut max_h,
        &mut max_card_diff,
        &mut max_diag_diff,
    );

    let mean_flux = (active_count as f64 * mass_flux) / (n as f64);
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 * inv_cell;
    let max_tan = (max_card_diff * inv_cell).max(max_diag_diff * inv_diag);
    FlatXStepResult {
        mean_flux,
        moved: any_moved,
        max_abs_delta,
        vol_sum,
        max_h,
        shadowed_count: Some(shadowed_total),
        max_slope_deg: Some(atan(max_tan).to_degrees()),
    }
}
