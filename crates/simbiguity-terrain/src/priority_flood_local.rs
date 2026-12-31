//! Fast local uphill Priority-Flood pre-pass for isolated interior pits.
//!
//! When a landscape has small scattered micro-pits (such as eroded valleys on
//! a 512×512 plateau where < 0.2% of cells are raised), running full-component
//! Priority-Flood pops tens of thousands of unraised hillslope cells. This
//! module solves each small pit locally by climbing outward from the pit until
//! it reaches a verified strictly-lower escape cell draining to the perimeter,
//! then executing the exact Barnes–Lehman–Mulla (2014) BFS from that spillway
//! cell. Any complex or large basin (> `MAX_LOCAL_CELLS`, flat rim tie,
//! micro-gradient overshoot, or unverified neighbour) returns `false` so the
//! caller falls back to [`crate::priority_flood_region::run_priority_flood_region`]
//! with 100% bit-identical output.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::d8::{D8_DX, D8_DY};
use crate::priority_flood::{next_strictly_higher, ordered_f64_key, sort_pits_ascending, MinHeap};

/// Maximum depression size solved by the local pre-pass before deferring to
/// the region-wide Priority-Flood solver.
const MAX_LOCAL_CELLS: usize = 512;

// Low nibble holds per-pit local search state; bit 4 (`BIT_BORDER`) is a sticky
// memoization flag for cells known to drain strictly downhill via `raw_receiver`
// to the perimeter.
const STATE_MASK: u8 = 0x0F;
const BIT_BORDER: u8 = 0x10;
const LOCAL_UNVISITED: u8 = 0;
const LOCAL_RESOLVED_PIT: u8 = 1;
const LOCAL_IN_HEAP: u8 = 2;
const LOCAL_IN_BASIN: u8 = 3;
const LOCAL_BFS_DONE: u8 = 4;
const LOCAL_VERIFIED_OUTSIDE: u8 = 5;

#[inline]
fn is_perimeter(idx: usize, w: usize, h: usize) -> bool {
    let x = idx % w;
    let y = idx / w;
    x == 0 || y == 0 || x + 1 == w || y + 1 == h
}

#[inline]
fn d8_interior_nbrs(u: usize, w: usize) -> [usize; 8] {
    [
        u - w - 1,
        u - w,
        u - w + 1,
        u - 1,
        u + 1,
        u + w - 1,
        u + w,
        u + w + 1,
    ]
}

struct LocalFloodCtx<'a> {
    w: usize,
    h: usize,
    heights: &'a [f64],
    raw_receiver: &'a [u32],
    eps: f64,
    visited: &'a mut [u8],
    filled: &'a mut [f64],
    lake_level: &'a mut [f64],
    lake_depth: &'a mut [f64],
    open_scratch: &'a mut Vec<(u64, u32)>,
    pit_queue: &'a mut VecDeque<u32>,
    basin_cells: &'a mut Vec<u32>,
    touched_cells: &'a mut Vec<u32>,
    walk_stack: &'a mut Vec<u32>,
    basin_id: &'a mut [u32],
    basin_max_filled: &'a mut Vec<f64>,
    raised_cells: &'a mut Vec<u32>,
}

impl<'a> LocalFloodCtx<'a> {
    /// Checks whether `start` has a guaranteed strictly-descending drainage
    /// path to the perimeter whose every cell stays strictly below `ceiling`,
    /// memoizing verified `D_border` paths in `BIT_BORDER`.
    fn can_escape_below(&mut self, start: usize, ceiling: f64) -> bool {
        if self.heights[start] >= ceiling {
            return false;
        }
        let raw0 = self.visited[start];
        if (raw0 & BIT_BORDER) != 0 || is_perimeter(start, self.w, self.h) {
            return true;
        }
        let st0 = raw0 & STATE_MASK;
        if st0 == LOCAL_RESOLVED_PIT {
            return self.basin_max_filled[self.basin_id[start] as usize] < ceiling;
        }
        if st0 != LOCAL_UNVISITED {
            return false;
        }

        self.walk_stack.clear();
        let mut cur = start;
        let (escaped, pure_border) = loop {
            self.walk_stack.push(cur as u32);
            let next = self.raw_receiver[cur] as usize;
            if next == cur {
                break if is_perimeter(cur, self.w, self.h) {
                    (true, true)
                } else {
                    (false, false)
                };
            }
            let raw = self.visited[next];
            if (raw & BIT_BORDER) != 0 || is_perimeter(next, self.w, self.h) {
                break (true, true);
            }
            let st = raw & STATE_MASK;
            if st == LOCAL_RESOLVED_PIT {
                break (
                    self.basin_max_filled[self.basin_id[next] as usize] < ceiling,
                    false,
                );
            }
            if st != LOCAL_UNVISITED {
                break (false, false);
            }
            cur = next;
        };

        if escaped && pure_border {
            for &u in self.walk_stack.iter() {
                self.visited[u as usize] |= BIT_BORDER;
            }
        }
        escaped
    }

