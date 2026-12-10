//! Deterministic O(N) counting-sort 3D spatial hash for granular neighbour search.

use alloc::vec::Vec;

use simbiguity_math::float::floor;
use simbiguity_math::vec::Vec3;

/// Reusable deterministic counting-sort spatial hash over 3D particle positions.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SpatialHash {
    starts: Vec<u32>,
    indices: Vec<u32>,
    cells: Vec<[i32; 3]>,
}

impl SpatialHash {
    /// Creates an empty spatial hash with no allocated buckets.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Rebuilds the spatial hash for `positions` with grid cell width `cell_size`.
    pub(crate) fn build(&mut self, positions: &[Vec3], cell_size: f64) {
        let n = positions.len();
        let table_size = (n * 2).next_power_of_two().max(256);
        let mask = table_size - 1;
        let inv_cell = 1.0 / cell_size.max(1e-9);

        self.starts.clear();
        self.starts.resize(table_size + 1, 0);
        self.cells.clear();
        self.cells.reserve(n);

        for p in positions {
            let cx = floor(p.x * inv_cell) as i32;
            let cy = floor(p.y * inv_cell) as i32;
            let cz = floor(p.z * inv_cell) as i32;
            self.cells.push([cx, cy, cz]);
            let b = cell_hash(cx, cy, cz, mask);
            self.starts[b] += 1;
        }

        let mut sum = 0u32;
        for s in &mut self.starts {
            let c = *s;
            *s = sum;
            sum += c;
        }

        self.indices.clear();
        self.indices.resize(n, 0);
        let mut cursor = self.starts.clone();
        for i in 0..n {
            let [cx, cy, cz] = self.cells[i];
            let b = cell_hash(cx, cy, cz, mask);
            let slot = cursor[b] as usize;
            self.indices[slot] = i as u32;
            cursor[b] += 1;
        }
    }

    /// Collects every candidate grain pair `(i, j)` (`i < j`) whose centres are
    /// closer than `bridge_factor * (radii[i] + radii[j])`.
    pub(crate) fn collect_pairs(
        &self,
        positions: &[Vec3],
        radii: &[f64],
        bridge_factor: f64,
        out: &mut Vec<(u32, u32)>,
    ) {
        let n = positions.len();
        let table_size = self.starts.len().saturating_sub(1);
        let mask = table_size.saturating_sub(1);
        out.clear();

        let mut visited_buckets = [usize::MAX; 27];
        for i in 0..n {
            let [cx, cy, cz] = self.cells[i];
            let pi = positions[i];
            let ri = radii[i];
            let mut visited_count = 0usize;

            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let b = cell_hash(cx + dx, cy + dy, cz + dz, mask);
                        let dup = visited_buckets
                            .iter()
                            .take(visited_count)
                            .any(|&vb| vb == b);
                        if dup {
                            continue;
                        }
                        visited_buckets[visited_count] = b;
                        visited_count += 1;

                        let start = self.starts[b] as usize;
                        let end = self.starts[b + 1] as usize;
                        for slot in start..end {
                            let j = self.indices[slot] as usize;
                            if j <= i {
                                continue;
                            }
                            let [jcx, jcy, jcz] = self.cells[j];
                            if (jcx - cx).abs() > 1 || (jcy - cy).abs() > 1 || (jcz - cz).abs() > 1
                            {
                                continue;
                            }
                            let max_d = (ri + radii[j]) * bridge_factor;
                            let diff = pi - positions[j];
                            if diff.length_squared() < max_d * max_d {
                                out.push((i as u32, j as u32));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Deterministic spatial hash for integer grid cell `(cx, cy, cz)`.
#[inline]
pub(crate) fn cell_hash(cx: i32, cy: i32, cz: i32, mask: usize) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093)
        ^ (cy as u32).wrapping_mul(19_349_663)
        ^ (cz as u32).wrapping_mul(83_492_791);
    (h as usize) & mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Empty and single-grain sets produce zero neighbour pairs.
    #[test]
    fn empty_and_single_grain_yield_no_pairs() {
        let mut sh = SpatialHash::new();
        let mut pairs = Vec::new();
        sh.build(&[], 0.02);
        sh.collect_pairs(&[], &[], 1.0, &mut pairs);
        assert!(pairs.is_empty());

        let pos = vec![Vec3::new(0.0, 0.0, 0.0)];
        let rad = vec![0.01];
        sh.build(&pos, 0.02);
        sh.collect_pairs(&pos, &rad, 1.0, &mut pairs);
        assert!(pairs.is_empty());
    }

    /// Overlapping and capillary-bridge pairs are found across cell boundaries
    /// without duplicates, while separated grains are skipped.
    #[test]
    fn finds_overlapping_and_bridge_pairs_across_cell_boundaries() {
        let pos = vec![
            Vec3::new(0.019, 0.0, 0.0),
            Vec3::new(0.036, 0.0, 0.0), // 0.017 from 0: overlaps across x=0.02 boundary
            Vec3::new(0.058, 0.0, 0.0), // 0.022 from 1 (in 1.35*2r=0.027), 0.039 from 0 (outside)
            Vec3::new(1.0, 1.0, 1.0),   // isolated
        ];
        let rad = vec![0.01; 4];
        let mut sh = SpatialHash::new();
        let mut pairs = Vec::new();

        sh.build(&pos, 0.02);
        sh.collect_pairs(&pos, &rad, 1.0, &mut pairs);
        assert_eq!(pairs, vec![(0, 1)]);

        sh.build(&pos, 0.027);
        sh.collect_pairs(&pos, &rad, 1.35, &mut pairs);
        assert_eq!(pairs, vec![(0, 1), (1, 2)]);
    }

    /// Rebuilding with the same input produces identical deterministic pair order.
    #[test]
    fn pair_collection_is_deterministic() {
        let mut pos = Vec::new();
        let mut rad = Vec::new();
        for ix in 0..4 {
            for iy in 0..4 {
                pos.push(Vec3::new(ix as f64 * 0.015, iy as f64 * 0.015, 0.0));
                rad.push(0.01);
            }
        }
        let mut sh = SpatialHash::new();
        let mut p1 = Vec::new();
        let mut p2 = Vec::new();
        sh.build(&pos, 0.02);
        sh.collect_pairs(&pos, &rad, 1.0, &mut p1);
        sh.build(&pos, 0.02);
        sh.collect_pairs(&pos, &rad, 1.0, &mut p2);
        assert_eq!(p1, p2);
        assert!(!p1.is_empty());
    }
}
