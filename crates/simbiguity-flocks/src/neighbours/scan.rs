//! Visibility cone filtering, deterministic top-k insertion, shell scanning,
//! and half-neighbourhood pairwise clearance violator detection.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use super::{cell_coords, SpatialHash, FLAG_ACTIVE, FLAG_CLOSE};

/// Marks `idx` active and appends it to `out` if it is flagged `FLAG_CLOSE`
/// and not yet `FLAG_ACTIVE`.
#[inline(never)]
fn mark_active(idx: usize, flags: &mut [u8], out: &mut Vec<usize>) {
    let f = flags[idx];
    if (f & (FLAG_CLOSE | FLAG_ACTIVE)) == FLAG_CLOSE {
        flags[idx] = f | FLAG_ACTIVE;
        out.push(idx);
    }
}

/// Checks all pairs `(a in s0..e0, b in s1..e1)` (or `b > a` when `same_cell`)
/// for `d2 < radius_sq`, flagging any `FLAG_CLOSE` violators.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn scan_pair_ranges(
    sp: &[Vec3],
    si: &[u32],
    s0: usize,
    e0: usize,
    s1: usize,
    e1: usize,
    same_cell: bool,
    radius_sq: f64,
    flags: &mut [u8],
    out: &mut Vec<usize>,
) {
    for a in s0..e0 {
        let p = sp[a];
        let b_start = if same_cell { a + 1 } else { s1 };
        for b in b_start..e1 {
            let q = sp[b];
            let dx = q.x - p.x;
            let dy = q.y - p.y;
            let dz = q.z - p.z;
            if dx * dx + dy * dy + dz * dz < radius_sq {
                mark_active(si[a] as usize, flags, out);
                mark_active(si[b] as usize, flags, out);
            }
        }
    }
}

/// Evaluates whether offset `(dx, dy, dz)` (squared length `d2`) lies within
/// the cone `dot(d, forward) >= fov_cos * |d|` without calling `sqrt`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn is_visible_xyz(
    dx: f64,
    dy: f64,
    dz: f64,
    d2: f64,
    forward: Vec3,
    fov_cos: f64,
    fov_cos_sq: f64,
    full_fov: bool,
) -> bool {
    if full_fov {
        true
    } else {
        let dot = dx * forward.x + dy * forward.y + dz * forward.z;
        if fov_cos >= 0.0 {
            dot >= 0.0 && dot * dot >= fov_cos_sq * d2
        } else {
            !(dot < 0.0 && dot * dot > fov_cos_sq * d2)
        }
    }
}

/// Inserts `(idx, d2)` into the sorted top-`cap` buffer, breaking exact
/// distance ties by smaller `idx` for strict determinism.
#[inline(never)]
pub(super) fn insert_sorted(
    out: &mut [(usize, f64)],
    count: &mut usize,
    cap: usize,
    idx: usize,
    d2: f64,
) {
    let mut pos = *count;
    if pos == cap {
        let last = out[cap - 1];
        if d2 > last.1 || (d2 == last.1 && idx >= last.0) {
            return;
        }
        pos = cap - 1;
    } else {
        *count += 1;
    }
    while pos > 0 {
        let prev = out[pos - 1];
        if d2 < prev.1 || (d2 == prev.1 && idx < prev.0) {
            out[pos] = prev;
            pos -= 1;
        } else {
            break;
        }
    }
    out[pos] = (idx, d2);
}

