//! Hydrological flow routing: D8 steepest descent, Barnes–Lehman–Mulla (2014)
//! Priority-Flood depression filling and lake depth, Braun–Willett (2013) O(n)
//! topological drainage stack, D8 flow accumulation, and multiple-flow-direction
//! (MFD) accumulation for river width and rendering masks.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::priority_flood::{ordered_f64_key, run_priority_flood_with_eps};

/// Cardinal + diagonal D8 neighbor offsets `(dx, dy)` and inverse step lengths
/// relative to cell size `1.0`.
pub(crate) const D8_DX: [isize; 8] = [-1, 0, 1, -1, 1, -1, 0, 1];
pub(crate) const D8_DY: [isize; 8] = [-1, -1, -1, 0, 0, 1, 1, 1];
const INV_SQRT_2: f64 = core::f64::consts::FRAC_1_SQRT_2;
const SQRT_2: f64 = core::f64::consts::SQRT_2;
const D8_INV_DIST: [f64; 8] = [
    INV_SQRT_2, 1.0, INV_SQRT_2, 1.0, 1.0, INV_SQRT_2, 1.0, INV_SQRT_2,
];
const D8_DIST: [f64; 8] = [SQRT_2, 1.0, SQRT_2, 1.0, 1.0, SQRT_2, 1.0, SQRT_2];

/// Reusable zero-allocation-per-step workspace for D8 routing, Priority-Flood
/// depression filling, topological ordering, and flow accumulation.
#[derive(Debug, Clone)]
pub struct FlowWorkspace {
    /// Grid width (columns).
    pub width: usize,
    /// Grid height (rows).
    pub height: usize,
    /// Downstream D8 receiver cell index (`receiver[i] == i` for boundary outlets).
    pub receiver: Vec<u32>,
    /// Step length from cell `i` to `receiver[i]` in units of `cell_size`
    /// (`1.0` cardinal, `√2` diagonal, `0.0` for outlets).
    pub receiver_dist: Vec<f64>,
    /// Topological ordering from outlets (downstream) to ridge tops (upstream).
    pub stack: Vec<u32>,
    /// D8 contributing cell count (each cell has unit area `1.0`).
    pub area_cells: Vec<f64>,
    /// Priority-flooded routing surface (monotonically pit-free when filled).
    pub filled: Vec<f64>,
    /// Flat lake water-surface elevation at each cell (`== heights[i]` outside lakes).
    pub lake_level: Vec<f64>,
    /// Standing lake depth `max(0, lake_level - height)` in metres.
    pub lake_depth: Vec<f64>,
    /// Number of interior pits detected before Priority-Flood on the last pass.
    pub last_raw_pits: usize,
    // CSR donor adjacency scratch buffers.
    donor_count: Vec<u32>,
    donor_head: Vec<u32>,
    donor_cursor: Vec<u32>,
    donors: Vec<u32>,
    // Priority-flood scratch buffers (reused across steps for zero-alloc stepping).
    visited: Vec<u8>,
    open_heap: Vec<(u64, u32)>,
    pit_queue: VecDeque<u32>,
}

impl FlowWorkspace {
    /// Allocates reusable scratch arrays for a `width × height` grid.
    pub fn new(width: usize, height: usize) -> FlowWorkspace {
        let n = width * height;
        FlowWorkspace {
            width,
            height,
            receiver: vec![0; n],
            receiver_dist: vec![0.0; n],
            stack: Vec::with_capacity(n),
            area_cells: vec![1.0; n],
            filled: vec![0.0; n],
            lake_level: vec![0.0; n],
            lake_depth: vec![0.0; n],
            last_raw_pits: 0,
            donor_count: vec![0; n],
            donor_head: vec![0; n],
            donor_cursor: vec![0; n],
            donors: vec![0; n],
            visited: vec![0; n],
            open_heap: Vec::with_capacity(n / 2 + width * 2 + height * 2),
            pit_queue: VecDeque::with_capacity(width * 2 + height * 2),
        }
    }

