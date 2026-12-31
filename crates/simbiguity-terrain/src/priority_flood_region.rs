//! Pit-region-restricted Barnes–Lehman–Mulla (2014) Priority-Flood depression
//! filling. Cells whose raw steepest-descent path already drains to the grid
//! perimeter never enter the min-heap; each 8-connected pit-draining component
//! is flooded independently from its 1-cell border rim and terminates early as
//! soon as all raw pits in that component are visited and `pit_queue` drains.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::d8::{D8_DX, D8_DY};
use crate::priority_flood::{
    next_strictly_higher, ordered_f64_key, run_priority_flood_with_eps, MinHeap,
};

// Bit 0 is set ONLY for border-draining states (`STATE_BORDER`, `STATE_RIM_SEEDED`)
// so the `overshoot` guard checks `(state & 1) != 0` in one instruction.
const STATE_UNVISITED: u8 = 0;
const STATE_BORDER: u8 = 1;
const STATE_UNVISITED_PIT: u8 = 2;
const STATE_RIM_SEEDED: u8 = 3;
const STATE_PIT_PENDING: u8 = 4;
const STATE_PIT_VISITED: u8 = 6;
const STATE_DONE: u8 = 8;

/// Partitions all cells into `STATE_BORDER` (raw steepest-descent path reaches
/// the perimeter) and `STATE_PIT_PENDING` (drains into an interior pit) in a
/// single memoized O(n) pass, recording every pit-draining cell in `pit_cells`.
fn partition_pit_region(
    w: usize,
    h: usize,
    raw_receiver: &[u32],
    visited: &mut [u8],
    pit_cells: &mut Vec<u32>,
    walk_stack: &mut Vec<u32>,
) {
    visited.fill(STATE_UNVISITED);
    pit_cells.clear();
    walk_stack.clear();

    for x in 0..w {
        visited[x] = STATE_BORDER;
        if h > 1 {
            visited[(h - 1) * w + x] = STATE_BORDER;
        }
    }
    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        visited[row] = STATE_BORDER;
        if w > 1 {
            visited[row + (w - 1)] = STATE_BORDER;
        }
    }

    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        for x in 1..w.saturating_sub(1) {
            let i = row + x;
            if visited[i] != STATE_UNVISITED {
                continue;
            }
            let r = raw_receiver[i] as usize;
            if r == i {
                visited[i] = STATE_PIT_PENDING;
                pit_cells.push(i as u32);
                continue;
            }
            let lr = visited[r];
            if lr != STATE_UNVISITED {
                visited[i] = lr;
                if lr == STATE_PIT_PENDING {
                    pit_cells.push(i as u32);
                }
                continue;
            }

            walk_stack.clear();
            let mut cur = i;
            let label = loop {
                walk_stack.push(cur as u32);
                let next = raw_receiver[cur] as usize;
                if next == cur {
                    break STATE_PIT_PENDING;
                }
                let ln = visited[next];
                if ln != STATE_UNVISITED {
                    break ln;
                }
                cur = next;
            };
            for &u_u32 in walk_stack.iter() {
                visited[u_u32 as usize] = label;
            }
            if label == STATE_PIT_PENDING {
                pit_cells.extend_from_slice(walk_stack);
            }
        }
    }
}

/// Extracts one 8-connected `D_pit` component starting at `seed`, marks its
/// cells `STATE_UNVISITED` / `STATE_UNVISITED_PIT`, seeds `open` with its
/// 1-cell `STATE_BORDER` rim (recorded in `rim_cells`), and returns the number
/// of raw interior pits inside this component.
#[allow(clippy::too_many_arguments)]
fn extract_component_and_seed_rim(
    w: usize,
    seed: u32,
    heights: &[f64],
    raw_receiver: &[u32],
    visited: &mut [u8],
    comp_cells: &mut Vec<u32>,
    rim_cells: &mut Vec<u32>,
    open: &mut MinHeap<'_>,
) -> usize {
    comp_cells.clear();
    rim_cells.clear();

    let s = seed as usize;
    let mut comp_pits = 0usize;
    visited[s] = if raw_receiver[s] as usize == s {
        comp_pits += 1;
        STATE_UNVISITED_PIT
    } else {
        STATE_UNVISITED
    };
    comp_cells.push(seed);

    let mut head = 0usize;
    while head < comp_cells.len() {
        let p = comp_cells[head] as usize;
        head += 1;
        // Every cell in `pit_cells` is strictly interior, so all 8 neighbours are in bounds.
        let nbrs = [
            p - w - 1,
            p - w,
            p - w + 1,
            p - 1,
            p + 1,
            p + w - 1,
            p + w,
            p + w + 1,
        ];
        for ni in nbrs {
            let st = visited[ni];
            if st == STATE_PIT_PENDING {
                visited[ni] = if raw_receiver[ni] as usize == ni {
                    comp_pits += 1;
                    STATE_UNVISITED_PIT
                } else {
                    STATE_UNVISITED
                };
                comp_cells.push(ni as u32);
            } else if st == STATE_BORDER {
                visited[ni] = STATE_RIM_SEEDED;
                rim_cells.push(ni as u32);
                open.push((ordered_f64_key(heights[ni]), ni as u32));
            }
        }
    }

    comp_pits
}