    fn mark_outside_tail(&mut self, basin_len_at_water: usize, water_cell: usize) {
        for &outside_u32 in &self.basin_cells[basin_len_at_water..] {
            let oi = outside_u32 as usize;
            if oi != water_cell {
                self.visited[oi] = (self.visited[oi] & BIT_BORDER) | LOCAL_VERIFIED_OUTSIDE;
            }
        }
        self.basin_cells.truncate(basin_len_at_water);
    }

    /// Climbs outward from `pit_idx` in `(heights[x], x)` order until reaching
    /// a verified escape below the current saddle `water_level`, returning the
    /// exact spillway cell and populating `basin_cells` with the strict
    /// sub-level depression.
    fn find_local_spillway(&mut self, pit_idx: usize) -> Option<usize> {
        self.basin_cells.clear();
        self.touched_cells.clear();
        self.open_scratch.clear();

        self.visited[pit_idx] = (self.visited[pit_idx] & BIT_BORDER) | LOCAL_IN_HEAP;
        self.touched_cells.push(pit_idx as u32);
        MinHeap {
            data: self.open_scratch,
        }
        .push((ordered_f64_key(self.heights[pit_idx]), pit_idx as u32));

        let mut water_level = f64::NEG_INFINITY;
        let mut water_cell = pit_idx;
        let mut basin_len_at_water = 0usize;

        while let Some((_, u_u32)) = (MinHeap {
            data: self.open_scratch,
        })
        .pop()
        {
            let u = u_u32 as usize;
            let hu = self.heights[u];

            if hu > water_level {
                water_level = hu;
                water_cell = u;
                basin_len_at_water = self.basin_cells.len();
            } else if hu == water_level && basin_len_at_water < self.basin_cells.len() {
                return None;
            }

            let mut is_escape = is_perimeter(u, self.w, self.h);
            if !is_escape {
                for ni in d8_interior_nbrs(u, self.w) {
                    let st = self.visited[ni] & STATE_MASK;
                    if st == LOCAL_IN_BASIN || st == LOCAL_IN_HEAP {
                        continue;
                    }
                    if self.heights[ni] < water_level && self.can_escape_below(ni, water_level) {
                        is_escape = true;
                        break;
                    }
                }
            }

            if is_escape {
                if u == water_cell {
                    return Some(u);
                }
                self.mark_outside_tail(basin_len_at_water, water_cell);
                self.visited[u] = (self.visited[u] & BIT_BORDER) | LOCAL_VERIFIED_OUTSIDE;
                return Some(water_cell);
            }
            if self.basin_cells.len() >= MAX_LOCAL_CELLS {
                return None;
            }

            self.visited[u] = (self.visited[u] & BIT_BORDER) | LOCAL_IN_BASIN;
            self.basin_cells.push(u as u32);

            for ni in d8_interior_nbrs(u, self.w) {
                let st = self.visited[ni] & STATE_MASK;
                if st == LOCAL_IN_BASIN || st == LOCAL_IN_HEAP {
                    continue;
                }
                if st == LOCAL_RESOLVED_PIT {
                    if self.basin_max_filled[self.basin_id[ni] as usize] < water_level {
                        self.mark_outside_tail(basin_len_at_water, water_cell);
                        return Some(water_cell);
                    }
                    return None;
                }
                self.visited[ni] = (self.visited[ni] & BIT_BORDER) | LOCAL_IN_HEAP;
                self.touched_cells.push(ni as u32);
                MinHeap {
                    data: self.open_scratch,
                }
                .push((ordered_f64_key(self.heights[ni]), ni as u32));
            }
        }

        None
    }

