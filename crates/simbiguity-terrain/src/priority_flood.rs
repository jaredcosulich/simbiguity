//! Barnes–Lehman–Mulla (2014) Improved Priority-Flood depression filling and
//! deterministic binary min-heap ordering.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::d8::{D8_DX, D8_DY};
use crate::flow::FlowWorkspace;

/// Maps any finite `f64` to an order-preserving `u64` key so a binary min-heap
/// orders negative and positive elevations identically and breaks ties strictly
/// by cell index for cross-platform determinism.
#[inline]
pub(crate) fn ordered_f64_key(x: f64) -> u64 {
    let bits = x.to_bits();
    if (bits >> 63) != 0 {
        !bits
    } else {
        bits ^ (1u64 << 63)
    }
}

/// Returns a value strictly greater than `base` by at least `eps`, guarding
/// against precision loss when `|base|` is large.
#[inline]
pub(crate) fn next_strictly_higher(base: f64, eps: f64) -> f64 {
    let candidate = base + eps;
    if candidate > base {
        candidate
    } else {
        base + float::abs(base) * 1e-12 + eps
    }
}

/// Deterministic binary min-heap borrowing reusable scratch storage.
pub(crate) struct MinHeap<'a> {
    pub(crate) data: &'a mut Vec<(u64, u32)>,
}

impl<'a> MinHeap<'a> {
    pub(crate) fn from_scratch(data: &'a mut Vec<(u64, u32)>) -> MinHeap<'a> {
        data.clear();
        MinHeap { data }
    }

    #[inline]
    pub(crate) fn push(&mut self, item: (u64, u32)) {
        let mut i = self.data.len();
        self.data.push(item);
        while i > 0 {
            let p = (i - 1) >> 2;
            let parent = self.data[p];
            if item < parent {
                self.data[i] = parent;
                i = p;
            } else {
                break;
            }
        }
        self.data[i] = item;
    }

    #[inline]
    pub(crate) fn pop(&mut self) -> Option<(u64, u32)> {
        let len = self.data.len();
        if len == 0 {
            return None;
        }
        let out = self.data[0];
        let last = self.data.pop()?;
        let new_len = len - 1;
        if new_len > 0 {
            let mut i = 0;
            loop {
                let c0 = (i << 2) + 1;
                if c0 >= new_len {
                    break;
                }
                let mut smallest = c0;
                let mut best = self.data[c0];
                let end = (c0 + 4).min(new_len);
                for c in (c0 + 1)..end {
                    let cand = self.data[c];
                    if cand < best {
                        best = cand;
                        smallest = c;
                    }
                }
                if best < last {
                    self.data[i] = best;
                    i = smallest;
                } else {
                    break;
                }
            }
            self.data[i] = last;
        }
        Some(out)
    }
}

/// Runs Barnes, Lehman & Mulla (2014) Improved Priority-Flood (min-heap +
/// FIFO pit queue) to fill every closed depression, recording exact flat
/// `lake_level`/`lake_depth` and a strictly pit-free `filled` surface.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_priority_flood_with_eps(
    width: usize,
    height: usize,
    heights: &[f64],
    eps: f64,
    visited: &mut [u8],
    filled: &mut [f64],
    lake_level: &mut [f64],
    lake_depth: &mut [f64],
    open_scratch: &mut Vec<(u64, u32)>,
    pit_queue: &mut VecDeque<u32>,
) {
    let w = width;
    let h = height;

    visited.fill(0);
    filled.copy_from_slice(heights);
    lake_level.copy_from_slice(heights);
    lake_depth.fill(0.0);
    pit_queue.clear();

    let mut open = MinHeap::from_scratch(open_scratch);

    // Seed all perimeter boundary cells as base-level outlets.
    for x in 0..w {
        let top = x;
        visited[top] = 1;
        open.push((ordered_f64_key(heights[top]), top as u32));
        if h > 1 {
            let bot = (h - 1) * w + x;
            visited[bot] = 1;
            open.push((ordered_f64_key(heights[bot]), bot as u32));
        }
    }
    for y in 1..h.saturating_sub(1) {
        let left = y * w;
        visited[left] = 1;
        open.push((ordered_f64_key(heights[left]), left as u32));
        if w > 1 {
            let right = y * w + (w - 1);
            visited[right] = 1;
            open.push((ordered_f64_key(heights[right]), right as u32));
        }
    }

    let mut pit_top_level = f64::NEG_INFINITY;

    loop {
        let (c_idx, from_pit) = if let Some(p) = pit_queue.pop_front() {
            (p as usize, true)
        } else if let Some((_, o)) = open.pop() {
            (o as usize, false)
        } else {
            break;
        };

        let cx = (c_idx % w) as isize;
        let cy = (c_idx / w) as isize;
        let c_filled = filled[c_idx];
        let c_lake = if from_pit {
            pit_top_level
        } else {
            lake_level[c_idx]
        };

        for k in 0..8 {
            let nx = cx + D8_DX[k];
            let ny = cy + D8_DY[k];
            if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                continue;
            }
            let n_idx = (ny as usize) * w + (nx as usize);
            if visited[n_idx] != 0 {
                continue;
            }
            visited[n_idx] = 1;

            let nh = heights[n_idx];
            if nh <= c_filled {
                if !from_pit {
                    pit_top_level = c_lake;
                }
                let raised = next_strictly_higher(c_filled, eps);
                filled[n_idx] = raised;
                let flat_level = if from_pit { pit_top_level } else { c_lake };
                lake_level[n_idx] = flat_level;
                lake_depth[n_idx] = (flat_level - nh).max(0.0);
                pit_queue.push_back(n_idx as u32);
            } else {
                filled[n_idx] = nh;
                lake_level[n_idx] = nh;
                lake_depth[n_idx] = 0.0;
                open.push((ordered_f64_key(nh), n_idx as u32));
            }
        }
    }
}