/// Processes one D8 neighbour `n_idx` during a component flood. Returns `true`
/// if a `pit_queue` micro-gradient step overshot an already-resolved `D_border`
/// neighbour above `pit_top_level` (signalling full-flood fallback).
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn visit_region_neighbor(
    n_idx: usize,
    from_pit: bool,
    c_filled: f64,
    c_lake: f64,
    eps: f64,
    heights: &[f64],
    visited: &mut [u8],
    filled: &mut [f64],
    lake_level: &mut [f64],
    lake_depth: &mut [f64],
    open: &mut MinHeap<'_>,
    pit_queue: &mut VecDeque<u32>,
    raised_cells: &mut Vec<u32>,
    pit_top_level: &mut f64,
    comp_pits: &mut usize,
) -> bool {
    let state = visited[n_idx];
    if state != STATE_UNVISITED && state != STATE_UNVISITED_PIT {
        return from_pit
            && (state & 1) != 0
            && heights[n_idx] > *pit_top_level
            && heights[n_idx] <= c_filled;
    }
    if state == STATE_UNVISITED_PIT {
        *comp_pits -= 1;
    }
    visited[n_idx] = STATE_PIT_VISITED;

    let nh = heights[n_idx];
    if nh <= c_filled {
        if !from_pit {
            *pit_top_level = c_lake;
        }
        let raised = next_strictly_higher(c_filled, eps);
        filled[n_idx] = raised;
        let flat_level = if from_pit { *pit_top_level } else { c_lake };
        lake_level[n_idx] = flat_level;
        lake_depth[n_idx] = (flat_level - nh).max(0.0);
        pit_queue.push_back(n_idx as u32);
        raised_cells.push(n_idx as u32);
    } else {
        filled[n_idx] = nh;
        lake_level[n_idx] = nh;
        lake_depth[n_idx] = 0.0;
        open.push((ordered_f64_key(nh), n_idx as u32));
    }
    false
}

/// Floods a single 8-connected `D_pit` component from its seeded rim `open`,
/// stopping early as soon as `pit_queue` is empty and `comp_pits == 0`.
/// Returns `true` if a micro-gradient overshoot requires full-flood fallback.
#[allow(clippy::too_many_arguments)]
fn flood_single_component(
    w: usize,
    h: usize,
    heights: &[f64],
    eps: f64,
    mut comp_pits: usize,
    visited: &mut [u8],
    filled: &mut [f64],
    lake_level: &mut [f64],
    lake_depth: &mut [f64],
    open: &mut MinHeap<'_>,
    pit_queue: &mut VecDeque<u32>,
    raised_cells: &mut Vec<u32>,
) -> bool {
    let mut pit_top_level = f64::NEG_INFINITY;

    loop {
        let (c_idx, from_pit) = if let Some(p) = pit_queue.pop_front() {
            (p as usize, true)
        } else if comp_pits == 0 {
            return false;
        } else if let Some((_, o)) = open.pop() {
            (o as usize, false)
        } else {
            return false;
        };

        let c_filled = filled[c_idx];
        let c_lake = if from_pit {
            pit_top_level
        } else {
            lake_level[c_idx]
        };

        let cx = c_idx % w;
        let cy = c_idx / w;
        if cx > 0 && cy > 0 && cx + 1 < w && cy + 1 < h {
            let nbrs = [
                c_idx - w - 1,
                c_idx - w,
                c_idx - w + 1,
                c_idx - 1,
                c_idx + 1,
                c_idx + w - 1,
                c_idx + w,
                c_idx + w + 1,
            ];
            for n_idx in nbrs {
                if visit_region_neighbor(
                    n_idx,
                    from_pit,
                    c_filled,
                    c_lake,
                    eps,
                    heights,
                    visited,
                    filled,
                    lake_level,
                    lake_depth,
                    open,
                    pit_queue,
                    raised_cells,
                    &mut pit_top_level,
                    &mut comp_pits,
                ) {
                    return true;
                }
            }
        } else {
            let cx_i = cx as isize;
            let cy_i = cy as isize;
            for k in 0..8 {
                let nx = cx_i + D8_DX[k];
                let ny = cy_i + D8_DY[k];
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let n_idx = (ny as usize) * w + (nx as usize);
                if visit_region_neighbor(
                    n_idx,
                    from_pit,
                    c_filled,
                    c_lake,
                    eps,
                    heights,
                    visited,
                    filled,
                    lake_level,
                    lake_depth,
                    open,
                    pit_queue,
                    raised_cells,
                    &mut pit_top_level,
                    &mut comp_pits,
                ) {
                    return true;
                }
            }
        }
    }
}

