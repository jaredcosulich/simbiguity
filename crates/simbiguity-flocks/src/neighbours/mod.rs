//! Deterministic uniform spatial grids and hashes for fast topological
//! k-nearest and metric-radius neighbour queries.
//!
//! No `HashMap` is used anywhere: agents are counting-sorted into flat
//! contiguous arrays over a dense 3D grid covering the active bounding box
//! (falling back to a fixed-size Teschner spatial hash if the cloud spans an
//! extreme volume). Distance ties are broken by agent index and short-range
//! forces are summed in exact coarse-cell / agent-index order so results are
//! bit-identical on every platform.

mod query;
mod scan;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::floor;
use simbiguity_math::Vec3;

pub use crate::periodic_grid::PeriodicGrid2D;

/// Number of hash buckets in the sparse 3D spatial hash fallback (power of two).
const TABLE_SIZE: usize = 8192;
const TABLE_MASK: usize = TABLE_SIZE - 1;

/// Maximum dense-grid cell count before falling back to the fixed-size spatial
/// hash (65 536 × 4 B = 256 KiB).
const MAX_DENSE_CELLS: usize = 65_536;

/// Flag bits packed in `BoidScratch::flags[i]`.
pub(crate) const FLAG_CLOSE: u8 = 1;
pub(crate) const FLAG_ACTIVE: u8 = 2;

/// Resizes `v` to `n` elements filled with `val` out-of-line so `Vec::resize`
/// growth code is not duplicated at every call site.
#[inline(never)]
pub(crate) fn resize_buf<T: Copy>(v: &mut Vec<T>, n: usize, val: T) {
    if v.len() != n {
        v.resize(n, val);
    }
}

/// Deterministic 3D integer cell hash (Teschner primes).
#[inline]
fn hash_cell(cx: i32, cy: i32, cz: i32) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093)
        ^ (cy as u32).wrapping_mul(19_349_663)
        ^ (cz as u32).wrapping_mul(83_492_791);
    (h as usize) & TABLE_MASK
}

/// Converts a world-space point into integer cell coordinates for `inv_cell`.
#[inline(never)]
pub(crate) fn cell_coords(p: Vec3, inv_cell: f64) -> (i32, i32, i32) {
    (
        floor(p.x * inv_cell) as i32,
        floor(p.y * inv_cell) as i32,
        floor(p.z * inv_cell) as i32,
    )
}

/// Computes `(min_cell, max_cell)` integer cell bounds over non-empty `positions`.
#[inline]
fn compute_cell_bounds(positions: &[Vec3], inv_cell: f64) -> ((i32, i32, i32), (i32, i32, i32)) {
    let mut min_cx = i32::MAX;
    let mut min_cy = i32::MAX;
    let mut min_cz = i32::MAX;
    let mut max_cx = i32::MIN;
    let mut max_cy = i32::MIN;
    let mut max_cz = i32::MIN;

    for &p in positions {
        let (cx, cy, cz) = cell_coords(p, inv_cell);
        min_cx = min_cx.min(cx);
        min_cy = min_cy.min(cy);
        min_cz = min_cz.min(cz);
        max_cx = max_cx.max(cx);
        max_cy = max_cy.max(cy);
        max_cz = max_cz.max(cz);
    }
    ((min_cx, min_cy, min_cz), (max_cx, max_cy, max_cz))
}

/// Sorts `(key, Vec3)` entries ascending by `key` and sums their vectors in
/// deterministic order so floating-point accumulation is bit-identical.
#[inline(never)]
pub(crate) fn sort_and_sum_keyed(buf: &mut [(u64, Vec3)]) -> Vec3 {
    let len = buf.len();
    if len == 0 {
        return Vec3::ZERO;
    }
    if len == 1 {
        return Vec3::ZERO + buf[0].1;
    }
    for a in 1..len {
        let cur = buf[a];
        let mut b = a;
        while b > 0 && buf[b - 1].0 > cur.0 {
            buf[b] = buf[b - 1];
            b -= 1;
        }
        buf[b] = cur;
    }
    let mut sum = Vec3::ZERO;
    for &(_, v) in buf.iter() {
        sum += v;
    }
    sum
}

/// Pre-hoisted 3×3×3 neighbour cell index ranges for one occupied cell,
/// shared by every agent inside that cell.
#[derive(Clone, Copy, Default)]
pub(crate) struct CellNbrRanges {
    pub(crate) cx: i32,
    pub(crate) cy: i32,
    pub(crate) cz: i32,
    pub(crate) x_lo: f64,
    pub(crate) x_hi: f64,
    pub(crate) y_lo: f64,
    pub(crate) y_hi: f64,
    pub(crate) z_lo: f64,
    pub(crate) z_hi: f64,
    pub(crate) ranges: [(u32, u32); 27],
}

