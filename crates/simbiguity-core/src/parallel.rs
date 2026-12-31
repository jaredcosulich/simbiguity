//! Deterministic chunked parallel execution for `no_std` simulation kernels.
//!
//! Kernels partition their iteration space with [`Chunks`], whose boundaries
//! depend solely on `(len, chunks)` and never on the active thread count.
//! Each chunk writes to a disjoint mutable slice via [`split_disjoint_mut`] or
//! [`parallel_for_chunks_mut`], guaranteeing zero data races and bit-identical
//! floating-point output across [`Serial`] and any [`ThreadPool`] size.

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ops::Range;
use core::sync::atomic::{AtomicBool, Ordering};

/// Deterministic partition of `0..len` into `chunks` contiguous, balanced ranges.
///
/// Chunk boundaries are a pure function of `(len, chunks)` and never depend on
/// how many threads execute them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunks {
    /// Total number of logical items being partitioned.
    pub len: usize,
    /// Number of non-empty chunks (`0` iff `len == 0`).
    pub chunks: usize,
}

impl Chunks {
    /// Creates a partition of `0..len` into `chunks` balanced ranges
    /// (clamped to `1..=len` when `len > 0`, or `0` when `len == 0`).
    pub fn new(len: usize, chunks: usize) -> Self {
        if len == 0 {
            Self { len: 0, chunks: 0 }
        } else {
            Self {
                len,
                chunks: chunks.clamp(1, len),
            }
        }
    }

    /// Creates a partition of `0..len` targeting `target_chunk` items per chunk.
    pub fn for_len(len: usize, target_chunk: usize) -> Self {
        if len == 0 {
            return Self { len: 0, chunks: 0 };
        }
        let target = target_chunk.max(1);
        let chunks = len.div_ceil(target).clamp(1, len);
        Self { len, chunks }
    }

    /// Total number of logical items covered by this partition.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when `len == 0`.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of chunks in this partition.
    pub fn chunks(&self) -> usize {
        self.chunks
    }

    /// Half-open index range `start..end` owned by chunk `index`.
    ///
    /// Returns an empty range at `self.len` if `index >= self.chunks`.
    pub fn range(&self, index: usize) -> Range<usize> {
        if self.chunks == 0 || index >= self.chunks {
            return self.len..self.len;
        }
        let base = self.len / self.chunks;
        let rem = self.len % self.chunks;
        let start = index * base + index.min(rem);
        let end = start + base + usize::from(index < rem);
        start..end
    }
}

/// Execution strategy for chunked, order-independent simulation kernels.
pub trait Executor: Sync {
    /// Number of worker threads participating in execution (`1` for serial).
    fn threads(&self) -> usize;

    /// Executes `job(chunk_idx)` once for every `chunk_idx` in `0..chunks`,
    /// blocking until all chunks have finished.
    fn run(&self, chunks: usize, job: &(dyn Fn(usize) + Sync));

    /// Like [`Executor::run`], with a hint `work_units` (e.g. total cells) so
    /// thread pools can run tiny grids inline without barrier overhead.
    fn run_work(&self, chunks: usize, work_units: usize, job: &(dyn Fn(usize) + Sync)) {
        let _ = work_units;
        self.run(chunks, job);
    }
}

/// Single-threaded executor that runs chunks sequentially in index order.
#[derive(Debug, Default, Clone, Copy)]
pub struct Serial;

impl Executor for Serial {
    #[inline]
    fn threads(&self) -> usize {
        1
    }

    #[inline]
    fn run(&self, chunks: usize, job: &(dyn Fn(usize) + Sync)) {
        for idx in 0..chunks {
            job(idx);
        }
    }
}

/// Splits `slice` into one disjoint `&mut [T]` per chunk in `chunks`.
///
/// Built purely on `slice::split_at_mut`, so callers never need `unsafe`.
pub fn split_disjoint_mut<'a, T>(slice: &'a mut [T], chunks: &Chunks) -> Vec<&'a mut [T]> {
    split_disjoint_strided_mut(slice, chunks, 1)
}

/// Splits `slice` into one disjoint `&mut [T]` per chunk in `chunks`, where
/// each logical index spans `stride` contiguous elements (e.g. `nx * ny` cells
/// per z-slab).
pub fn split_disjoint_strided_mut<'a, T>(
    slice: &'a mut [T],
    chunks: &Chunks,
    stride: usize,
) -> Vec<&'a mut [T]> {
    let count = chunks.chunks();
    let mut out = Vec::with_capacity(count);
    let mut rest = slice;
    for i in 0..count {
        let r = chunks.range(i);
        let elems = r.end.saturating_sub(r.start).saturating_mul(stride);
        let take = elems.min(rest.len());
        let (head, tail) = rest.split_at_mut(take);
        out.push(head);
        rest = tail;
    }
    out
}

