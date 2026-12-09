//! Barnes–Lehman–Mulla (2014) Improved Priority-Flood depression filling and
//! deterministic binary min-heap ordering.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::flow::{D8_DX, D8_DY};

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
struct MinHeap<'a> {
    data: &'a mut Vec<(u64, u32)>,
}

impl<'a> MinHeap<'a> {
    fn from_scratch(data: &'a mut Vec<(u64, u32)>) -> MinHeap<'a> {
        data.clear();
        MinHeap { data }
    }

    #[inline]
    fn push(&mut self, item: (u64, u32)) {
        let mut i = self.data.len();
        self.data.push(item);
        while i > 0 {
            let p = (i - 1) >> 1;
            if self.data[i] < self.data[p] {
                self.data.swap(i, p);
                i = p;
            } else {
                break;
            }
        }
    }

    #[inline]
    fn pop(&mut self) -> Option<(u64, u32)> {
        if self.data.is_empty() {
            return None;
        }
        let last = self.data.len() - 1;
        self.data.swap(0, last);
        let out = self.data.pop();
        let len = self.data.len();
        let mut i = 0;
        loop {
            let l = (i << 1) + 1;
            if l >= len {
                break;
            }
            let r = l + 1;
            let smallest = if r < len && self.data[r] < self.data[l] {
                r
            } else {
                l
            };
            if self.data[smallest] < self.data[i] {
                self.data.swap(i, smallest);
                i = smallest;
            } else {
                break;
            }
        }
        out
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