impl SpatialHash {
    /// Scans every unordered pair `(i, j)` with `d2 < radius_sq` once via a
    /// half-neighbourhood cell-by-cell pass (requires `dense_active` and
    /// `radius <= cell_size`), flagging active `FLAG_CLOSE` violators into `out`.
    #[inline(never)]
    pub(crate) fn collect_close_violators_dense(
        &self,
        radius_sq: f64,
        flags: &mut [u8],
        out: &mut Vec<usize>,
    ) {
        if !self.dense_active {
            return;
        }
        let nx = self.dims.0 as usize;
        let ny = self.dims.1 as usize;
        let nz = self.dims.2 as usize;
        let starts = self.starts.as_slice();
        let sp = self.sorted_positions.as_slice();
        let si = self.sorted_indices.as_slice();
        let total = nx * ny * nz;

        for flat in 0..total {
            let s0 = starts[flat] as usize;
            let e0 = starts[flat + 1] as usize;
            if s0 == e0 {
                continue;
            }
            if e0 - s0 > 1 {
                scan_pair_ranges(sp, si, s0, e0, s0, e0, true, radius_sq, flags, out);
            }
            let rz = (flat % nz) as i32;
            let rem = flat / nz;
            let ry = (rem % ny) as i32;
            let rx = (rem / ny) as i32;
            for k in 0usize..27 {
                if k <= 13 {
                    continue;
                }
                let ox = (k / 9) as i32 - 1;
                let oy = ((k / 3) % 3) as i32 - 1;
                let oz = (k % 3) as i32 - 1;
                let (s1, e1) = self.cell_range(
                    self.min_cell.0 + rx + ox,
                    self.min_cell.1 + ry + oy,
                    self.min_cell.2 + rz + oz,
                );
                if s1 < e1 {
                    scan_pair_ranges(sp, si, s0, e0, s1, e1, false, radius_sq, flags, out);
                }
            }
        }
    }