/// Compact in-place heapsort ordering `pits` ascending by
/// `(ordered_f64_key(heights[p]), p)` without pulling in `core::slice::sort`'s
/// ~25–30 KB driftsort/ipnsort machinery into WASM bridges.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn sort_pits_ascending(heights: &[f64], pits: &mut [u32]) {
    let n = pits.len();
    if n < 2 {
        return;
    }
    let key = |p: u32| (ordered_f64_key(heights[p as usize]), p);
    let sift_down = |slice: &mut [u32], mut root: usize, end: usize| loop {
        let child = 2 * root + 1;
        if child >= end {
            break;
        }
        let mut largest = root;
        if key(slice[largest]) < key(slice[child]) {
            largest = child;
        }
        if child + 1 < end && key(slice[largest]) < key(slice[child + 1]) {
            largest = child + 1;
        }
        if largest == root {
            break;
        }
        slice.swap(root, largest);
        root = largest;
    };
    for start in (0..n / 2).rev() {
        sift_down(pits, start, n);
    }
    for end in (1..n).rev() {
        pits.swap(0, end);
        sift_down(pits, 0, end);
    }
}

/// Runs standalone Priority-Flood depression filling on `heights`, returning
/// `(filled_pit_free, lake_depth)`.
pub fn priority_flood(width: usize, height: usize, heights: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut ws = FlowWorkspace::new(width, height);
    ws.run_priority_flood(heights);
    (ws.filled, ws.lake_depth)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    /// `ordered_f64_key`, `next_strictly_higher`, and `MinHeap` preserve total
    /// order across negative/positive floats, huge magnitudes, and tie-breaks.
    #[test]
    fn min_heap_and_ordered_key_handle_signs_ties_and_large_magnitudes() {
        let vals = [-1e9, -1.0, -0.0, 0.0, 1e-9, 1.0, 1e9];
        for pair in vals.windows(2) {
            assert!(ordered_f64_key(pair[0]) <= ordered_f64_key(pair[1]));
        }
        assert!(next_strictly_higher(1.0, 1e-7) > 1.0);
        assert!(next_strictly_higher(1.0e16, 1e-7) > 1.0e16);

        let mut scratch = Vec::new();
        let mut heap = MinHeap::from_scratch(&mut scratch);
        assert_eq!(heap.pop(), None);
        for &(v, id) in &[(3.0, 2), (-2.0, 5), (3.0, 1), (0.0, 4), (-2.0, 3)] {
            heap.push((ordered_f64_key(v), id));
        }
        let mut popped = Vec::new();
        while let Some((_, id)) = heap.pop() {
            popped.push(id);
        }
        assert_eq!(popped, vec![3, 5, 4, 1, 2]);
    }
}