/// Runs Barnes, Lehman & Mulla (2014) Improved Priority-Flood restricted to
/// each 8-connected component of the pit-draining subgraph (`D_pit`) determined
/// from `raw_receiver`.
///
/// Every cell whose raw steepest-descent path already reaches the perimeter
/// (`D_border`) is resolved without entering the heap; each component is seeded
/// only from its 1-cell border rim and terminates immediately once all raw pits
/// in that component are visited and `pit_queue` drains. Every cell whose
/// elevation was raised (`filled[i] != heights[i]`) is appended to `raised_cells`.
///
/// If a `pit_queue` micro-gradient step ever reaches an unpopped `D_border`
/// cell above `pit_top_level`, falls back to full [`run_priority_flood_with_eps`]
/// so `filled`, `lake_level`, and `lake_depth` stay bit-for-bit identical to
/// the full flood on every heightfield.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_priority_flood_region(
    width: usize,
    height: usize,
    heights: &[f64],
    raw_receiver: &[u32],
    eps: f64,
    visited: &mut [u8],
    filled: &mut [f64],
    lake_level: &mut [f64],
    lake_depth: &mut [f64],
    open_scratch: &mut Vec<(u64, u32)>,
    pit_queue: &mut VecDeque<u32>,
    pit_cells: &mut Vec<u32>,
    raised_cells: &mut Vec<u32>,
    comp_cells: &mut Vec<u32>,
    rim_cells: &mut Vec<u32>,
) {
    let w = width;
    let h = height;
    let n = w * h;

    // `raised_cells` is temporarily reused as the active walk stack during partitioning.
    partition_pit_region(w, h, raw_receiver, visited, pit_cells, raised_cells);

    filled.copy_from_slice(heights);
    lake_level.copy_from_slice(heights);
    lake_depth.fill(0.0);
    pit_queue.clear();
    raised_cells.clear();

    if pit_cells.is_empty() {
        return;
    }

    let mut overshoot = false;
    for &seed_u32 in pit_cells.iter() {
        if visited[seed_u32 as usize] != STATE_PIT_PENDING {
            continue;
        }
        pit_queue.clear();
        let mut open = MinHeap::from_scratch(open_scratch);
        let comp_pits = extract_component_and_seed_rim(
            w,
            seed_u32,
            heights,
            raw_receiver,
            visited,
            comp_cells,
            rim_cells,
            &mut open,
        );

        if flood_single_component(
            w,
            h,
            heights,
            eps,
            comp_pits,
            visited,
            filled,
            lake_level,
            lake_depth,
            &mut open,
            pit_queue,
            raised_cells,
        ) {
            overshoot = true;
            break;
        }

        for &u in comp_cells.iter() {
            visited[u as usize] = STATE_DONE;
        }
        for &r in rim_cells.iter() {
            visited[r as usize] = STATE_BORDER;
        }
    }

    if overshoot {
        run_priority_flood_with_eps(
            width,
            height,
            heights,
            eps,
            visited,
            filled,
            lake_level,
            lake_depth,
            open_scratch,
            pit_queue,
        );
        raised_cells.clear();
        for i in 0..n {
            if filled[i].to_bits() != heights[i].to_bits() {
                raised_cells.push(i as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::VecDeque;
    use alloc::vec;
    use alloc::vec::Vec;

    use crate::d8::compute_raw_d8_receivers;

    use super::*;

    /// `partition_pit_region` and `extract_component_and_seed_rim` isolate a
    /// pit-draining component, count its raw pits, and seed only its 1-cell
    /// border rim into the min-heap.
    #[test]
    fn partition_and_seed_rim_isolate_pit_subgraph() {
        let (w, h) = (7, 7);
        let mut heights = vec![0.0; w * h];
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                heights[y * w + x] = 20.0;
            }
        }
        // Single interior pit at (3, 3) with a steeper rim around it.
        heights[3 * w + 3] = 5.0;

        let mut rec = vec![0u32; w * h];
        let mut dist = vec![0.0; w * h];
        let mut raw_pits_buf = Vec::new();
        let pits = compute_raw_d8_receivers(w, h, &heights, &mut rec, &mut dist, &mut raw_pits_buf);
        assert!(pits > 0);

        let mut visited = vec![0u8; w * h];
        let mut pit_cells = Vec::new();
        let mut walk_stack = Vec::new();
        partition_pit_region(w, h, &rec, &mut visited, &mut pit_cells, &mut walk_stack);
        assert!(pit_cells.contains(&(3 * w as u32 + 3)));
        assert_eq!(visited[0], STATE_BORDER);

        let mut scratch = Vec::new();
        let mut comp_cells = Vec::new();
        let mut rim_cells = Vec::new();
        let mut open = MinHeap::from_scratch(&mut scratch);
        let comp_pits = extract_component_and_seed_rim(
            w,
            pit_cells[0],
            &heights,
            &rec,
            &mut visited,
            &mut comp_cells,
            &mut rim_cells,
            &mut open,
        );
        assert_eq!(comp_pits, pits);
        assert!(
            !rim_cells.is_empty() && rim_cells.len() < w * h,
            "rim should seed only border-draining neighbours of the component"
        );
    }

    /// `run_priority_flood_region` matches full `run_priority_flood_with_eps`
    /// bit-for-bit on pit-free slopes, multi-component depressions sharing a
    /// border ridge, and deliberate large-`eps` overshoot fallback cases.
    #[test]
    fn region_flood_matches_full_flood_including_pit_free_and_overshoot_cases() {
        let (w, h) = (9, 9);
        let cases: [(&str, Vec<f64>, f64); 3] = [
            // 1. Pit-free pyramid.
            (
                "pit_free",
                (0..w * h)
                    .map(|i| {
                        let x = i % w;
                        let y = i / w;
                        x.min(w - 1 - x).min(y).min(h - 1 - y) as f64 * 5.0
                    })
                    .collect(),
                1e-7,
            ),
            // 2. Two disconnected depressions sharing a central ridge cell.
            (
                "two_components",
                (0..w * h)
                    .map(|i| {
                        let x = i % w;
                        let y = i / w;
                        if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                            0.0
                        } else if x == 2 && y == 4 {
                            5.0
                        } else if x == 6 && y == 4 {
                            12.0
                        } else if x == 4 {
                            22.0
                        } else {
                            25.0
                        }
                    })
                    .collect(),
                1e-7,
            ),
            // 3. Large epsilon triggers the overshoot fallback to full flood.
            (
                "overshoot_fallback",
                (0..w * h)
                    .map(|i| {
                        let x = i % w;
                        let y = i / w;
                        if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                            0.0
                        } else if x == 4 && y == 4 {
                            1.0
                        } else if x == 3 && y == 4 {
                            1.5
                        } else if x == 2 && y == 4 {
                            2.0
                        } else if x == 1 && y == 4 {
                            2.05
                        } else {
                            10.0
                        }
                    })
                    .collect(),
                0.5,
            ),
        ];

        for (label, heights, eps) in cases {
            let n = w * h;
            let mut rec = vec![0u32; n];
            let mut dist = vec![0.0; n];
            let mut raw_pits_buf = Vec::new();
            let _ =
                compute_raw_d8_receivers(w, h, &heights, &mut rec, &mut dist, &mut raw_pits_buf);

            let mut v_reg = vec![0u8; n];
            let mut f_reg = vec![0.0; n];
            let mut ll_reg = vec![0.0; n];
            let mut ld_reg = vec![0.0; n];
            let mut h_reg = Vec::new();
            let mut q_reg = VecDeque::new();
            let mut pc = Vec::new();
            let mut rc = Vec::new();
            let mut cc = Vec::new();
            let mut rm = Vec::new();
            run_priority_flood_region(
                w,
                h,
                &heights,
                &rec,
                eps,
                &mut v_reg,
                &mut f_reg,
                &mut ll_reg,
                &mut ld_reg,
                &mut h_reg,
                &mut q_reg,
                &mut pc,
                &mut rc,
                &mut cc,
                &mut rm,
            );

            let mut v_full = vec![0u8; n];
            let mut f_full = vec![0.0; n];
            let mut ll_full = vec![0.0; n];
            let mut ld_full = vec![0.0; n];
            let mut h_full = Vec::new();
            let mut q_full = VecDeque::new();
            run_priority_flood_with_eps(
                w,
                h,
                &heights,
                eps,
                &mut v_full,
                &mut f_full,
                &mut ll_full,
                &mut ld_full,
                &mut h_full,
                &mut q_full,
            );

            for i in 0..n {
                assert_eq!(
                    f_reg[i].to_bits(),
                    f_full[i].to_bits(),
                    "{label}: filled[{i}] mismatch"
                );
                assert_eq!(
                    ll_reg[i].to_bits(),
                    ll_full[i].to_bits(),
                    "{label}: lake_level[{i}] mismatch"
                );
                assert_eq!(
                    ld_reg[i].to_bits(),
                    ld_full[i].to_bits(),
                    "{label}: lake_depth[{i}] mismatch"
                );
            }
        }
    }
}