/// Reusable 3D uniform spatial index supporting deterministic k-nearest
/// topological queries and short-range radius scans.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialHash {
    pub(super) cell_size: f64,
    pub(super) inv_cell: f64,
    pub(super) dense_active: bool,
    pub(super) min_cell: (i32, i32, i32),
    pub(super) dims: (i32, i32, i32),
    pub(super) starts: Vec<u32>,
    pub(super) sorted_indices: Vec<u32>,
    pub(super) sorted_positions: Vec<Vec3>,
    pub(super) sorted_cells: Vec<(i32, i32, i32)>,
}

impl Default for SpatialHash {
    fn default() -> Self {
        Self::new()
    }
}

impl SpatialHash {
    /// Creates an empty reusable spatial hash.
    pub fn new() -> SpatialHash {
        SpatialHash {
            cell_size: 1.0,
            inv_cell: 1.0,
            dense_active: false,
            min_cell: (0, 0, 0),
            dims: (0, 0, 0),
            starts: vec![0; TABLE_SIZE + 1],
            sorted_indices: Vec::new(),
            sorted_positions: Vec::new(),
            sorted_cells: Vec::new(),
        }
    }

    /// Rebuilds the spatial index over `positions` with cell edge `cell_size` (m).
    #[inline(never)]
    pub fn rebuild(&mut self, positions: &[Vec3], cell_size: f64) {
        let cell = if cell_size.is_finite() && cell_size > 1e-6 {
            cell_size
        } else {
            1.0
        };
        self.cell_size = cell;
        self.inv_cell = 1.0 / cell;

        let n = positions.len();
        resize_buf(&mut self.sorted_indices, n, 0);
        resize_buf(&mut self.sorted_positions, n, Vec3::ZERO);

        if n == 0 {
            self.dense_active = false;
            self.starts.fill(0);
            self.sorted_cells.clear();
            return;
        }

        // Pre-reserve dense-grid capacity once for larger flocks so gradual
        // bounding-box expansion never allocates mid-step.
        if n >= 256 && self.starts.capacity() < MAX_DENSE_CELLS + 1 {
            resize_buf(&mut self.starts, MAX_DENSE_CELLS + 1, 0);
        }

        let inv_cell = self.inv_cell;
        let ((min_cx, min_cy, min_cz), (max_cx, max_cy, max_cz)) =
            compute_cell_bounds(positions, inv_cell);

        let nx = i64::from(max_cx) - i64::from(min_cx) + 1;
        let ny = i64::from(max_cy) - i64::from(min_cy) + 1;
        let nz = i64::from(max_cz) - i64::from(min_cz) + 1;
        let total = nx.saturating_mul(ny).saturating_mul(nz);
        let cell_budget = (MAX_DENSE_CELLS as i64).min(((n as i64) * 24).max(4096));

        let bucket_count = if total > 0 && total <= cell_budget {
            self.dense_active = true;
            self.min_cell = (min_cx, min_cy, min_cz);
            self.dims = (nx as i32, ny as i32, nz as i32);
            self.sorted_cells.clear();
            total as usize
        } else {
            self.dense_active = false;
            self.min_cell = (0, 0, 0);
            self.dims = (0, 0, 0);
            resize_buf(&mut self.sorted_cells, n, (0, 0, 0));
            TABLE_SIZE
        };

        resize_buf(&mut self.starts, bucket_count + 1, 0);
        self.starts.fill(0);

        for &p in positions {
            let b = self.bucket_index(cell_coords(p, inv_cell));
            self.starts[b + 1] += 1;
        }
        for b in 1..=bucket_count {
            self.starts[b] += self.starts[b - 1];
        }

        let dense = self.dense_active;
        for (i, &p) in positions.iter().enumerate() {
            let c = cell_coords(p, inv_cell);
            let b = self.bucket_index(c);
            let dst = self.starts[b] as usize;
            self.starts[b] = (dst + 1) as u32;
            self.sorted_indices[dst] = i as u32;
            self.sorted_positions[dst] = p;
            if !dense {
                self.sorted_cells[dst] = c;
            }
        }

        self.starts.copy_within(0..bucket_count, 1);
        self.starts[0] = 0;
    }

    /// Maps integer cell coordinates `c` to a dense or hashed bucket index.
    #[inline(never)]
    fn bucket_index(&self, c: (i32, i32, i32)) -> usize {
        if self.dense_active {
            (((c.0 - self.min_cell.0) as usize) * (self.dims.1 as usize)
                + ((c.1 - self.min_cell.1) as usize))
                * (self.dims.2 as usize)
                + ((c.2 - self.min_cell.2) as usize)
        } else {
            hash_cell(c.0, c.1, c.2)
        }
    }

    /// Inverse of the coarse cell size from the last rebuild.
    #[inline]
    pub(crate) fn inv_cell(&self) -> f64 {
        self.inv_cell
    }

