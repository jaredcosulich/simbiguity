//! Deterministic 2D periodic cell grid for the Vicsek model on `[0, L) × [0, L)`.

use alloc::vec::Vec;

use simbiguity_math::float::floor;

use crate::neighbours::resize_buf;

/// Reusable 2D periodic cell grid for the Vicsek model on `[0, L) × [0, L)`.
#[derive(Debug, Clone, PartialEq)]
pub struct PeriodicGrid2D {
    side_cells: usize,
    starts: Vec<u32>,
    sorted_indices: Vec<u32>,
}

impl Default for PeriodicGrid2D {
    fn default() -> Self {
        Self::new()
    }
}

impl PeriodicGrid2D {
    /// Creates an empty 2D periodic grid.
    pub fn new() -> PeriodicGrid2D {
        PeriodicGrid2D {
            side_cells: 1,
            starts: Vec::new(),
            sorted_indices: Vec::new(),
        }
    }

    /// Rebuilds the periodic grid for `positions` inside `[0, box_size)²` with
    /// cell size at least `radius`.
    #[inline(never)]
    pub fn rebuild(&mut self, positions: &[(f64, f64)], box_size: f64, radius: f64) {
        let side = (floor(box_size / radius.max(1e-6)) as usize).clamp(1, 128);
        self.side_cells = side;
        let total_cells = side * side;
        resize_buf(&mut self.starts, total_cells + 1, 0);
        self.starts.fill(0);

        let n = positions.len();
        resize_buf(&mut self.sorted_indices, n, 0);
        let scale = side as f64 / box_size;

        for &(x, y) in positions {
            let cx = (floor(x * scale) as isize).rem_euclid(side as isize) as usize;
            let cy = (floor(y * scale) as isize).rem_euclid(side as isize) as usize;
            self.starts[cy * side + cx + 1] += 1;
        }
        for c in 1..=total_cells {
            self.starts[c] += self.starts[c - 1];
        }
        for (idx, &(x, y)) in positions.iter().enumerate() {
            let cx = (floor(x * scale) as isize).rem_euclid(side as isize) as usize;
            let cy = (floor(y * scale) as isize).rem_euclid(side as isize) as usize;
            let cell = cy * side + cx;
            let dst = self.starts[cell] as usize;
            self.starts[cell] = (dst + 1) as u32;
            self.sorted_indices[dst] = idx as u32;
        }
        self.starts.copy_within(0..total_cells, 1);
        self.starts[0] = 0;
    }

    #[inline(never)]
    fn for_each_candidate_dyn(&self, x: f64, y: f64, box_size: f64, f: &mut dyn FnMut(usize)) {
        let side = self.side_cells;
        if side <= 2 {
            for &idx in &self.sorted_indices {
                f(idx as usize);
            }
            return;
        }
        let scale = side as f64 / box_size;
        let cx = (floor(x * scale) as isize).rem_euclid(side as isize);
        let cy = (floor(y * scale) as isize).rem_euclid(side as isize);
        let side_i = side as isize;
        for dy in -1..=1 {
            let ny = (cy + dy).rem_euclid(side_i) as usize;
            let row = ny * side;
            for dx in -1..=1 {
                let nx = (cx + dx).rem_euclid(side_i) as usize;
                let cell = row + nx;
                let start = self.starts[cell] as usize;
                let end = self.starts[cell + 1] as usize;
                for &idx in &self.sorted_indices[start..end] {
                    f(idx as usize);
                }
            }
        }
    }

    /// Visits every index in the 3×3 periodic cell neighbourhood of `(x, y)`.
    #[inline]
    pub fn for_each_candidate(&self, x: f64, y: f64, box_size: f64, mut f: impl FnMut(usize)) {
        self.for_each_candidate_dyn(x, y, box_size, &mut f);
    }
}