    /// Runs exact Barnes-2014 `pit_queue` BFS from spillway cell `u` across
    /// `basin_cells` in `0..8` neighbour order, verifying every touched
    /// outside cell.
    fn bfs_fill_local_basin(&mut self, u: usize) -> Option<f64> {
        let hu = self.heights[u];
        self.pit_queue.clear();
        let mut bfs_visited = 0usize;
        let mut max_raised = hu;
        let mut cur_idx = u;
        let mut cur_filled = hu;

        loop {
            let cx = cur_idx % self.w;
            let cy = cur_idx / self.w;
            let interior = cx > 0 && cy > 0 && cx + 1 < self.w && cy + 1 < self.h;

            for k in 0..8 {
                let n_idx = if interior {
                    ((cy as isize + D8_DY[k]) as usize) * self.w
                        + ((cx as isize + D8_DX[k]) as usize)
                } else {
                    let nx = cx as isize + D8_DX[k];
                    let ny = cy as isize + D8_DY[k];
                    if nx < 0 || ny < 0 || nx >= self.w as isize || ny >= self.h as isize {
                        continue;
                    }
                    (ny as usize) * self.w + (nx as usize)
                };

                if n_idx == u {
                    continue;
                }
                let st = self.visited[n_idx] & STATE_MASK;
                if st == LOCAL_BFS_DONE {
                    continue;
                }
                if st == LOCAL_IN_BASIN {
                    self.visited[n_idx] = (self.visited[n_idx] & BIT_BORDER) | LOCAL_BFS_DONE;
                    let raised = next_strictly_higher(cur_filled, self.eps);
                    self.filled[n_idx] = raised;
                    self.lake_level[n_idx] = hu;
                    self.lake_depth[n_idx] = (hu - self.heights[n_idx]).max(0.0);
                    if raised > max_raised {
                        max_raised = raised;
                    }
                    self.pit_queue.push_back(n_idx as u32);
                    bfs_visited += 1;
                    continue;
                }

                let nh = self.heights[n_idx];
                if nh > cur_filled || (st == LOCAL_VERIFIED_OUTSIDE && nh < hu) {
                    continue;
                }
                if nh < hu && st != LOCAL_IN_HEAP && self.can_escape_below(n_idx, hu) {
                    continue;
                }
                return None;
            }

            let Some(next_p) = self.pit_queue.pop_front() else {
                break;
            };
            cur_idx = next_p as usize;
            cur_filled = self.filled[cur_idx];
        }

        (bfs_visited == self.basin_cells.len()).then_some(max_raised)
    }

    fn reset_touched(&mut self) {
        for &t in self.touched_cells.iter() {
            self.visited[t as usize] &= BIT_BORDER;
        }
    }

    fn try_fill_single_pit(&mut self, pit_idx: usize) -> bool {
        let Some(u) = self.find_local_spillway(pit_idx) else {
            self.reset_touched();
            return false;
        };

        let hu = self.heights[u];
        if self.basin_cells.is_empty()
            || self
                .basin_cells
                .iter()
                .any(|&b| self.heights[b as usize] >= hu)
        {
            self.reset_touched();
            return false;
        }

        let Some(max_raised) = self.bfs_fill_local_basin(u) else {
            for &b in self.basin_cells.iter() {
                let bi = b as usize;
                self.filled[bi] = self.heights[bi];
                self.lake_level[bi] = self.heights[bi];
                self.lake_depth[bi] = 0.0;
            }
            self.reset_touched();
            return false;
        };

        let id = self.basin_max_filled.len() as u32;
        self.basin_max_filled.push(max_raised);
        for &t in self.touched_cells.iter() {
            let ti = t as usize;
            if (self.visited[ti] & STATE_MASK) == LOCAL_BFS_DONE {
                self.visited[ti] = LOCAL_RESOLVED_PIT;
                self.basin_id[ti] = id;
            } else {
                self.visited[ti] &= BIT_BORDER;
            }
        }
        self.raised_cells.extend_from_slice(self.basin_cells);
        true
    }
}

