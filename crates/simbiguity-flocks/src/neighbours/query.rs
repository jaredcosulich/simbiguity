//! Fused topological k-nearest + short-range separation neighbourhood query
//! with octant-first cell pruning and exact coarse-cell summation order.

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use super::scan::{insert_sorted, is_visible_xyz};
use super::{cell_coords, sort_and_sum_keyed, CellNbrRanges, SpatialHash};

/// Octant-first visitation order over the 26 surrounding cells: the 7
/// near-octant cells (faces, edges, corner) are visited first so `thresh`
/// shrinks before testing whether the 19 far cells can be skipped altogether.
static OCT_ORDER: [(u8, u8, u8); 26] = [
    // 7 near-octant cells (faces, edges, corner)
    (0, 0, 1),
    (0, 1, 0),
    (1, 0, 0),
    (0, 1, 1),
    (1, 0, 1),
    (1, 1, 0),
    (1, 1, 1),
    // 19 far cells (at least one coordinate == 2)
    (0, 0, 2),
    (0, 1, 2),
    (0, 2, 0),
    (0, 2, 1),
    (0, 2, 2),
    (1, 0, 2),
    (1, 1, 2),
    (1, 2, 0),
    (1, 2, 1),
    (1, 2, 2),
    (2, 0, 0),
    (2, 0, 1),
    (2, 0, 2),
    (2, 1, 0),
    (2, 1, 1),
    (2, 1, 2),
    (2, 2, 0),
    (2, 2, 1),
    (2, 2, 2),
];

/// Computes the short-range separation push vector for one neighbour at offset
/// `(dx, dy, dz)` with squared distance `d2 < sep_reach^2`.
#[allow(clippy::too_many_arguments)]
fn separation_term(
    dx: f64,
    dy: f64,
    dz: f64,
    d2: f64,
    sep_r: f64,
    sep_reach: f64,
    inv_sep_r: f64,
    inv_sep_reach: f64,
) -> Vec3 {
    let dist = sqrt(d2).max(1e-4);
    let norm = (sep_reach - dist) * inv_sep_reach;
    let push = if dist < sep_r {
        let pen = (sep_r - dist) * inv_sep_r;
        norm + 6.0 * pen * pen + 2.0 * pen
    } else {
        norm * norm
    };
    Vec3::new(
        (-dx / dist) * push,
        (-dy / dist) * push,
        (-dz / dist) * push,
    )
}

/// Mutable search state for one `query_boid_in_cell` call so the range scanner
/// is compiled once instead of unrolled at every call site.
struct CellScanState<'a> {
    px: f64,
    py: f64,
    pz: f64,
    forward: Vec3,
    fov_cos: f64,
    fov_cos_sq: f64,
    full_fov: bool,
    sep_r: f64,
    sep_reach: f64,
    sep_reach_sq: f64,
    inv_sep_r: f64,
    inv_sep_reach: f64,
    min_d2_cap: f64,
    cap: usize,
    count: usize,
    worst_d2: f64,
    min_d2: f64,
    thresh: f64,
    out: &'a mut [(usize, f64)],
    sep_buf: &'a mut Vec<(u64, Vec3)>,
}

/// Processes a single candidate with `d2 <= st.thresh && d2 > 1e-18`.
#[inline(never)]
fn record_boid_hit(
    dx: f64,
    dy: f64,
    dz: f64,
    d2: f64,
    idx: usize,
    rank_hi: u64,
    st: &mut CellScanState<'_>,
) {
    if d2 < st.min_d2 {
        st.min_d2 = d2;
        st.thresh = st
            .worst_d2
            .max(st.sep_reach_sq)
            .max(st.min_d2.min(st.min_d2_cap));
    }
    if d2 < st.sep_reach_sq {
        let term = separation_term(
            dx,
            dy,
            dz,
            d2,
            st.sep_r,
            st.sep_reach,
            st.inv_sep_r,
            st.inv_sep_reach,
        );
        st.sep_buf.push((rank_hi | (idx as u64), term));
    }
    if d2 <= st.worst_d2
        && is_visible_xyz(
            dx,
            dy,
            dz,
            d2,
            st.forward,
            st.fov_cos,
            st.fov_cos_sq,
            st.full_fov,
        )
    {
        insert_sorted(st.out, &mut st.count, st.cap, idx, d2);
        if st.count == st.cap {
            st.worst_d2 = st.out[st.cap - 1].1;
            st.thresh = st
                .worst_d2
                .max(st.sep_reach_sq)
                .max(st.min_d2.min(st.min_d2_cap));
        }
    }
}