    /// Computes pit-free D8 receivers, lake depths (via Priority-Flood whenever
    /// any interior pit exists), the Braun–Willett topological stack, and exact
    /// D8 contributing cell counts.
    pub fn route_d8(&mut self, heights: &[f64]) {
        let n = self.width * self.height;
        debug_assert_eq!(heights.len(), n);

        // Fast path: scan steepest descent directly on `heights`.
        let pits = compute_raw_d8_receivers(
            self.width,
            self.height,
            heights,
            &mut self.receiver,
            &mut self.receiver_dist,
        );
        self.last_raw_pits = pits;

        if pits == 0 {
            self.lake_depth.fill(0.0);
            self.lake_level.copy_from_slice(heights);
            self.filled.copy_from_slice(heights);
        } else {
            self.run_priority_flood(heights);
            let remaining = compute_raw_d8_receivers(
                self.width,
                self.height,
                &self.filled,
                &mut self.receiver,
                &mut self.receiver_dist,
            );
            // Defensive fallback: if extreme floating-point magnitude prevented
            // a tiny epsilon step, fall back to a larger micro-gradient.
            if remaining > 0 {
                self.run_priority_flood_with_eps(heights, 1e-4);
                let _ = compute_raw_d8_receivers(
                    self.width,
                    self.height,
                    &self.filled,
                    &mut self.receiver,
                    &mut self.receiver_dist,
                );
            }
        }

        self.build_stack_and_accumulate();
    }

    /// Runs Barnes, Lehman & Mulla (2014) Improved Priority-Flood (min-heap +
    /// FIFO pit queue) to fill every closed depression, recording exact flat
    /// `lake_level`/`lake_depth` and a strictly pit-free `filled` surface.
    fn run_priority_flood(&mut self, heights: &[f64]) {
        self.run_priority_flood_with_eps(heights, 1e-7);
    }

    fn run_priority_flood_with_eps(&mut self, heights: &[f64], eps: f64) {
        run_priority_flood_with_eps(
            self.width,
            self.height,
            heights,
            eps,
            &mut self.visited,
            &mut self.filled,
            &mut self.lake_level,
            &mut self.lake_depth,
            &mut self.open_heap,
            &mut self.pit_queue,
        );
    }

    /// Builds the O(n) CSR donor list, DFS topological stack (outlets first),
    /// and upstream-to-downstream D8 drainage area accumulation.
    fn build_stack_and_accumulate(&mut self) {
        let n = self.width * self.height;
        self.donor_count.fill(0);

        for i in 0..n {
            let r = self.receiver[i] as usize;
            if r != i {
                self.donor_count[r] += 1;
            }
        }

        let mut offset = 0u32;
        for i in 0..n {
            self.donor_head[i] = offset;
            self.donor_cursor[i] = offset;
            offset += self.donor_count[i];
        }

        for i in 0..n {
            let r = self.receiver[i] as usize;
            if r != i {
                let pos = self.donor_cursor[r] as usize;
                self.donors[pos] = i as u32;
                self.donor_cursor[r] = (pos + 1) as u32;
            }
        }

        // Build topological stack via iterative breadth/depth traversal from outlets.
        self.stack.clear();
        for i in 0..n {
            if self.receiver[i] as usize == i {
                self.stack.push(i as u32);
            }
        }
        let mut cursor = 0usize;
        while cursor < self.stack.len() {
            let u = self.stack[cursor] as usize;
            cursor += 1;
            let start = self.donor_head[u] as usize;
            let end = start + self.donor_count[u] as usize;
            for &d in &self.donors[start..end] {
                self.stack.push(d);
            }
        }

        // Accumulate unit cell areas from ridge tops down to outlets.
        self.area_cells.fill(1.0);
        for &u_u32 in self.stack.iter().rev() {
            let u = u_u32 as usize;
            let r = self.receiver[u] as usize;
            if r != u {
                self.area_cells[r] += self.area_cells[u];
            }
        }
    }
}