    /// Whether the dense flat 3D grid is active for the latest rebuild.
    #[inline]
    pub(crate) fn is_dense(&self) -> bool {
        self.dense_active
    }

    /// Agent indices in spatial cell order (contiguous cache-friendly layout).
    #[inline]
    pub(crate) fn sorted_indices(&self) -> &[u32] {
        &self.sorted_indices
    }

    /// Returns `(start, end)` slot range for cell `(tx, ty, tz)`, or `(0, 0)`
    /// if out of dense bounds.
    #[inline(never)]
    pub(super) fn cell_range(&self, tx: i32, ty: i32, tz: i32) -> (usize, usize) {
        if self.dense_active {
            let rx = tx - self.min_cell.0;
            let ry = ty - self.min_cell.1;
            let rz = tz - self.min_cell.2;
            if rx < 0
                || rx >= self.dims.0
                || ry < 0
                || ry >= self.dims.1
                || rz < 0
                || rz >= self.dims.2
            {
                return (0, 0);
            }
            let flat = ((rx as usize) * (self.dims.1 as usize) + (ry as usize))
                * (self.dims.2 as usize)
                + (rz as usize);
            (self.starts[flat] as usize, self.starts[flat + 1] as usize)
        } else {
            let h = hash_cell(tx, ty, tz);
            (self.starts[h] as usize, self.starts[h + 1] as usize)
        }
    }

    /// Advances `cursor` to the next non-empty dense cell, populating `nbr`
    /// with its 27 neighbour `(start, end)` ranges and returning `(start, end)`.
    #[inline(never)]
    pub(crate) fn next_dense_cell(
        &self,
        cursor: &mut usize,
        nbr: &mut CellNbrRanges,
    ) -> Option<(usize, usize)> {
        if !self.dense_active {
            return None;
        }
        let ny = self.dims.1 as usize;
        let nz = self.dims.2 as usize;
        let total = (self.dims.0 as usize) * ny * nz;
        let starts = self.starts.as_slice();
        while *cursor < total {
            let flat = *cursor;
            *cursor = flat + 1;
            let c_start = starts[flat] as usize;
            let c_end = starts[flat + 1] as usize;
            if c_start == c_end {
                continue;
            }
            let rz = flat % nz;
            let rem = flat / nz;
            let ry = rem % ny;
            let rx = rem / ny;
            self.fill_cell_nbr_ranges(
                self.min_cell.0 + rx as i32,
                self.min_cell.1 + ry as i32,
                self.min_cell.2 + rz as i32,
                nbr,
            );
            return Some((c_start, c_end));
        }
        None
    }

    /// Populates `nbr` with the 3×3×3 cell ranges around `(cx, cy, cz)`.
    #[inline(never)]
    pub(crate) fn fill_cell_nbr_ranges(&self, cx: i32, cy: i32, cz: i32, nbr: &mut CellNbrRanges) {
        let cell = self.cell_size;
        let x_lo = f64::from(cx) * cell;
        let y_lo = f64::from(cy) * cell;
        let z_lo = f64::from(cz) * cell;
        nbr.cx = cx;
        nbr.cy = cy;
        nbr.cz = cz;
        nbr.x_lo = x_lo;
        nbr.x_hi = x_lo + cell;
        nbr.y_lo = y_lo;
        nbr.y_hi = y_lo + cell;
        nbr.z_lo = z_lo;
        nbr.z_hi = z_lo + cell;
        for k in 0usize..27 {
            let ox = (k / 9) as i32 - 1;
            let oy = ((k / 3) % 3) as i32 - 1;
            let oz = (k % 3) as i32 - 1;
            let (s, e) = self.cell_range(cx + ox, cy + oy, cz + oz);
            nbr.ranges[k] = (s as u32, e as u32);
        }
    }