/// Scans `[start..end)` of the sorted position array against `st` (fast dense
/// path with zero per-candidate cell-equality check, plus cold hash filter).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn scan_boid_slice(
    hash: &SpatialHash,
    start: usize,
    end: usize,
    rank_hi: u64,
    filter_cell: Option<(i32, i32, i32)>,
    st: &mut CellScanState<'_>,
) {
    if start >= end {
        return;
    }
    let ps = &hash.sorted_positions[start..end];
    let idxs = &hash.sorted_indices[start..end];
    let px = st.px;
    let py = st.py;
    let pz = st.pz;
    if let Some(target) = filter_cell {
        for ((&q, &idx), &cell) in ps
            .iter()
            .zip(idxs.iter())
            .zip(hash.sorted_cells[start..end].iter())
        {
            if cell != target {
                continue;
            }
            let dx = q.x - px;
            let dy = q.y - py;
            let dz = q.z - pz;
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 <= st.thresh && d2 > 1e-18 {
                record_boid_hit(dx, dy, dz, d2, idx as usize, rank_hi, st);
            }
        }
    } else {
        let mut thresh = st.thresh;
        for (&q, &idx) in ps.iter().zip(idxs.iter()) {
            let dx = q.x - px;
            let dy = q.y - py;
            let dz = q.z - pz;
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 <= thresh && d2 > 1e-18 {
                record_boid_hit(dx, dy, dz, d2, idx as usize, rank_hi, st);
                thresh = st.thresh;
            }
        }
    }
}

/// Orders the three cell indices `(centre, near, far)` along one axis together
/// with their squared wall distances from `p`.
#[inline(never)]
fn axis_order(p: f64, lo: f64, hi: f64, eps: f64) -> [(usize, f64); 3] {
    let d_neg = (p - lo - eps).max(0.0);
    let d_pos = (hi - p - eps).max(0.0);
    if d_neg <= d_pos {
        [(1, 0.0), (0, d_neg * d_neg), (2, d_pos * d_pos)]
    } else {
        [(1, 0.0), (2, d_pos * d_pos), (0, d_neg * d_neg)]
    }
}

/// Scans the agent's own cell (`k_nbr == 13`), splitting around `self_slot` so
/// the inner loop omits per-candidate self-index checks.
#[inline]
fn scan_centre_cell(
    hash: &SpatialHash,
    self_idx: usize,
    self_slot: Option<usize>,
    nbr: &CellNbrRanges,
    dense: bool,
    st: &mut CellScanState<'_>,
) {
    let (cs, ce) = nbr.ranges[13];
    let cs = cs as usize;
    let ce = ce as usize;
    if cs >= ce {
        return;
    }
    let rank_hi = 13u64 << 32;
    let fc = (!dense).then_some((nbr.cx, nbr.cy, nbr.cz));
    let split = self_slot
        .filter(|&sl| sl >= cs && sl < ce)
        .or_else(|| {
            hash.sorted_indices[cs..ce]
                .iter()
                .position(|&x| x as usize == self_idx)
                .map(|p| cs + p)
        })
        .unwrap_or(ce);
    scan_boid_slice(hash, cs, split, rank_hi, fc, st);
    if split < ce {
        scan_boid_slice(hash, split + 1, ce, rank_hi, fc, st);
    }
}

/// Scans the 26 surrounding cells in `OCT_ORDER`, skipping any cell whose
/// lower-bound squared wall distance exceeds `st.thresh`.
#[inline]
fn scan_octant_cells(
    hash: &SpatialHash,
    nbr: &CellNbrRanges,
    xo: [(usize, f64); 3],
    yo: [(usize, f64); 3],
    zo: [(usize, f64); 3],
    dense: bool,
    st: &mut CellScanState<'_>,
) {
    let min_far = xo[2].1.min(yo[2].1).min(zo[2].1);
    for (step_i, &(ix, iy, iz)) in OCT_ORDER.iter().enumerate() {
        if step_i == 7 && min_far > st.thresh {
            break;
        }
        let (xi, dx2) = xo[ix as usize];
        let (yi, dy2) = yo[iy as usize];
        let (zi, dz2) = zo[iz as usize];
        if dx2 + dy2 + dz2 <= st.thresh {
            let k_nbr = xi * 9 + yi * 3 + zi;
            let (s, e) = nbr.ranges[k_nbr];
            if s < e {
                let fc = (!dense).then_some((
                    nbr.cx + xi as i32 - 1,
                    nbr.cy + yi as i32 - 1,
                    nbr.cz + zi as i32 - 1,
                ));
                scan_boid_slice(hash, s as usize, e as usize, (k_nbr as u64) << 32, fc, st);
            }
        }
    }
}

