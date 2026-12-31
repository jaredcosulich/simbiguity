//! Hydrological flow routing: D8 steepest descent, Barnes–Lehman–Mulla (2014)
//! Priority-Flood depression filling and lake depth, Braun–Willett (2013) O(n)
//! topological drainage stack, D8 flow accumulation, and multiple-flow-direction
//! (MFD) accumulation for river width and rendering masks.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use crate::d8::compute_raw_d8_receivers;
#[cfg(not(target_arch = "wasm32"))]
use crate::d8::update_receivers_near_raised;
use crate::priority_flood::run_priority_flood_with_eps;
#[cfg(not(target_arch = "wasm32"))]
use crate::priority_flood_local::try_local_pit_flood;
#[cfg(not(target_arch = "wasm32"))]
use crate::priority_flood_region::run_priority_flood_region;

pub use crate::d8::{boundary_outlet_sum, count_pits, d8_distance_factor};
pub use crate::mfd::compute_mfd_accumulation;
pub use crate::priority_flood::priority_flood;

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
    // In-degree scratch buffer for leaf-peeling topological order + area accumulation.
    donor_count: Vec<u32>,
    // Priority-flood scratch buffers (reused across steps for zero-alloc stepping).
    visited: Vec<u8>,
    open_heap: Vec<(u64, u32)>,
    pit_queue: VecDeque<u32>,
    #[cfg(not(target_arch = "wasm32"))]
    pit_cells: Vec<u32>,
    #[cfg(not(target_arch = "wasm32"))]
    raised_cells: Vec<u32>,
    #[cfg(not(target_arch = "wasm32"))]
    comp_cells: Vec<u32>,
    #[cfg(not(target_arch = "wasm32"))]
    rim_cells: Vec<u32>,
    raw_pits: Vec<u32>,
    #[cfg(not(target_arch = "wasm32"))]
    basin_max_filled: Vec<f64>,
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
            visited: vec![0; n],
            open_heap: Vec::with_capacity(n / 2 + width * 2 + height * 2),
            pit_queue: VecDeque::with_capacity(width * 2 + height * 2),
            #[cfg(not(target_arch = "wasm32"))]
            pit_cells: Vec::with_capacity(width * 2 + height * 2),
            #[cfg(not(target_arch = "wasm32"))]
            raised_cells: Vec::with_capacity(width * 2 + height * 2),
            #[cfg(not(target_arch = "wasm32"))]
            comp_cells: Vec::with_capacity(width * 2 + height * 2),
            #[cfg(not(target_arch = "wasm32"))]
            rim_cells: Vec::with_capacity(width * 2 + height * 2),
            raw_pits: Vec::with_capacity(width * 2 + height * 2),
            #[cfg(not(target_arch = "wasm32"))]
            basin_max_filled: Vec::with_capacity(width),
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
            &mut self.raw_pits,
        );
        self.last_raw_pits = pits;

        if pits == 0 {
            self.lake_depth.fill(0.0);
            self.lake_level.copy_from_slice(heights);
            self.filled.copy_from_slice(heights);
        } else {
            self.run_region_flood_and_update_receivers(heights);
        }

        self.build_stack_and_accumulate();
    }

    /// Timed variant of [`Self::route_d8`] returning `(routing_ns, flood_ns)`
    /// where `routing_ns` covers the raw D8 scan + topological stack/area pass
    /// and `flood_ns` covers Priority-Flood + local receiver updates.
    #[cfg(any(test, feature = "std"))]
    pub(crate) fn route_d8_timed(&mut self, heights: &[f64]) -> (u64, u64) {
        let n = self.width * self.height;
        debug_assert_eq!(heights.len(), n);

        let t0 = std::time::Instant::now();
        let pits = compute_raw_d8_receivers(
            self.width,
            self.height,
            heights,
            &mut self.receiver,
            &mut self.receiver_dist,
            &mut self.raw_pits,
        );
        self.last_raw_pits = pits;
        let t1 = std::time::Instant::now();

        if pits == 0 {
            self.lake_depth.fill(0.0);
            self.lake_level.copy_from_slice(heights);
            self.filled.copy_from_slice(heights);
        } else {
            self.run_region_flood_and_update_receivers(heights);
        }
        let t2 = std::time::Instant::now();

        self.build_stack_and_accumulate();
        let t3 = std::time::Instant::now();

        let routing_ns = (t1 - t0).as_nanos() as u64 + (t3 - t2).as_nanos() as u64;
        let flood_ns = (t2 - t1).as_nanos() as u64;
        (routing_ns, flood_ns)
    }

    /// Runs local uphill pit filling first (solving scattered small depressions
    /// without touching unraised hillslopes), falling back to pit-region
    /// Priority-Flood for large or compound lakes, then updates D8 receivers
    /// only on raised cells and their 1-ring interior neighbours.
    ///
    /// On `wasm32` bridges (small interactive grids with tight `.wasm` size
    /// budgets), runs the bit-identical full Barnes (2014) Priority-Flood + D8
    /// rescan directly so bridges avoid linking the large-grid acceleration
    /// kernels.
    fn run_region_flood_and_update_receivers(&mut self, heights: &[f64]) {
        #[cfg(target_arch = "wasm32")]
        let remaining = {
            self.run_priority_flood_with_eps(heights, 1e-7);
            compute_raw_d8_receivers(
                self.width,
                self.height,
                &self.filled,
                &mut self.receiver,
                &mut self.receiver_dist,
                &mut self.raw_pits,
            )
        };

        #[cfg(not(target_arch = "wasm32"))]
        let remaining = {
            let solved_locally = try_local_pit_flood(
                self.width,
                self.height,
                heights,
                &self.receiver,
                &mut self.raw_pits,
                1e-7,
                &mut self.visited,
                &mut self.filled,
                &mut self.lake_level,
                &mut self.lake_depth,
                &mut self.open_heap,
                &mut self.pit_queue,
                &mut self.comp_cells,
                &mut self.rim_cells,
                &mut self.pit_cells,
                &mut self.donor_count,
                &mut self.basin_max_filled,
                &mut self.raised_cells,
            );

            if !solved_locally {
                run_priority_flood_region(
                    self.width,
                    self.height,
                    heights,
                    &self.receiver,
                    1e-7,
                    &mut self.visited,
                    &mut self.filled,
                    &mut self.lake_level,
                    &mut self.lake_depth,
                    &mut self.open_heap,
                    &mut self.pit_queue,
                    &mut self.pit_cells,
                    &mut self.raised_cells,
                    &mut self.comp_cells,
                    &mut self.rim_cells,
                );
            }

            update_receivers_near_raised(
                self.width,
                self.height,
                &self.filled,
                &self.raised_cells,
                &mut self.visited,
                &mut self.receiver,
                &mut self.receiver_dist,
            )
        };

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
                &mut self.raw_pits,
            );
        }
    }

    /// Runs Barnes, Lehman & Mulla (2014) Improved Priority-Flood (min-heap +
    /// FIFO pit queue) to fill every closed depression, recording exact flat
    /// `lake_level`/`lake_depth` and a strictly pit-free `filled` surface.
    pub(crate) fn run_priority_flood(&mut self, heights: &[f64]) {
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

    /// Builds the O(n) topological drainage stack (outlets first, ridges last)
    /// and accumulates exact D8 contributing cell counts in a single
    /// leaf-peeling chain pass over the receiver forest.
    fn build_stack_and_accumulate(&mut self) {
        let n = self.width * self.height;
        self.donor_count.fill(0);
        self.area_cells.fill(1.0);

        for i in 0..n {
            let r = self.receiver[i] as usize;
            if r != i {
                self.donor_count[r] += 1;
            }
        }

        self.stack.resize(n, 0);
        let mut write_pos = n;

        for start in 0..n {
            if self.donor_count[start] != 0 {
                continue;
            }
            let mut u = start;
            loop {
                if write_pos == 0 {
                    break;
                }
                write_pos -= 1;
                self.stack[write_pos] = u as u32;
                let r = self.receiver[u] as usize;
                if r == u {
                    break;
                }
                self.area_cells[r] += self.area_cells[u];
                let rem = self.donor_count[r] - 1;
                if rem != 0 {
                    self.donor_count[r] = rem;
                    break;
                }
                // Mark `r` as already peeled so the outer scan skips it if `r > start`.
                self.donor_count[r] = u32::MAX;
                u = r;
            }
        }

        if write_pos > 0 {
            self.stack.drain(..write_pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `FlowWorkspace::route_d8_timed` produces the exact same receivers,
    /// `filled` surface, and `area_cells` as `route_d8` on both pit-free and
    /// cratered surfaces, and `build_stack_and_accumulate` orders every
    /// receiver ahead of its donors while summing outlet area to `w * h`.
    #[test]
    fn route_d8_timed_and_leaf_peeling_stack_preserve_topological_invariants() {
        let (w, h) = (9, 9);
        let mut heights = vec![0.0; w * h];
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let d = ((x as isize - 4).abs() + (y as isize - 4).abs()) as f64;
                heights[y * w + x] = if d <= 2.0 { 5.0 + d } else { 20.0 - d };
            }
        }

        let mut ws_plain = FlowWorkspace::new(w, h);
        ws_plain.route_d8(&heights);

        let mut ws_timed = FlowWorkspace::new(w, h);
        let (routing_ns, flood_ns) = ws_timed.route_d8_timed(&heights);

        assert_eq!(ws_plain.receiver, ws_timed.receiver);
        assert_eq!(ws_plain.filled, ws_timed.filled);
        assert_eq!(ws_plain.area_cells, ws_timed.area_cells);
        assert_eq!(ws_plain.stack, ws_timed.stack);
        assert!(routing_ns + flood_ns > 0);

        // Verify topological order: every cell appears AFTER its receiver in `stack`.
        let mut pos = vec![0usize; w * h];
        for (idx, &cell) in ws_plain.stack.iter().enumerate() {
            pos[cell as usize] = idx;
        }
        assert_eq!(ws_plain.stack.len(), w * h);
        for i in 0..(w * h) {
            let r = ws_plain.receiver[i] as usize;
            if r != i {
                assert!(pos[r] < pos[i], "receiver {r} must precede donor {i}");
            }
        }
        assert_eq!(
            boundary_outlet_sum(w, h, &ws_plain.area_cells),
            (w * h) as f64
        );
    }
}