/// Attempts to fill every raw interior pit in `raw_pits` via fast local uphill
/// searches. Returns `true` if ALL pits were provably solved bit-identically
/// to full Barnes–Lehman–Mulla (2014) Priority-Flood (appending every raised
/// cell to `raised_cells`), or `false` if any pit requires the region-wide
/// Priority-Flood solver.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_local_pit_flood(
    width: usize,
    height: usize,
    heights: &[f64],
    raw_receiver: &[u32],
    raw_pits: &mut [u32],
    eps: f64,
    visited: &mut [u8],
    filled: &mut [f64],
    lake_level: &mut [f64],
    lake_depth: &mut [f64],
    open_scratch: &mut Vec<(u64, u32)>,
    pit_queue: &mut VecDeque<u32>,
    basin_cells: &mut Vec<u32>,
    touched_cells: &mut Vec<u32>,
    walk_stack: &mut Vec<u32>,
    basin_id: &mut [u32],
    basin_max_filled: &mut Vec<f64>,
    raised_cells: &mut Vec<u32>,
) -> bool {
    if raw_pits.is_empty() {
        return true;
    }

    // Sort raw pits lowest-first so lower valleys resolve before uphill pits
    // that spill into them.
    sort_pits_ascending(heights, raw_pits);

    visited.fill(LOCAL_UNVISITED);
    filled.copy_from_slice(heights);
    lake_level.copy_from_slice(heights);
    lake_depth.fill(0.0);
    basin_max_filled.clear();
    raised_cells.clear();

    let mut ctx = LocalFloodCtx {
        w: width,
        h: height,
        heights,
        raw_receiver,
        eps,
        visited,
        filled,
        lake_level,
        lake_depth,
        open_scratch,
        pit_queue,
        basin_cells,
        touched_cells,
        walk_stack,
        basin_id,
        basin_max_filled,
        raised_cells,
    };

    for &p_u32 in raw_pits.iter() {
        let p = p_u32 as usize;
        if (ctx.visited[p] & STATE_MASK) == LOCAL_RESOLVED_PIT {
            continue;
        }
        if !ctx.try_fill_single_pit(p) {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use alloc::collections::VecDeque;
    use alloc::vec;
    use alloc::vec::Vec;

    use crate::d8::compute_raw_d8_receivers;
    use crate::priority_flood::run_priority_flood_with_eps;

    use super::*;

    /// `try_local_pit_flood` resolves isolated and nested-valley pits
    /// bit-for-bit identically to `run_priority_flood_with_eps`, and returns
    /// `true` immediately on an empty pit list.
    #[test]
    fn try_local_pit_flood_matches_full_flood_and_handles_empty_pits() {
        let (w, h) = (11, 11);
        let n = w * h;
        let mut heights = vec![0.0; n];
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let d = x.min(w - 1 - x).min(y).min(h - 1 - y) as f64;
                heights[y * w + x] = 10.0 * d + 0.1 * (x as f64) + 0.03 * (y as f64);
            }
        }
        heights[3 * w + 3] = 5.0;
        heights[6 * w + 7] = 12.0;

        let mut rec = vec![0u32; n];
        let mut dist = vec![0.0; n];
        let mut raw_pits = Vec::new();
        assert_eq!(
            compute_raw_d8_receivers(w, h, &heights, &mut rec, &mut dist, &mut raw_pits),
            2
        );

        let mut visited = vec![0u8; n];
        let mut f_loc = vec![0.0; n];
        let mut ll_loc = vec![0.0; n];
        let mut ld_loc = vec![0.0; n];
        let mut open = Vec::new();
        let mut pq = VecDeque::new();
        let mut bc = Vec::new();
        let mut tc = Vec::new();
        let mut ws = Vec::new();
        let mut bid = vec![0u32; n];
        let mut bmax = Vec::new();
        let mut raised = Vec::new();

        let ok = try_local_pit_flood(
            w,
            h,
            &heights,
            &rec,
            &mut raw_pits,
            1e-7,
            &mut visited,
            &mut f_loc,
            &mut ll_loc,
            &mut ld_loc,
            &mut open,
            &mut pq,
            &mut bc,
            &mut tc,
            &mut ws,
            &mut bid,
            &mut bmax,
            &mut raised,
        );
        assert!(ok, "isolated pits should resolve via local pre-pass");
        assert!(!raised.is_empty());

        let mut v_full = vec![0u8; n];
        let mut f_full = vec![0.0; n];
        let mut ll_full = vec![0.0; n];
        let mut ld_full = vec![0.0; n];
        run_priority_flood_with_eps(
            w,
            h,
            &heights,
            1e-7,
            &mut v_full,
            &mut f_full,
            &mut ll_full,
            &mut ld_full,
            &mut open,
            &mut pq,
        );
        for i in 0..n {
            assert_eq!(f_loc[i].to_bits(), f_full[i].to_bits(), "filled[{i}]");
            assert_eq!(ll_loc[i].to_bits(), ll_full[i].to_bits(), "lake_level[{i}]");
            assert_eq!(ld_loc[i].to_bits(), ld_full[i].to_bits(), "lake_depth[{i}]");
        }

        // Empty pit list is an immediate `true` no-op.
        let mut no_pits = Vec::new();
        assert!(try_local_pit_flood(
            w,
            h,
            &heights,
            &rec,
            &mut no_pits,
            1e-7,
            &mut visited,
            &mut f_loc,
            &mut ll_loc,
            &mut ld_loc,
            &mut open,
            &mut pq,
            &mut bc,
            &mut tc,
            &mut ws,
            &mut bid,
            &mut bmax,
            &mut raised,
        ));
    }
}
