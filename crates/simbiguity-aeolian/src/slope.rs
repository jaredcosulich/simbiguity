//! Steepest-descent D8 surface slope measurement for aeolian heightfields.

use simbiguity_math::float::atan;
use simbiguity_math::simd::F64x2;
use simbiguity_math::stencil::{max_d8_row_pair, EdgeMode};

use crate::werner::{map_coord, BoundaryMode};

#[allow(clippy::too_many_arguments)]
fn accumulate_edge_slopes_with_bedrock(
    iz: usize,
    nx: usize,
    nz: usize,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &[f64],
    max_card_diff: &mut f64,
    max_diag_diff: &mut f64,
) {
    let row = iz * nx;
    for ix in [0usize, nx - 1] {
        let idx = row + ix;
        let hi = bedrock[idx] + sand[idx];
        let ix_i = ix as isize;
        let iz_i = iz as isize;
        for &(dx, dz, is_diag) in &[
            (1isize, 0isize, false),
            (0, 1, false),
            (1, 1, true),
            (-1, 1, true),
        ] {
            if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
                let d = (hi - (bedrock[ni] + sand[ni])).abs();
                if is_diag {
                    if d > *max_diag_diff {
                        *max_diag_diff = d;
                    }
                } else if d > *max_card_diff {
                    *max_card_diff = d;
                }
            }
        }
    }
}

/// Computes the maximum D8 steepest-descent slope angle (degrees) across the
/// surface `bedrock + sand`, respecting `boundary`.
pub fn max_slope_deg(
    nx: usize,
    nz: usize,
    cell_size: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &[f64],
) -> f64 {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;

    let mut mc_v = F64x2::splat(0.0);
    let mut md_v = F64x2::splat(0.0);
    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;
    let inner = nx - 2;
    let simd_len = inner & !1;

    for iz in 0..nz {
        let row = iz * nx;
        let next_row = if iz + 1 < nz {
            Some(row + nx)
        } else if boundary == BoundaryMode::Periodic {
            Some(0)
        } else {
            None
        };

        let b_cur = &bedrock[row..row + nx];
        let s_cur = &sand[row..row + nx];

        if let Some(nr) = next_row {
            let b_nxt = &bedrock[nr..nr + nx];
            let s_nxt = &sand[nr..nr + nx];
            let mut off = 0;
            while off < simd_len {
                let ix = 1 + off;
                let hi = F64x2::from_array([b_cur[ix], b_cur[ix + 1]])
                    + F64x2::from_array([s_cur[ix], s_cur[ix + 1]]);
                let h_e = F64x2::from_array([b_cur[ix + 1], b_cur[ix + 2]])
                    + F64x2::from_array([s_cur[ix + 1], s_cur[ix + 2]]);
                let h_s = F64x2::from_array([b_nxt[ix], b_nxt[ix + 1]])
                    + F64x2::from_array([s_nxt[ix], s_nxt[ix + 1]]);
                let h_se = F64x2::from_array([b_nxt[ix + 1], b_nxt[ix + 2]])
                    + F64x2::from_array([s_nxt[ix + 1], s_nxt[ix + 2]]);
                let h_sw = F64x2::from_array([b_nxt[ix - 1], b_nxt[ix]])
                    + F64x2::from_array([s_nxt[ix - 1], s_nxt[ix]]);
                mc_v = mc_v.max((hi - h_e).abs().max((hi - h_s).abs()));
                md_v = md_v.max((hi - h_se).abs().max((hi - h_sw).abs()));
                off += 2;
            }
            if simd_len < inner {
                let ix = 1 + simd_len;
                let hi = b_cur[ix] + s_cur[ix];
                let d_e = (hi - (b_cur[ix + 1] + s_cur[ix + 1])).abs();
                let d_s = (hi - (b_nxt[ix] + s_nxt[ix])).abs();
                let d_se = (hi - (b_nxt[ix + 1] + s_nxt[ix + 1])).abs();
                let d_sw = (hi - (b_nxt[ix - 1] + s_nxt[ix - 1])).abs();
                max_card_diff = max_card_diff.max(d_e.max(d_s));
                max_diag_diff = max_diag_diff.max(d_se.max(d_sw));
            }
        } else {
            let mut off = 0;
            while off < simd_len {
                let ix = 1 + off;
                let hi = F64x2::from_array([b_cur[ix], b_cur[ix + 1]])
                    + F64x2::from_array([s_cur[ix], s_cur[ix + 1]]);
                let h_e = F64x2::from_array([b_cur[ix + 1], b_cur[ix + 2]])
                    + F64x2::from_array([s_cur[ix + 1], s_cur[ix + 2]]);
                mc_v = mc_v.max((hi - h_e).abs());
                off += 2;
            }
            if simd_len < inner {
                let ix = 1 + simd_len;
                let hi = b_cur[ix] + s_cur[ix];
                let d_e = (hi - (b_cur[ix + 1] + s_cur[ix + 1])).abs();
                max_card_diff = max_card_diff.max(d_e);
            }
        }

        accumulate_edge_slopes_with_bedrock(
            iz,
            nx,
            nz,
            boundary,
            bedrock,
            sand,
            &mut max_card_diff,
            &mut max_diag_diff,
        );
    }

    let [mc0, mc1] = mc_v.to_array();
    let [md0, md1] = md_v.to_array();
    max_card_diff = max_card_diff.max(mc0).max(mc1);
    max_diag_diff = max_diag_diff.max(md0).max(md1);

    let max_tan = (max_card_diff * inv_card).max(max_diag_diff * inv_diag);
    atan(max_tan).to_degrees()
}