/// Computes steepest-descent D8 receivers directly on `elev`, returning the
/// number of interior pits (interior cells with no strictly lower neighbour).
fn compute_raw_d8_receivers(
    width: usize,
    height: usize,
    elev: &[f64],
    receiver: &mut [u32],
    receiver_dist: &mut [f64],
) -> usize {
    let w = width;
    let h = height;
    let mut pits = 0usize;

    // Top and bottom boundary rows are outlets.
    for x in 0..w {
        receiver[x] = x as u32;
        receiver_dist[x] = 0.0;
        let b = (h - 1) * w + x;
        receiver[b] = b as u32;
        receiver_dist[b] = 0.0;
    }

    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        // Left and right boundary columns are outlets.
        receiver[row] = row as u32;
        receiver_dist[row] = 0.0;
        let right = row + (w - 1);
        receiver[right] = right as u32;
        receiver_dist[right] = 0.0;

        let row_above = row - w;
        let row_below = row + w;

        for x in 1..w.saturating_sub(1) {
            let i = row + x;
            let hi = elev[i];

            let mut best_slope = 0.0;
            let mut best_idx = i;
            let mut best_dist = 0.0;

            // Unrolled 8-neighbour steepest descent (strict `>` breaks ties
            // deterministically by neighbour order).
            let nbrs = [
                (row_above + x - 1, INV_SQRT_2, SQRT_2),
                (row_above + x, 1.0, 1.0),
                (row_above + x + 1, INV_SQRT_2, SQRT_2),
                (row + x - 1, 1.0, 1.0),
                (row + x + 1, 1.0, 1.0),
                (row_below + x - 1, INV_SQRT_2, SQRT_2),
                (row_below + x, 1.0, 1.0),
                (row_below + x + 1, INV_SQRT_2, SQRT_2),
            ];
            for (ni, inv_d, d) in nbrs {
                let drop = hi - elev[ni];
                if drop > 0.0 {
                    let slope = drop * inv_d;
                    if slope > best_slope {
                        best_slope = slope;
                        best_idx = ni;
                        best_dist = d;
                    }
                }
            }

            if best_idx == i {
                pits += 1;
            }
            receiver[i] = best_idx as u32;
            receiver_dist[i] = best_dist;
        }
    }

    pits
}

/// Counts interior pits in an elevation grid: interior cells that have no
/// strictly lower D8 neighbour. After Priority-Flood, this is guaranteed to
/// return `0`.
pub fn count_pits(width: usize, height: usize, elev: &[f64]) -> usize {
    if width < 3 || height < 3 || elev.len() != width * height {
        return 0;
    }
    let mut pits = 0usize;
    for y in 1..(height - 1) {
        let row = y * width;
        for x in 1..(width - 1) {
            let i = row + x;
            let hi = elev[i];
            let has_lower = elev[i - width - 1] < hi
                || elev[i - width] < hi
                || elev[i - width + 1] < hi
                || elev[i - 1] < hi
                || elev[i + 1] < hi
                || elev[i + width - 1] < hi
                || elev[i + width] < hi
                || elev[i + width + 1] < hi;
            if !has_lower {
                pits += 1;
            }
        }
    }
    pits
}

/// Runs standalone Priority-Flood depression filling on `heights`, returning
/// `(filled_pit_free, lake_depth)`.
pub fn priority_flood(width: usize, height: usize, heights: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut ws = FlowWorkspace::new(width, height);
    ws.run_priority_flood(heights);
    (ws.filled, ws.lake_depth)
}

