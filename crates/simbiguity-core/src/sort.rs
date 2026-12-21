//! Small, low-footprint deterministic sorting helpers for `no_std` and WASM
//! builds.
//!
//! `core::slice::sort_by` and `sort_unstable_by` monomorphize several kilobytes
//! of sorting-network and partitioning machinery per `(T, closure)` pair in
//! `wasm32` targets. These helpers keep internal sorts compact, deterministic,
//! and allocation-free.

use core::cmp::Ordering;

fn swap_checked<T>(slice: &mut [T], a: usize, b: usize) {
    if a == b {
        return;
    }
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    if let Some((left, right)) = slice.split_at_mut_checked(hi) {
        if let (Some(x), Some(y)) = (left.get_mut(lo), right.first_mut()) {
            core::mem::swap(x, y);
        }
    }
}

/// Stable in-place insertion sort for small slices.
///
/// Preserves the relative order of elements that compare equal and allocates no
/// auxiliary memory.
pub fn insertion_sort_by<T, F>(slice: &mut [T], mut cmp: F)
where
    F: FnMut(&T, &T) -> Ordering,
{
    insertion_sort_dyn(slice, &mut cmp);
}

#[inline(never)]
fn insertion_sort_dyn<T>(slice: &mut [T], cmp: &mut dyn FnMut(&T, &T) -> Ordering) {
    for i in 1..slice.len() {
        let mut j = i;
        while j > 0 {
            let (Some(cur), Some(prev)) = (slice.get(j), slice.get(j - 1)) else {
                break;
            };
            if cmp(cur, prev) != Ordering::Less {
                break;
            }
            swap_checked(slice, j - 1, j);
            j -= 1;
        }
    }
}

/// Deterministic in-place `O(n log n)` heapsort with `O(1)` auxiliary space.
///
/// Unlike `insertion_sort_by`, heapsort is **not** stable on equal keys; include
/// a tie-breaker in `cmp` (such as original index) when equal elements must
/// remain in a canonical order.
pub fn heapsort_by<T, F>(slice: &mut [T], mut cmp: F)
where
    F: FnMut(&T, &T) -> Ordering,
{
    heapsort_dyn(slice, &mut cmp);
}

#[inline(never)]
fn heapsort_dyn<T>(slice: &mut [T], cmp: &mut dyn FnMut(&T, &T) -> Ordering) {
    let n = slice.len();
    if n < 2 {
        return;
    }
    for start in (0..n / 2).rev() {
        sift_down(slice, start, n, cmp);
    }
    for end in (1..n).rev() {
        swap_checked(slice, 0, end);
        sift_down(slice, 0, end, cmp);
    }
}

fn sift_down<T>(
    slice: &mut [T],
    mut root: usize,
    end: usize,
    cmp: &mut dyn FnMut(&T, &T) -> Ordering,
) {
    loop {
        let left = 2 * root + 1;
        if left >= end {
            break;
        }
        let right = left + 1;
        let child = if right < end {
            match (slice.get(left), slice.get(right)) {
                (Some(l), Some(r)) if cmp(l, r) == Ordering::Less => right,
                _ => left,
            }
        } else {
            left
        };
        let should_swap = match (slice.get(root), slice.get(child)) {
            (Some(r), Some(c)) => cmp(r, c) == Ordering::Less,
            _ => false,
        };
        if should_swap {
            swap_checked(slice, root, child);
            root = child;
        } else {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use super::{heapsort_by, insertion_sort_by};
    use crate::Rng;

    /// `insertion_sort_by` handles empty, single-element, sorted, reversed, and
    /// duplicate slices without panicking and matches `slice::sort_by`.
    #[test]
    fn insertion_sort_by_edge_cases_and_order() {
        let mut empty: [i32; 0] = [];
        insertion_sort_by(&mut empty, i32::cmp);
        assert_eq!(empty, []);

        let mut single = [42];
        insertion_sort_by(&mut single, i32::cmp);
        assert_eq!(single, [42]);

        let mut rev = [5, 4, 3, 2, 1, 0];
        insertion_sort_by(&mut rev, i32::cmp);
        assert_eq!(rev, [0, 1, 2, 3, 4, 5]);

        let mut dup = [3, 1, 3, 2, 1, 2, 3];
        insertion_sort_by(&mut dup, i32::cmp);
        assert_eq!(dup, [1, 1, 2, 2, 3, 3, 3]);
    }

    /// `insertion_sort_by` preserves original relative order for elements with
    /// equal comparison keys, ensuring callers that rely on stability get
    /// identical output to `slice::sort_by`.
    #[test]
    fn insertion_sort_by_is_stable_on_equal_keys() {
        let mut items = [(2, 'a'), (1, 'b'), (2, 'c'), (1, 'd'), (2, 'e'), (0, 'f')];
        insertion_sort_by(&mut items, |a, b| a.0.cmp(&b.0));
        assert_eq!(
            items,
            [(0, 'f'), (1, 'b'), (1, 'd'), (2, 'a'), (2, 'c'), (2, 'e')]
        );
    }

    /// `heapsort_by` handles empty, single-element, two-element, already-sorted,
    /// reversed, and all-equal slices cleanly.
    #[test]
    fn heapsort_by_edge_cases() {
        let mut empty: [u32; 0] = [];
        heapsort_by(&mut empty, u32::cmp);
        assert_eq!(empty, []);

        let mut single = [7u32];
        heapsort_by(&mut single, u32::cmp);
        assert_eq!(single, [7]);

        let mut pair = [9u32, 3];
        heapsort_by(&mut pair, u32::cmp);
        assert_eq!(pair, [3, 9]);

        let mut all_equal = [5u32; 17];
        heapsort_by(&mut all_equal, u32::cmp);
        assert_eq!(all_equal, [5u32; 17]);

        let mut rev: Vec<i32> = (0..64).rev().collect();
        heapsort_by(&mut rev, i32::cmp);
        let expected: Vec<i32> = (0..64).collect();
        assert_eq!(rev, expected);
    }

    /// `heapsort_by` with a total-order comparator (including index tie-breaker
    /// and `f64::total_cmp`) matches `slice::sort_by` across seeded inputs of
    /// varied lengths.
    #[test]
    fn heapsort_by_matches_std_sort_across_seeded_inputs() {
        let mut rng = Rng::new(0x5eed_5047);
        for len in [2, 3, 7, 16, 31, 64, 257] {
            let mut input: Vec<(f64, usize)> = (0..len)
                .map(|i| {
                    // Quantize keys so equal-key ties occur frequently.
                    let bucket = (rng.next_u32() % 11) as f64 - 5.0;
                    (bucket, i)
                })
                .collect();
            let mut expected = input.clone();
            let cmp = |a: &(f64, usize), b: &(f64, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
            heapsort_by(&mut input, cmp);
            expected.sort_by(cmp);
            assert_eq!(input, expected, "mismatch at len={len}");
        }
    }

    /// Both `insertion_sort_by` and `heapsort_by` support custom descending
    /// comparators without overflow or off-by-one errors.
    #[test]
    fn sort_helpers_support_descending_comparators() {
        let mut a = [1.5f64, -2.0, 0.0, 4.25, -0.5, 4.25];
        let mut b = a;
        insertion_sort_by(&mut a, |x, y| y.total_cmp(x));
        heapsort_by(&mut b, |x, y| y.total_cmp(x));
        assert_eq!(a, [4.25, 4.25, 1.5, 0.0, -0.5, -2.0]);
        assert_eq!(b, a);
    }
}