impl SpatialHash {
    /// Fused single-pass neighbourhood query: collects up to `k` nearest
    /// visible neighbours within `max_dist` and `fov_cos` into `out`, while
    /// simultaneously accumulating full-360° short-range separation force inside
    /// `sep_reach` and returning `(found_count, sep_force, min_dist_sq)`.
    #[allow(clippy::too_many_arguments)]
    pub fn query_boid_neighbourhood(
        &self,
        self_idx: usize,
        pos: Vec3,
        forward: Vec3,
        fov_cos: f64,
        k: usize,
        max_dist: f64,
        sep_r: f64,
        sep_reach: f64,
        out: &mut [(usize, f64)],
    ) -> (usize, Vec3, f64) {
        let cap = k.min(out.len());
        if cap == 0 || self.sorted_indices.len() <= 1 {
            return (0, Vec3::ZERO, f64::INFINITY);
        }
        let (cx, cy, cz) = cell_coords(pos, self.inv_cell);
        let mut nbr = CellNbrRanges::default();
        self.fill_cell_nbr_ranges(cx, cy, cz, &mut nbr);
        let mut sep_buf = Vec::new();
        self.query_boid_in_cell(
            self_idx,
            None,
            &nbr,
            pos,
            forward,
            fov_cos,
            cap,
            max_dist,
            sep_r,
            sep_reach,
            f64::INFINITY,
            out,
            &mut sep_buf,
        )
    }