/// Computes Multiple-Flow-Direction (MFD, Freeman 1991) contributing cell
/// counts on a pit-free `filled` elevation grid using slope exponent `p`
/// (typically `1.1`).
///
/// Each interior cell distributes its accumulated flow among all strictly
/// lower D8 neighbours in proportion to `slope^p`, producing natural braided
/// fans and smooth river-width masks for rendering.
pub fn compute_mfd_accumulation(
    width: usize,
    height: usize,
    filled: &[f64],
    exponent: f64,
    out: &mut [f64],
) {
    let n = width * height;
    debug_assert_eq!(filled.len(), n);
    debug_assert_eq!(out.len(), n);

    out.fill(1.0);
    if width < 3 || height < 3 {
        return;
    }

    // Sort all cell indices from highest elevation to lowest (ties broken by index)
    // using an in-place heapsort so WASM bridges avoid pulling in std's ~16 KB driftsort.
    let mut order: Vec<u32> = (0..n as u32).collect();
    let comes_before = |a: u32, b: u32| -> bool {
        let ka = ordered_f64_key(filled[a as usize]);
        let kb = ordered_f64_key(filled[b as usize]);
        ka > kb || (ka == kb && a < b)
    };
    let sift_down = |arr: &mut [u32], mut root: usize, len: usize| loop {
        let left = root * 2 + 1;
        if left >= len {
            break;
        }
        let right = left + 1;
        let mut target = root;
        if comes_before(arr[target], arr[left]) {
            target = left;
        }
        if right < len && comes_before(arr[target], arr[right]) {
            target = right;
        }
        if target == root {
            break;
        }
        arr.swap(root, target);
        root = target;
    };
    for start in (0..n / 2).rev() {
        sift_down(&mut order, start, n);
    }
    for end in (1..n).rev() {
        order.swap(0, end);
        sift_down(&mut order, 0, end);
    }

    let p = exponent.max(0.1);
    for &idx_u32 in &order {
        let i = idx_u32 as usize;
        let x = i % width;
        let y = i / width;
        if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
            continue;
        }
        let hi = filled[i];
        let mut weights = [0.0f64; 8];
        let mut w_sum = 0.0;
        let mut nbr_indices = [0usize; 8];

        for k in 0..8 {
            let nx = (x as isize + D8_DX[k]) as usize;
            let ny = (y as isize + D8_DY[k]) as usize;
            let ni = ny * width + nx;
            nbr_indices[k] = ni;
            let drop = hi - filled[ni];
            if drop > 0.0 {
                let s = drop * D8_INV_DIST[k];
                let wt = if (p - 1.0).abs() < 1e-9 {
                    s
                } else {
                    float::powf(s, p)
                };
                weights[k] = wt;
                w_sum += wt;
            }
        }

        if w_sum > 0.0 {
            let flow = out[i];
            let inv = flow / w_sum;
            for k in 0..8 {
                if weights[k] > 0.0 {
                    out[nbr_indices[k]] += weights[k] * inv;
                }
            }
        }
    }
}

/// Sums D8 flow accumulation over all perimeter boundary outlet cells.
/// For any pit-free drainage network this equals `(width * height) as f64`.
pub fn boundary_outlet_sum(width: usize, height: usize, area_cells: &[f64]) -> f64 {
    let mut total = 0.0;
    for y in 0..height {
        for x in 0..width {
            if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                total += area_cells[y * width + x];
            }
        }
    }
    total
}

/// D8 step distance multiplier (`1.0` or `√2`) for neighbour slot `k` (`0..8`).
#[inline]
pub const fn d8_distance_factor(k: usize) -> f64 {
    D8_DIST[k]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `d8_distance_factor` returns 1.0 for cardinal neighbours and
    /// √2 for diagonal neighbours across all eight D8 slots.
    #[test]
    fn d8_distance_factor_matches_cardinal_and_diagonal_steps() {
        let f: fn(usize) -> f64 = d8_distance_factor;
        let mut cardinals = 0;
        let mut diagonals = 0;
        for k in 0..8 {
            let d = core::hint::black_box(f)(k);
            if (d - 1.0).abs() < 1e-12 {
                cardinals += 1;
            } else if (d - core::f64::consts::SQRT_2).abs() < 1e-12 {
                diagonals += 1;
            } else {
                panic!("unexpected D8 distance {d} at slot {k}");
            }
        }
        assert_eq!(cardinals, 4);
        assert_eq!(diagonals, 4);
    }
}