    /// Visits every candidate inside the `(2*radius+1)^3` cell box around
    /// `(cx, cy, cz)` (optionally skipping the interior when `shell_only`),
    /// passing `(idx, dx, dy, dz, d2)` to `f`.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn visit_cell_box(
        &self,
        cx: i32,
        cy: i32,
        cz: i32,
        radius: i32,
        shell_only: bool,
        self_idx: usize,
        pos: Vec3,
        f: &mut dyn FnMut(usize, f64, f64, f64, f64),
    ) {
        for ox in -radius..=radius {
            for oy in -radius..=radius {
                for oz in -radius..=radius {
                    if shell_only && ox.abs() < radius && oy.abs() < radius && oz.abs() < radius {
                        continue;
                    }
                    let tx = cx + ox;
                    let ty = cy + oy;
                    let tz = cz + oz;
                    let (start, end) = self.cell_range(tx, ty, tz);
                    for slot in start..end {
                        if !self.dense_active && self.sorted_cells[slot] != (tx, ty, tz) {
                            continue;
                        }
                        let idx = self.sorted_indices[slot] as usize;
                        if idx == self_idx {
                            continue;
                        }
                        let q = self.sorted_positions[slot];
                        let dx = q.x - pos.x;
                        let dy = q.y - pos.y;
                        let dz = q.z - pos.z;
                        f(idx, dx, dy, dz, dx * dx + dy * dy + dz * dz);
                    }
                }
            }
        }
    }

    /// Non-generic core of [`Self::for_each_within_radius`] so multiple callers
    /// share one compiled body without closure monomorphization bloat.
    #[inline(never)]
    fn for_each_within_radius_dyn(
        &self,
        self_idx: usize,
        pos: Vec3,
        radius: f64,
        f: &mut dyn FnMut(usize, Vec3, f64),
    ) {
        if self.sorted_indices.len() <= 1 || radius <= 0.0 {
            return;
        }
        let r2 = radius * radius;
        let span = (floor(radius * self.inv_cell) as i32 + 1).clamp(1, 2);
        let (cx, cy, cz) = cell_coords(pos, self.inv_cell);
        self.visit_cell_box(
            cx,
            cy,
            cz,
            span,
            false,
            self_idx,
            pos,
            &mut |idx, dx, dy, dz, d2| {
                if d2 <= r2 {
                    f(idx, Vec3::new(dx, dy, dz), d2);
                }
            },
        );
    }

    /// Visits every neighbour within `radius` (full 360°) of `pos` (excluding
    /// `self_idx`), invoking `f(neighbour_index, delta_from_self, dist_sq)`.
    #[inline]
    pub fn for_each_within_radius(
        &self,
        self_idx: usize,
        pos: Vec3,
        radius: f64,
        mut f: impl FnMut(usize, Vec3, f64),
    ) {
        self.for_each_within_radius_dyn(self_idx, pos, radius, &mut f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `sort_and_sum_keyed` handles empty, single, and unsorted multi-entry buffers identically regardless of input permutation.
    #[test]
    fn sort_and_sum_keyed_is_order_independent() {
        assert_eq!(sort_and_sum_keyed(&mut []), Vec3::ZERO);
        let mut one = [(7u64, Vec3::new(1.25, -2.5, 3.0))];
        assert_eq!(sort_and_sum_keyed(&mut one), Vec3::new(1.25, -2.5, 3.0));

        let mut a = [
            (30, Vec3::new(1e-16, 1.0, 0.0)),
            (10, Vec3::new(1.0, 1e-16, 0.0)),
            (20, Vec3::new(-1.0, 0.0, 0.5)),
        ];
        let mut b = [a[2], a[0], a[1]];
        let sa = sort_and_sum_keyed(&mut a);
        let sb = sort_and_sum_keyed(&mut b);
        assert_eq!(sa.x.to_bits(), sb.x.to_bits());
        assert_eq!(sa.y.to_bits(), sb.y.to_bits());
        assert_eq!(sa.z.to_bits(), sb.z.to_bits());
    }

    /// Verifies `SpatialHash::rebuild` uses the dense flat grid for compact clouds, falls back to the Teschner hash for huge spans, and handles empty inputs safely.
    #[test]
    fn spatial_hash_dense_and_sparse_fallback_switch_cleanly() {
        let mut hash = SpatialHash::new();
        hash.rebuild(&[], 2.0);
        assert!(!hash.is_dense());
        assert!(hash.sorted_indices().is_empty());

        let compact = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.5, 0.0),
            Vec3::new(2.0, 0.0, 1.0),
        ];
        hash.rebuild(&compact, 2.0);
        assert!(hash.is_dense());
        assert_eq!(hash.sorted_indices().len(), 3);

        // Two birds 100 km apart exceed MAX_DENSE_CELLS and trigger the sparse hash fallback.
        let huge = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1e5, 1e5, 1e5)];
        hash.rebuild(&huge, 1.0);
        assert!(!hash.is_dense());
        assert_eq!(hash.sorted_indices().len(), 2);
        let mut cursor = 0;
        let mut nbr = CellNbrRanges::default();
        assert!(hash.next_dense_cell(&mut cursor, &mut nbr).is_none());
    }

    /// Verifies `compute_cell_bounds` and `cell_coords` handle negative and positive coordinates accurately.
    #[test]
    fn cell_coords_and_bounds_handle_negative_positions() {
        let pts = [Vec3::new(-3.1, 0.0, 4.9), Vec3::new(2.2, -0.1, -1.5)];
        assert_eq!(cell_coords(pts[0], 0.5), (-2, 0, 2));
        let (lo, hi) = compute_cell_bounds(&pts, 0.5);
        assert_eq!(lo, (-2, -1, -1));
        assert_eq!(hi, (1, 0, 2));
    }
}
