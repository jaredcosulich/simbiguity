//! Deterministic uniform spatial hashes for fast topological k-nearest and
//! metric-radius neighbour queries.
//!
//! No `HashMap` is used anywhere: cells are sorted by counting sort into flat
//! contiguous arrays, and distance ties are broken by agent index so results
//! are bit-identical on every platform.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::floor;
use simbiguity_math::Vec3;

pub use crate::periodic_grid::PeriodicGrid2D;

/// Number of hash buckets in the 3D spatial hash (power of two).
const TABLE_SIZE: usize = 8192;
const TABLE_MASK: usize = TABLE_SIZE - 1;

/// Deterministic 3D integer cell hash (Teschner primes).
#[inline]
fn hash_cell(cx: i32, cy: i32, cz: i32) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093)
        ^ (cy as u32).wrapping_mul(19_349_663)
        ^ (cz as u32).wrapping_mul(83_492_791);
    (h as usize) & TABLE_MASK
}

/// Converts a world-space point into integer cell coordinates for `inv_cell`.
#[inline]
fn cell_coords(p: Vec3, inv_cell: f64) -> (i32, i32, i32) {
    (
        floor(p.x * inv_cell) as i32,
        floor(p.y * inv_cell) as i32,
        floor(p.z * inv_cell) as i32,
    )
}