    /// Cell-hoisted neighbourhood query (handles both dense grid and hash
    /// fallback): uses the pre-hoisted 27-cell `nbr` ranges and reusable
    /// `sep_buf` scratch buffer with octant-first pruning.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn query_boid_in_cell(
        &self,
        self_idx: usize,
        self_slot: Option<usize>,
        nbr: &CellNbrRanges,
        pos: Vec3,
        forward: Vec3,
        fov_cos: f64,
        k: usize,
        max_dist: f64,
        sep_r: f64,
        sep_reach: f64,
        min_d2_cap: f64,
        out: &mut [(usize, f64)],
        sep_buf: &mut Vec<(u64, Vec3)>,
    ) -> (usize, Vec3, f64) {
        let cap = k.min(out.len());
        if cap == 0 || self.sorted_indices.len() <= 1 {
            return (0, Vec3::ZERO, f64::INFINITY);
        }

        let max_dist_sq = max_dist * max_dist;
        let sep_reach_sq = sep_reach * sep_reach;
        let inv_sep_reach = 1.0 / sep_reach.max(1e-6);
        let inv_sep_r = 1.0 / sep_r.max(1e-6);
        let eps = 1e-5 * self.cell_size;
        let full_fov = fov_cos <= -0.999_999;
        let fov_cos_sq = fov_cos * fov_cos;

        let xo = axis_order(pos.x, nbr.x_lo, nbr.x_hi, eps);
        let yo = axis_order(pos.y, nbr.y_lo, nbr.y_hi, eps);
        let zo = axis_order(pos.z, nbr.z_lo, nbr.z_hi, eps);
        let dense = self.dense_active;

        sep_buf.clear();
        let mut st = CellScanState {
            px: pos.x,
            py: pos.y,
            pz: pos.z,
            forward,
            fov_cos,
            fov_cos_sq,
            full_fov,
            sep_r,
            sep_reach,
            sep_reach_sq,
            inv_sep_r,
            inv_sep_reach,
            min_d2_cap,
            cap,
            count: 0,
            worst_d2: max_dist_sq,
            min_d2: f64::INFINITY,
            thresh: max_dist_sq.max(sep_reach_sq).max(min_d2_cap),
            out,
            sep_buf,
        };

        scan_centre_cell(self, self_idx, self_slot, nbr, dense, &mut st);
        scan_octant_cells(self, nbr, xo, yo, zo, dense, &mut st);

        let mut count = st.count;
        let min_d2 = st.min_d2;
        let sep_force = sort_and_sum_keyed(sep_buf);

        // Pass 2: sparse fallback (only if fewer than k found in 3x3x3).
        if count < cap && max_dist > self.cell_size {
            self.scan_shell(
                nbr.cx,
                nbr.cy,
                nbr.cz,
                2,
                true,
                self_idx,
                pos,
                forward,
                fov_cos,
                full_fov,
                max_dist_sq,
                cap,
                out,
                &mut count,
            );
        }

        (count, sep_force, min_d2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `axis_order` puts the nearer cell wall first and clamps negative slack to zero.
    #[test]
    fn axis_order_orders_near_before_far_wall() {
        let near_lo = axis_order(1.2, 1.0, 3.0, 1e-5);
        assert_eq!(near_lo[0].0, 1);
        assert_eq!(near_lo[1].0, 0);
        assert_eq!(near_lo[2].0, 2);
        assert!(near_lo[1].1 < near_lo[2].1);

        let near_hi = axis_order(2.8, 1.0, 3.0, 1e-5);
        assert_eq!(near_hi[0].0, 1);
        assert_eq!(near_hi[1].0, 2);
        assert_eq!(near_hi[2].0, 0);
        assert!(near_hi[1].1 < near_hi[2].1);

        let at_wall = axis_order(1.0, 1.0, 3.0, 1e-5);
        assert_eq!(at_wall[1].1, 0.0);
    }

    /// Verifies `separation_term` pushes away from a neighbour and strengthens sharply inside `sep_r`.
    #[test]
    fn separation_term_increases_inside_personal_space() {
        let outer = separation_term(1.2, 0.0, 0.0, 1.44, 1.0, 1.65, 1.0, 1.0 / 1.65);
        let inner = separation_term(0.5, 0.0, 0.0, 0.25, 1.0, 1.65, 1.0, 1.0 / 1.65);
        assert!(outer.x < 0.0 && outer.y == 0.0 && outer.z == 0.0);
        assert!(
            inner.x < outer.x,
            "inner push {inner:?} must exceed outer {outer:?}"
        );
    }

    /// Verifies `query_boid_neighbourhood` returns identical neighbours and bit-identical separation forces in dense mode and sparse hash fallback mode.
    #[test]
    fn query_boid_neighbourhood_matches_between_dense_and_sparse_fallback() {
        let base = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.7, 0.2, 0.4),
            Vec3::new(-0.6, 0.1, -0.3),
            Vec3::new(1.5, -0.4, 0.8),
            Vec3::new(0.3, 1.1, 1.2),
        ];
        let mut sparse_pts = base.to_vec();
        // Adding one far-away bird forces the sparse Teschner hash fallback.
        sparse_pts.push(Vec3::new(1e5, 1e5, 1e5));

        let mut dense_hash = SpatialHash::new();
        dense_hash.rebuild(&base, 2.0);
        assert!(dense_hash.is_dense());

        let mut sparse_hash = SpatialHash::new();
        sparse_hash.rebuild(&sparse_pts, 2.0);
        assert!(!sparse_hash.is_dense());

        let mut out_d = [(0usize, 0.0f64); 4];
        let mut out_s = [(0usize, 0.0f64); 4];
        let (nd, fd, md) = dense_hash.query_boid_neighbourhood(
            0,
            base[0],
            Vec3::Z,
            -0.5,
            3,
            10.0,
            1.0,
            1.65,
            &mut out_d,
        );
        let (ns, fs, ms) = sparse_hash.query_boid_neighbourhood(
            0,
            base[0],
            Vec3::Z,
            -0.5,
            3,
            10.0,
            1.0,
            1.65,
            &mut out_s,
        );
        assert_eq!(nd, ns);
        assert_eq!(&out_d[..nd], &out_s[..ns]);
        assert_eq!(fd.x.to_bits(), fs.x.to_bits());
        assert_eq!(fd.y.to_bits(), fs.y.to_bits());
        assert_eq!(fd.z.to_bits(), fs.z.to_bits());
        assert_eq!(md.to_bits(), ms.to_bits());
    }
}