/// One-shot atomic claim slot holding a disjoint mutable slice so even an
/// arbitrary [`Executor`] implementation can never obtain aliased `&mut [T]`.
/// Cache-line aligned to prevent false sharing between adjacent chunk claims.
#[cfg_attr(
    any(not(target_arch = "wasm32"), target_feature = "atomics"),
    repr(align(64))
)]
struct ClaimSlot<'a, T> {
    claimed: AtomicBool,
    slice: UnsafeCell<Option<&'a mut [T]>>,
}

#[allow(unsafe_code)]
// SAFETY: Each slot holds an exclusive `&'a mut [T]` (`T: Send`) and hands it
// out at most once via an atomic `swap(true, AcqRel)` before reading the cell.
unsafe impl<T: Send> Sync for ClaimSlot<'_, T> {}

impl<'a, T> ClaimSlot<'a, T> {
    fn new(slice: &'a mut [T]) -> Self {
        Self {
            claimed: AtomicBool::new(false),
            slice: UnsafeCell::new(Some(slice)),
        }
    }

    #[allow(unsafe_code)]
    fn take_once(&self) -> Option<&'a mut [T]> {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return None;
        }
        // SAFETY: We won the exclusive atomic claim for this slot; no other
        // thread will ever read or write `self.slice`.
        unsafe { (*self.slice.get()).take() }
    }
}

/// Executes `job(chunk_idx, range, out_chunk)` over every chunk of `chunks`,
/// handing each chunk its own disjoint mutable slice of `stride` elements per
/// logical index.
///
/// Fast-paths inline with zero heap allocation when `exec.threads() <= 1` or
/// `chunks.chunks() <= 1`.
pub fn parallel_for_chunks_mut<T, F>(
    exec: &dyn Executor,
    slice: &mut [T],
    chunks: &Chunks,
    stride: usize,
    work_units: usize,
    job: F,
) where
    T: Send,
    F: Fn(usize, Range<usize>, &mut [T]) + Sync,
{
    let count = chunks.chunks();
    if count == 0 {
        return;
    }
    if exec.threads() <= 1 || count == 1 {
        for idx in 0..count {
            let r = chunks.range(idx);
            let lo = r.start.saturating_mul(stride).min(slice.len());
            let hi = r.end.saturating_mul(stride).min(slice.len());
            job(idx, r, &mut slice[lo..hi]);
        }
        return;
    }
    let slots: Vec<ClaimSlot<'_, T>> = split_disjoint_strided_mut(slice, chunks, stride)
        .into_iter()
        .map(ClaimSlot::new)
        .collect();
    exec.run_work(count, work_units, &|idx| {
        if let Some(slot) = slots.get(idx) {
            if let Some(chunk_slice) = slot.take_once() {
                job(idx, chunks.range(idx), chunk_slice);
            }
        }
    });
}