/// Reusable 3D uniform spatial hash supporting deterministic k-nearest
/// topological queries and short-range radius scans.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialHash {
    cell_size: f64,
    inv_cell: f64,
    counts: Vec<u32>,
    starts: Vec<u32>,
    cursors: Vec<u32>,
    sorted_indices: Vec<u32>,
    sorted_positions: Vec<Vec3>,
    sorted_cells: Vec<(i32, i32, i32)>,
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
            counts: vec![0; TABLE_SIZE],
            starts: vec![0; TABLE_SIZE + 1],
            cursors: vec![0; TABLE_SIZE],
            sorted_indices: Vec::new(),
            sorted_positions: Vec::new(),
            sorted_cells: Vec::new(),
        }
    }

    /// Rebuilds the spatial hash over `positions` with bucket edge `cell_size` (m).
    pub fn rebuild(&mut self, positions: &[Vec3], cell_size: f64) {
        let cell = if cell_size.is_finite() && cell_size > 1e-6 {
            cell_size
        } else {
            1.0
        };
        self.cell_size = cell;
        self.inv_cell = 1.0 / cell;

        self.counts.fill(0);
        let n = positions.len();
        self.sorted_indices.resize(n, 0);
        self.sorted_positions.resize(n, Vec3::ZERO);
        self.sorted_cells.resize(n, (0, 0, 0));

        for &p in positions {
            let (cx, cy, cz) = cell_coords(p, self.inv_cell);
            let h = hash_cell(cx, cy, cz);
            self.counts[h] += 1;
        }

        let mut sum = 0u32;
        for h in 0..TABLE_SIZE {
            self.starts[h] = sum;
            self.cursors[h] = sum;
            sum += self.counts[h];
        }
        self.starts[TABLE_SIZE] = sum;

        for (idx, &p) in positions.iter().enumerate() {
            let cell_xyz = cell_coords(p, self.inv_cell);
            let h = hash_cell(cell_xyz.0, cell_xyz.1, cell_xyz.2);
            let dst = self.cursors[h] as usize;
            self.cursors[h] = (dst + 1) as u32;
            self.sorted_indices[dst] = idx as u32;
            self.sorted_positions[dst] = p;
            self.sorted_cells[dst] = cell_xyz;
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

        // Pass 1: 3x3x3 neighbourhood (shell 0 and 1).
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

        // Pass 2: if fewer than k neighbours found and search radius reaches shell 2, expand.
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

        // Pass 3: sparse fallback for very low counts so distant flockmates can still find each other.
        if count < cap && self.sorted_indices.len() <= 256 && max_dist > self.cell_size * 2.0 {
            for (slot, &idx_u32) in self.sorted_indices.iter().enumerate() {
                let idx = idx_u32 as usize;
                if idx == self_idx {
                    continue;
                }
                let (nx, ny, nz) = self.sorted_cells[slot];
                if (nx - cx).abs() <= 2 && (ny - cy).abs() <= 2 && (nz - cz).abs() <= 2 {
                    continue;
                }
                let d = self.sorted_positions[slot] - pos;
                let d2 = d.length_squared();
                if d2 > max_dist_sq || d2 <= 1e-18 {
                    continue;
                }
                if !full_fov {
                    let dot = d.dot(forward);
                    if fov_cos >= 0.0 {
                        if dot < 0.0 || dot * dot < fov_cos * fov_cos * d2 {
                            continue;
                        }
                    } else if dot < 0.0 && dot * dot > fov_cos * fov_cos * d2 {
                        continue;
                    }
                }
                insert_sorted(out, &mut count, cap, idx, d2);
            }
        }

        count
    }

    #[allow(clippy::too_many_arguments)]
    fn scan_shell(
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
        let mut worst_d2 = if *count == cap {
            out[cap - 1].1
        } else {
            max_dist_sq
        };

        for ox in -radius..=radius {
            for oy in -radius..=radius {
                for oz in -radius..=radius {
                    if shell_only && ox.abs() < radius && oy.abs() < radius && oz.abs() < radius {
                        continue;
                    }
                    let tx = cx + ox;
                    let ty = cy + oy;
                    let tz = cz + oz;
                    let h = hash_cell(tx, ty, tz);
                    let start = self.starts[h] as usize;
                    let end = self.starts[h + 1] as usize;
                    for slot in start..end {
                        if self.sorted_cells[slot] != (tx, ty, tz) {
                            continue;
                        }
                        let idx = self.sorted_indices[slot] as usize;
                        if idx == self_idx {
                            continue;
                        }
                        let d = self.sorted_positions[slot] - pos;
                        let d2 = d.length_squared();
                        if d2 > max_dist_sq || d2 > worst_d2 || d2 <= 1e-18 {
                            continue;
                        }
                        if !full_fov {
                            let dot = d.dot(forward);
                            if fov_cos >= 0.0 {
                                if dot < 0.0 || dot * dot < fov_cos * fov_cos * d2 {
                                    continue;
                                }
                            } else if dot < 0.0 && dot * dot > fov_cos * fov_cos * d2 {
                                continue;
                            }
                        }
                        insert_sorted(out, count, cap, idx, d2);
                        if *count == cap {
                            worst_d2 = out[cap - 1].1;
                        }
                    }
                }
            }
        }
    }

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
        let max_dist_sq = max_dist * max_dist;
        let sep_reach_sq = sep_reach * sep_reach;
        let inv_sep_reach = 1.0 / sep_reach.max(1e-6);
        let inv_sep_r = 1.0 / sep_r.max(1e-6);
        let (cx, cy, cz) = cell_coords(pos, self.inv_cell);
        let mut count = 0usize;
        let mut sep_force = Vec3::ZERO;
        let mut min_d2 = f64::INFINITY;
        let full_fov = fov_cos <= -0.999_999;
        let fov_cos_sq = fov_cos * fov_cos;
        let mut worst_d2 = max_dist_sq;

        // Pass 1: 3x3x3 neighbourhood — handles BOTH separation and k-nearest in one scan.
        for ox in -1..=1 {
            for oy in -1..=1 {
                for oz in -1..=1 {
                    let tx = cx + ox;
                    let ty = cy + oy;
                    let tz = cz + oz;
                    let h = hash_cell(tx, ty, tz);
                    let start = self.starts[h] as usize;
                    let end = self.starts[h + 1] as usize;
                    for slot in start..end {
                        if self.sorted_cells[slot] != (tx, ty, tz) {
                            continue;
                        }
                        let idx = self.sorted_indices[slot] as usize;
                        if idx == self_idx {
                            continue;
                        }
                        let d = self.sorted_positions[slot] - pos;
                        let d2 = d.length_squared();
                        if d2 <= 1e-18 {
                            continue;
                        }
                        if d2 < min_d2 {
                            min_d2 = d2;
                        }
                        if d2 < sep_reach_sq {
                            let dist = simbiguity_math::float::sqrt(d2).max(1e-4);
                            let away = -d / dist;
                            let norm = (sep_reach - dist) * inv_sep_reach;
                            let push = if dist < sep_r {
                                let pen = (sep_r - dist) * inv_sep_r;
                                norm + 6.0 * pen * pen + 2.0 * pen
                            } else {
                                norm * norm
                            };
                            sep_force += away * push;
                        }
                        if d2 <= max_dist_sq && d2 <= worst_d2 {
                            let visible = if full_fov {
                                true
                            } else {
                                let dot = d.dot(forward);
                                if fov_cos >= 0.0 {
                                    dot >= 0.0 && dot * dot >= fov_cos_sq * d2
                                } else {
                                    !(dot < 0.0 && dot * dot > fov_cos_sq * d2)
                                }
                            };
                            if visible {
                                insert_sorted(out, &mut count, cap, idx, d2);
                                if count == cap {
                                    worst_d2 = out[cap - 1].1;
                                }
                            }
                        }
                    }
                }
            }
        }

        // Pass 2: sparse fallback (only if fewer than k found in 3x3x3).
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

        (count, sep_force, min_d2)
    }

    /// Visits every neighbour within `radius` (full 360°) of `pos` (excluding
    /// `self_idx`), invoking `f(neighbour_index, delta_from_self, dist_sq)`.
    pub fn for_each_within_radius(
        &self,
        self_idx: usize,
        pos: Vec3,
        radius: f64,
        mut f: impl FnMut(usize, Vec3, f64),
    ) {
        if self.sorted_indices.len() <= 1 || radius <= 0.0 {
            return;
        }
        let r2 = radius * radius;
        let span = (floor(radius * self.inv_cell) as i32 + 1).clamp(1, 2);
        let (cx, cy, cz) = cell_coords(pos, self.inv_cell);
        for ox in -span..=span {
            for oy in -span..=span {
                for oz in -span..=span {
                    let tx = cx + ox;
                    let ty = cy + oy;
                    let tz = cz + oz;
                    let h = hash_cell(tx, ty, tz);
                    let start = self.starts[h] as usize;
                    let end = self.starts[h + 1] as usize;
                    for slot in start..end {
                        if self.sorted_cells[slot] != (tx, ty, tz) {
                            continue;
                        }
                        let idx = self.sorted_indices[slot] as usize;
                        if idx == self_idx {
                            continue;
                        }
                        let d = self.sorted_positions[slot] - pos;
                        let d2 = d.length_squared();
                        if d2 <= r2 {
                            f(idx, d, d2);
                        }
                    }
                }
            }
        }
    }
}

/// Inserts `(idx, d2)` into the sorted top-`cap` buffer, breaking exact
/// distance ties by smaller `idx` for strict determinism.
#[inline]
fn insert_sorted(out: &mut [(usize, f64)], count: &mut usize, cap: usize, idx: usize, d2: f64) {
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