/// Fast-path [`max_slope_deg`] when bedrock is identically flat zero everywhere,
/// delegating row-pair D8 slope checks to [`simbiguity_math::stencil::max_d8_row_pair`].
pub(crate) fn max_slope_deg_flat(
    nx: usize,
    nz: usize,
    cell_size: f64,
    boundary: BoundaryMode,
    sand: &[f64],
) -> f64 {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;
    let x_mode = match boundary {
        BoundaryMode::Periodic => EdgeMode::Periodic,
        BoundaryMode::Closed => EdgeMode::Clamp,
    };

    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;

    for iz in 0..nz {
        let row = iz * nx;
        let next_row = if iz + 1 < nz {
            Some(row + nx)
        } else if boundary == BoundaryMode::Periodic {
            Some(0)
        } else {
            None
        };

        let s_curr = &sand[row..(row + nx)];
        if let Some(nr) = next_row {
            let s_next = &sand[nr..(nr + nx)];
            let (mc, md) = max_d8_row_pair(s_curr, s_next, x_mode);
            if mc > max_card_diff {
                max_card_diff = mc;
            }
            if md > max_diag_diff {
                max_diag_diff = md;
            }
        } else {
            let mut mc_v = F64x2::splat(0.0);
            let pairs = (nx - 1) & !1;
            let mut ix = 0;
            while ix < pairs {
                let hi = F64x2::from_array([s_curr[ix], s_curr[ix + 1]]);
                let h_e = F64x2::from_array([s_curr[ix + 1], s_curr[ix + 2]]);
                mc_v = mc_v.max((hi - h_e).abs());
                ix += 2;
            }
            let [m0, m1] = mc_v.to_array();
            max_card_diff = max_card_diff.max(m0).max(m1);
            if pairs < nx - 1 {
                let d_e = (s_curr[pairs] - s_curr[pairs + 1]).abs();
                if d_e > max_card_diff {
                    max_card_diff = d_e;
                }
            }
        }
    }

    let max_tan = (max_card_diff * inv_card).max(max_diag_diff * inv_diag);
    atan(max_tan).to_degrees()
}

/// Scalar reference twin of [`max_slope_deg_flat`].
pub(crate) fn max_slope_deg_flat_scalar(
    nx: usize,
    nz: usize,
    cell_size: f64,
    boundary: BoundaryMode,
    sand: &[f64],
) -> f64 {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;

    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;

    for iz in 0..nz {
        let row = iz * nx;
        let next_row = if iz + 1 < nz {
            Some(row + nx)
        } else if boundary == BoundaryMode::Periodic {
            Some(0)
        } else {
            None
        };

        if let Some(nr) = next_row {
            let s_curr = &sand[row..(row + nx)];
            let s_next = &sand[nr..(nr + nx)];
            for ix in 1..(nx - 1) {
                let hi = s_curr[ix];
                let d_e = (hi - s_curr[ix + 1]).abs();
                let d_s = (hi - s_next[ix]).abs();
                let d_se = (hi - s_next[ix + 1]).abs();
                let d_sw = (hi - s_next[ix - 1]).abs();
                let mc = d_e.max(d_s);
                let md = d_se.max(d_sw);
                if mc > max_card_diff {
                    max_card_diff = mc;
                }
                if md > max_diag_diff {
                    max_diag_diff = md;
                }
            }
        } else {
            let s_curr = &sand[row..(row + nx)];
            for ix in 1..(nx - 1) {
                let d_e = (s_curr[ix] - s_curr[ix + 1]).abs();
                if d_e > max_card_diff {
                    max_card_diff = d_e;
                }
            }
        }

        for ix in [0usize, nx - 1] {
            let idx = row + ix;
            let hi = sand[idx];
            let ix_i = ix as isize;
            let iz_i = iz as isize;
            for &(dx, dz, is_diag) in &[
                (1isize, 0isize, false),
                (0, 1, false),
                (1, 1, true),
                (-1, 1, true),
            ] {
                if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
                    let d = (hi - sand[ni]).abs();
                    if is_diag {
                        if d > max_diag_diff {
                            max_diag_diff = d;
                        }
                    } else if d > max_card_diff {
                        max_card_diff = d;
                    }
                }
            }
        }
    }

    let max_tan = (max_card_diff * inv_card).max(max_diag_diff * inv_diag);
    atan(max_tan).to_degrees()
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// Verifies `max_slope_deg_flat` agrees bit-for-bit with `max_slope_deg_flat_scalar`
    /// and `max_slope_deg` (zero bedrock) across odd/even grid dimensions and both
    /// periodic and closed boundaries.
    #[test]
    fn max_slope_deg_flat_matches_scalar_and_general_bit_for_bit() {
        for boundary in [BoundaryMode::Periodic, BoundaryMode::Closed] {
            for (nx, nz) in [(2, 2), (5, 4), (8, 7), (11, 9)] {
                let n = nx * nz;
                let bedrock = vec![0.0; n];
                let sand: alloc::vec::Vec<f64> =
                    (0..n).map(|i| ((i * 31 + 7) % 53) as f64 * 0.04).collect();
                let s_flat = max_slope_deg_flat(nx, nz, 1.5, boundary, &sand);
                let s_scal = max_slope_deg_flat_scalar(nx, nz, 1.5, boundary, &sand);
                let s_gen = max_slope_deg(nx, nz, 1.5, boundary, &bedrock, &sand);
                assert_eq!(s_flat.to_bits(), s_scal.to_bits());
                assert_eq!(s_flat.to_bits(), s_gen.to_bits());
            }
        }
        assert_eq!(
            max_slope_deg_flat(1, 4, 1.0, BoundaryMode::Closed, &[0.0; 4]),
            0.0
        );
    }
}