/// Like [`parallel_for_chunks_mut`], handing each chunk disjoint mutable slices
/// from two equal-stride output buffers simultaneously.
#[allow(clippy::too_many_arguments)]
pub fn parallel_for_chunks_pair_mut<T, U, F>(
    exec: &dyn Executor,
    slice_a: &mut [T],
    slice_b: &mut [U],
    chunks: &Chunks,
    stride: usize,
    work_units: usize,
    job: F,
) where
    T: Send,
    U: Send,
    F: Fn(usize, Range<usize>, &mut [T], &mut [U]) + Sync,
{
    let count = chunks.chunks();
    if count == 0 {
        return;
    }
    if exec.threads() <= 1 || count == 1 {
        for idx in 0..count {
            let r = chunks.range(idx);
            let lo_a = r.start.saturating_mul(stride).min(slice_a.len());
            let hi_a = r.end.saturating_mul(stride).min(slice_a.len());
            let lo_b = r.start.saturating_mul(stride).min(slice_b.len());
            let hi_b = r.end.saturating_mul(stride).min(slice_b.len());
            job(idx, r, &mut slice_a[lo_a..hi_a], &mut slice_b[lo_b..hi_b]);
        }
        return;
    }
    #[cfg(any(not(target_arch = "wasm32"), target_feature = "atomics"))]
    if count <= 8 {
        let mut slots_a: [Option<ClaimSlot<'_, T>>; 8] = core::array::from_fn(|_| None);
        let mut slots_b: [Option<ClaimSlot<'_, U>>; 8] = core::array::from_fn(|_| None);
        let mut rem_a = slice_a;
        let mut rem_b = slice_b;
        let mut cursor = 0usize;
        for idx in 0..count {
            let r = chunks.range(idx);
            let lo = r.start.saturating_mul(stride);
            let hi = r.end.saturating_mul(stride);
            let skip = lo.saturating_sub(cursor);
            let take = hi.saturating_sub(lo);
            let skip_a = skip.min(rem_a.len());
            let (_, after_a) = rem_a.split_at_mut(skip_a);
            let take_a = take.min(after_a.len());
            let (head_a, tail_a) = after_a.split_at_mut(take_a);
            slots_a[idx] = Some(ClaimSlot::new(head_a));
            rem_a = tail_a;
            let skip_b = skip.min(rem_b.len());
            let (_, after_b) = rem_b.split_at_mut(skip_b);
            let take_b = take.min(after_b.len());
            let (head_b, tail_b) = after_b.split_at_mut(take_b);
            slots_b[idx] = Some(ClaimSlot::new(head_b));
            rem_b = tail_b;
            cursor = hi;
        }
        exec.run_work(count, work_units, &|idx| {
            if let (Some(Some(sa)), Some(Some(sb))) = (slots_a.get(idx), slots_b.get(idx)) {
                if let (Some(a), Some(b)) = (sa.take_once(), sb.take_once()) {
                    job(idx, chunks.range(idx), a, b);
                }
            }
        });
        return;
    }
    let slots_a: Vec<ClaimSlot<'_, T>> = split_disjoint_strided_mut(slice_a, chunks, stride)
        .into_iter()
        .map(ClaimSlot::new)
        .collect();
    let slots_b: Vec<ClaimSlot<'_, U>> = split_disjoint_strided_mut(slice_b, chunks, stride)
        .into_iter()
        .map(ClaimSlot::new)
        .collect();
    exec.run_work(count, work_units, &|idx| {
        if let (Some(sa), Some(sb)) = (slots_a.get(idx), slots_b.get(idx)) {
            if let (Some(a), Some(b)) = (sa.take_once(), sb.take_once()) {
                job(idx, chunks.range(idx), a, b);
            }
        }
    });
}

#[cfg(feature = "std")]
mod pool;

#[cfg(feature = "std")]
pub use pool::{ThreadPool, DEFAULT_MIN_PARALLEL_WORK};

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::sync::atomic::{AtomicUsize, Ordering};

    /// Required acceptance test (`chunks_partition_is_independent_of_thread_count`):
    /// verifies exact hand-computed chunk boundaries for `len=64 / 16` and
    /// `len=10 / 3`, plus empty, clamped, `for_len`, and out-of-range cases.
    #[test]
    fn chunks_partition_is_independent_of_thread_count() {
        let c64 = Chunks::new(64, 16);
        assert_eq!(c64.len(), 64);
        assert_eq!(c64.chunks(), 16);
        assert!(!c64.is_empty());
        let expected_64: Vec<Range<usize>> = (0..16).map(|i| (i * 4)..((i + 1) * 4)).collect();
        let actual_64: Vec<Range<usize>> = (0..c64.chunks()).map(|i| c64.range(i)).collect();
        assert_eq!(actual_64, expected_64);
        assert_eq!(c64.range(16), 64..64);

        let c10 = Chunks::new(10, 3);
        assert_eq!(c10.chunks(), 3);
        assert_eq!(c10.range(0), 0..4);
        assert_eq!(c10.range(1), 4..7);
        assert_eq!(c10.range(2), 7..10);
        assert_eq!(c10.range(3), 10..10);

        let c_for = Chunks::for_len(64, 4);
        assert_eq!(c_for, c64);
        assert_eq!(Chunks::for_len(10, 4).chunks(), 3);

        let empty = Chunks::new(0, 8);
        assert!(empty.is_empty());
        assert_eq!(empty.chunks(), 0);
        assert_eq!(empty.range(0), 0..0);
        assert_eq!(Chunks::for_len(0, 4), empty);

        let clamped = Chunks::new(3, 16);
        assert_eq!(clamped.chunks(), 3);
        assert_eq!(clamped.range(0), 0..1);
        assert_eq!(clamped.range(2), 2..3);
    }

    /// Required acceptance test (`parallel_for_chunks_bit_identical_across_thread_counts`):
    /// runs a 32³ 7-point damped-Jacobi sweep under `Serial` and `ThreadPool`s of
    /// 1, 2, 3, and 8 threads and verifies 0 differing `f64::to_bits`.
    #[test]
    fn parallel_for_chunks_bit_identical_across_thread_counts() {
        let n = 32usize;
        let s2 = n * n;
        let total = n * n * n;
        let x: Vec<f64> = (0..total)
            .map(|c| ((c.wrapping_mul(2654435761) & 0xffff) as f64) * 1e-4 - 3.2)
            .collect();
        let b: Vec<f64> = (0..total)
            .map(|c| ((c.wrapping_mul(1597334677) & 0xffff) as f64) * 1e-4 - 1.5)
            .collect();
        let omega = 0.85_f64;

        let run_jacobi = |exec: &dyn Executor| -> Vec<u64> {
            let mut out = vec![0.0; total];
            let chunks = Chunks::for_len(n, 4);
            parallel_for_chunks_mut(exec, &mut out, &chunks, s2, total, |_, kr, dst| {
                let base = kr.start * s2;
                for k in kr {
                    for j in 0..n {
                        for i in 0..n {
                            let c = i + n * (j + n * k);
                            let mut ax = 6.0 * x[c];
                            if i > 0 {
                                ax -= x[c - 1];
                            }
                            if i + 1 < n {
                                ax -= x[c + 1];
                            }
                            if j > 0 {
                                ax -= x[c - n];
                            }
                            if j + 1 < n {
                                ax -= x[c + n];
                            }
                            if k > 0 {
                                ax -= x[c - s2];
                            }
                            if k + 1 < n {
                                ax -= x[c + s2];
                            }
                            dst[c - base] = x[c] + omega * (b[c] - ax) / 6.0;
                        }
                    }
                }
            });
            out.into_iter().map(f64::to_bits).collect()
        };

        let baseline = run_jacobi(&Serial);
        assert_eq!(Serial.threads(), 1);
        for threads in [1usize, 2, 3, 8] {
            let pool = ThreadPool::with_min_work(threads, 0);
            assert_eq!(pool.threads(), threads);
            let bits = run_jacobi(&pool);
            let diffs = baseline.iter().zip(&bits).filter(|(a, b)| a != b).count();
            assert_eq!(
                diffs, 0,
                "expected 0 differing bits for {threads} threads, got {diffs}"
            );
        }

        // Also exercise `split_disjoint_mut`, `split_disjoint_strided_mut`, and `parallel_for_chunks_pair_mut`.
        let mut raw = vec![0usize; 10];
        let chunks = Chunks::new(10, 3);
        let parts = split_disjoint_mut(&mut raw, &chunks);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].len(), 4);
        assert_eq!(parts[1].len(), 3);
        assert_eq!(parts[2].len(), 3);

        let mut strided = vec![0usize; 10 * 4];
        let sparts = split_disjoint_strided_mut(&mut strided, &chunks, 4);
        assert_eq!(sparts.len(), 3);
        assert_eq!(sparts[0].len(), 16);
        assert_eq!(sparts[1].len(), 12);
        assert_eq!(sparts[2].len(), 12);

        let mut pair_a = vec![0.0_f64; total];
        let mut pair_b = vec![0.0_f64; total];
        let pool4 = ThreadPool::with_min_work(4, 0);
        let zchunks = Chunks::for_len(n, 4);
        parallel_for_chunks_pair_mut(
            &pool4,
            &mut pair_a,
            &mut pair_b,
            &zchunks,
            s2,
            total,
            |_, kr, a_dst, b_dst| {
                let base = kr.start * s2;
                for idx in 0..a_dst.len() {
                    a_dst[idx] = x[base + idx] * 2.0;
                    b_dst[idx] = b[base + idx] + 1.0;
                }
            },
        );
        for c in 0..total {
            assert_eq!(pair_a[c].to_bits(), (x[c] * 2.0).to_bits());
            assert_eq!(pair_b[c].to_bits(), (b[c] + 1.0).to_bits());
        }
    }

    /// Required acceptance test (`pool_survives_more_chunks_than_threads`):
    /// dispatches 64 chunks across 2 and 3 threads, verifying each chunk executes
    /// exactly once and `min_work` inline fallback + `Drop` work cleanly.
    #[test]
    fn pool_survives_more_chunks_than_threads() {
        for threads in [2usize, 3] {
            let pool = ThreadPool::with_min_work(threads, 128);
            assert_eq!(pool.min_work(), 128);
            let counts: Vec<AtomicUsize> = (0..64).map(|_| AtomicUsize::new(0)).collect();
            pool.run(64, &|idx| {
                counts[idx].fetch_add(1, Ordering::Relaxed);
            });
            for (idx, c) in counts.iter().enumerate() {
                assert_eq!(
                    c.load(Ordering::Relaxed),
                    1,
                    "chunk {idx} ran wrong count on {threads} threads"
                );
            }

            // Below min_work executes inline and still hits every chunk once.
            let small: Vec<AtomicUsize> = (0..8).map(|_| AtomicUsize::new(0)).collect();
            pool.run_work(8, 32, &|idx| {
                small[idx].fetch_add(1, Ordering::Relaxed);
            });
            for (idx, c) in small.iter().enumerate() {
                assert_eq!(c.load(Ordering::Relaxed), 1, "small chunk {idx} missed");
            }
        }
    }
}