    /// Finds up to `k` nearest visible neighbours of agent `self_idx` (located at
    /// `pos` facing unit direction `forward`) within `max_dist` metres and field
    /// of view `dot(dir, forward) >= fov_cos`.
    ///
    /// Writes `(neighbour_index, dist_sq)` pairs sorted deterministically by
    /// `(dist_sq, neighbour_index)` into `out[..count]` and returns `count`.
    #[allow(clippy::too_many_arguments)]
    pub fn k_nearest_visible(
        &self,
        self_idx: usize,
        pos: Vec3,
        forward: Vec3,
        fov_cos: f64,
        k: usize,
        max_dist: f64,
        out: &mut [(usize, f64)],
    ) -> usize {
        let cap = k.min(out.len());
        if cap == 0 || self.sorted_indices.len() <= 1 {
            return 0;
        }
        let max_dist_sq = max_dist * max_dist;
        let (cx, cy, cz) = cell_coords(pos, self.inv_cell);
        let mut count = 0usize;
        let full_fov = fov_cos <= -0.999_999;

        self.scan_shell(
            cx,
            cy,
            cz,
            1,
            false,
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

        if count < cap && max_dist > self.cell_size {
            self.scan_shell(
                cx,
                cy,
                cz,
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

        if count < cap && self.sorted_indices.len() <= 256 && max_dist > self.cell_size * 2.0 {
            let fov_cos_sq = fov_cos * fov_cos;
            for (slot, &idx_u32) in self.sorted_indices.iter().enumerate() {
                let idx = idx_u32 as usize;
                if idx == self_idx {
                    continue;
                }
                let q = self.sorted_positions[slot];
                let (nx, ny, nz) = if self.dense_active {
                    cell_coords(q, self.inv_cell)
                } else {
                    self.sorted_cells[slot]
                };
                if (nx - cx).abs() <= 2 && (ny - cy).abs() <= 2 && (nz - cz).abs() <= 2 {
                    continue;
                }
                let dx = q.x - pos.x;
                let dy = q.y - pos.y;
                let dz = q.z - pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 > max_dist_sq || d2 <= 1e-18 {
                    continue;
                }
                if !is_visible_xyz(dx, dy, dz, d2, forward, fov_cos, fov_cos_sq, full_fov) {
                    continue;
                }
                insert_sorted(out, &mut count, cap, idx, d2);
            }
        }

        count
    }

    /// Scans one cubic shell of radius `radius` around `(cx, cy, cz)`,
    /// inserting visible candidates into `out[..*count]`.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn scan_shell(
        &self,
        cx: i32,
        cy: i32,
        cz: i32,
        radius: i32,
        shell_only: bool,
        self_idx: usize,
        pos: Vec3,
        forward: Vec3,
        fov_cos: f64,
        full_fov: bool,
        max_dist_sq: f64,
        cap: usize,
        out: &mut [(usize, f64)],
        count: &mut usize,
    ) {
        let fov_cos_sq = fov_cos * fov_cos;
        let mut worst_d2 = if *count == cap {
            out[cap - 1].1
        } else {
            max_dist_sq
        };
        self.visit_cell_box(
            cx,
            cy,
            cz,
            radius,
            shell_only,
            self_idx,
            pos,
            &mut |idx, dx, dy, dz, d2| {
                if d2 <= worst_d2
                    && d2 > 1e-18
                    && is_visible_xyz(dx, dy, dz, d2, forward, fov_cos, fov_cos_sq, full_fov)
                {
                    insert_sorted(out, count, cap, idx, d2);
                    if *count == cap {
                        worst_d2 = out[cap - 1].1;
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `is_visible_xyz` covers full-360°, forward-hemisphere, narrow cone, and wide (>180°) cone visibility without `sqrt`.
    #[test]
    fn is_visible_xyz_respects_narrow_and_wide_cones() {
        assert!(is_visible_xyz(
            0.0,
            0.0,
            -1.0,
            1.0,
            Vec3::Z,
            -1.0,
            1.0,
            true
        ));
        // Narrow 90° cone (fov_cos = cos(45°) = 1/sqrt(2)): ahead visible, side/behind excluded.
        let c = core::f64::consts::FRAC_1_SQRT_2;
        assert!(is_visible_xyz(0.0, 0.0, 1.0, 1.0, Vec3::Z, c, c * c, false));
        assert!(!is_visible_xyz(
            1.0,
            0.0,
            0.0,
            1.0,
            Vec3::Z,
            c,
            c * c,
            false
        ));
        assert!(!is_visible_xyz(
            0.0,
            0.0,
            -1.0,
            1.0,
            Vec3::Z,
            c,
            c * c,
            false
        ));
        // Wide 270° cone (fov_cos = -cos(45°)): side visible, directly behind excluded.
        assert!(is_visible_xyz(
            1.0,
            0.0,
            0.0,
            1.0,
            Vec3::Z,
            -c,
            c * c,
            false
        ));
        assert!(!is_visible_xyz(
            0.0,
            0.0,
            -1.0,
            1.0,
            Vec3::Z,
            -c,
            c * c,
            false
        ));
    }

    /// Verifies `insert_sorted` caps at `cap`, orders by distance, and breaks exact ties by smaller agent index.
    #[test]
    fn insert_sorted_orders_by_distance_and_index_tiebreak() {
        let mut out = [(0usize, 0.0f64); 2];
        let mut count = 0;
        insert_sorted(&mut out, &mut count, 2, 9, 4.0);
        insert_sorted(&mut out, &mut count, 2, 5, 4.0);
        insert_sorted(&mut out, &mut count, 2, 7, 4.0);
        insert_sorted(&mut out, &mut count, 2, 2, 1.0);
        assert_eq!(count, 2);
        assert_eq!(out, [(2, 1.0), (5, 4.0)]);
    }

    /// Verifies `collect_close_violators_dense` flags every unordered pair within `radius` across both same-cell and adjacent-cell boundaries without duplicates.
    #[test]
    fn collect_close_violators_dense_finds_same_and_cross_cell_pairs() {
        let pts = [
            Vec3::new(0.1, 0.1, 0.1),  // cell (0,0,0), close to 1
            Vec3::new(0.4, 0.1, 0.1),  // cell (0,0,0), close to 0
            Vec3::new(0.95, 0.1, 0.1), // cell (0,0,0), close to 3 across cell wall
            Vec3::new(1.15, 0.1, 0.1), // cell (1,0,0), close to 2
            Vec3::new(5.0, 5.0, 5.0),  // isolated
        ];
        let mut hash = SpatialHash::new();
        hash.rebuild(&pts, 1.0);
        assert!(hash.is_dense());

        let mut flags = [FLAG_CLOSE; 5];
        let mut out = Vec::new();
        hash.collect_close_violators_dense(0.5 * 0.5, &mut flags, &mut out);
        out.sort_unstable();
        assert_eq!(out, alloc::vec![0, 1, 2, 3]);
    }
}
