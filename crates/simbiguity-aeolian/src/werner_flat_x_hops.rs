//! Native-only per-row `+X` periodic saltation hop kernels for the L1-streaming
//! flat-bedrock Werner transport pass.

use simbiguity_math::simd::F64x2;

use crate::werner::FastStepRng;
use crate::werner_flat_x::MAX_BOUNCES;

#[derive(Clone, Copy)]
pub(crate) struct HopParams {
    pub(crate) nx: usize,
    pub(crate) hop_cells: usize,
    pub(crate) inv_cell: f64,
    pub(crate) base_slab: f64,
    pub(crate) p_bed_u32: u32,
    pub(crate) p_bare_u32: u32,
    pub(crate) cdf_bed: [u32; 7],
}

#[inline(always)]
pub(crate) fn sample_bounces(u: u32, cdf: &[u32; 7]) -> usize {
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
fn bounce_target_pos_x_periodic<const POW2: bool, const ANY_BARE: bool>(
    ix: usize,
    p: &HopParams,
    sand_row: &[f64],
    shadow_row: &[u8],
    fast_rng: &mut FastStepRng,
) -> usize {
    let nx = p.nx;
    let hop_cells = p.hop_cells;
    let mask = nx - 1;
    let mut lx = ix;
    for bounce in 0..MAX_BOUNCES {
        if POW2 {
            lx = (lx + hop_cells) & mask;
        } else {
            lx += hop_cells;
            if lx >= nx {
                lx -= nx;
            }
        }
        if shadow_row[lx] != 0 || bounce + 1 == MAX_BOUNCES {
            break;
        }
        let thresh = if ANY_BARE && sand_row[lx] <= 1e-9 {
            p.p_bare_u32
        } else {
            p.p_bed_u32
        };
        if fast_rng.next_u32() <= thresh {
            break;
        }
    }
    lx
}

#[inline(always)]
pub(crate) fn compute_row_hops_cdf_fast_simd(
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
fn compute_row_hops_shadowed<const POW2: bool, const ANY_BARE: bool>(
    p: &HopParams,
    sand_row: &[f64],
    shadow_row: &[u8],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> (usize, bool) {
    let nx = p.nx;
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
        let lx =
            bounce_target_pos_x_periodic::<POW2, ANY_BARE>(ix, p, sand_row, shadow_row, fast_rng);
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

#[inline(always)]
pub(crate) fn compute_row_hops_pos_x_periodic(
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

    let any_bare = sand_row.iter().any(|&h| h <= 1e-9);
    let pow2 = nx.is_power_of_two();
    match (pow2, any_bare) {
        (true, false) => compute_row_hops_shadowed::<true, false>(
            p, sand_row, shadow_row, rem_row, land_row, fast_rng,
        ),
        (true, true) => compute_row_hops_shadowed::<true, true>(
            p, sand_row, shadow_row, rem_row, land_row, fast_rng,
        ),
        (false, false) => compute_row_hops_shadowed::<false, false>(
            p, sand_row, shadow_row, rem_row, land_row, fast_rng,
        ),
        (false, true) => compute_row_hops_shadowed::<false, true>(
            p, sand_row, shadow_row, rem_row, land_row, fast_rng,
        ),
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_core::Rng;

    use super::*;
    use crate::werner_flat_x::build_geometric_cdf;

    /// Verifies `sample_bounces` spans `1..=8` monotonically across CDF bins.
    #[test]
    fn sample_bounces_covers_all_bins() {
        let cdf = build_geometric_cdf(0.6);
        assert_eq!(sample_bounces(0, &cdf), 1);
        assert_eq!(sample_bounces(cdf[0] + 1, &cdf), 2);
        assert_eq!(sample_bounces(cdf[2] + 1, &cdf), 4);
        assert_eq!(sample_bounces(u32::MAX, &cdf), MAX_BOUNCES);
    }

    /// Verifies `compute_row_hops_pos_x_periodic` conserves mass across fast
    /// CDF, power-of-two shadowed, bare-patch, and non-power-of-two rows.
    #[test]
    fn compute_row_hops_conserves_mass_across_row_modes() {
        let cdf = build_geometric_cdf(0.6);
        for &(nx, has_shadow, has_bare) in &[
            (64usize, false, false),
            (64, true, false),
            (64, true, true),
            (37, true, true),
        ] {
            let hp = HopParams {
                nx,
                hop_cells: 3,
                inv_cell: 1.0,
                base_slab: 0.05,
                p_bed_u32: (0.6 * u32::MAX as f64) as u32,
                p_bare_u32: (0.4 * u32::MAX as f64) as u32,
                cdf_bed: cdf,
            };
            let mut sand = vec![0.5; nx];
            if has_bare {
                sand[5] = 0.0;
            }
            let mut shadow = vec![0u8; nx];
            if has_shadow {
                shadow[10] = 1;
            }
            let mut rem = vec![0.0; nx];
            let mut land = vec![0.0; nx];
            let mut rng = Rng::new(42);
            let mut frng = FastStepRng::from_rng(&mut rng);
            let (active, moved) = compute_row_hops_pos_x_periodic(
                &hp, &sand, &shadow, &mut rem, &mut land, &mut frng,
            );
            assert!(moved);
            assert!(active > 0);
            let sum_rem: f64 = rem.iter().sum();
            let sum_land: f64 = land.iter().sum();
            assert!((sum_rem - sum_land).abs() < 1e-12);
        }
    }
}
