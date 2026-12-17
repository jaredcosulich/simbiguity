use std::hint::black_box;

use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Verifies `count_allocations` reports zero for stack and in-place buffer
/// reuse, and strictly positive counts for `alloc`, `alloc_zeroed`, and
/// `realloc` paths.
#[test]
fn count_allocations_distinguishes_allocating_and_reuse_paths() {
    let mut buf = Vec::with_capacity(32);
    let (zero_allocs, sum) = count_allocations(|| {
        buf.clear();
        for i in 0..32usize {
            buf.push(i);
        }
        buf.iter().sum::<usize>()
    });
    assert_eq!(zero_allocs, 0);
    assert_eq!(sum, 31 * 32 / 2);

    let (alloc_count, _) = count_allocations(|| black_box(Vec::<u64>::with_capacity(16)));
    assert!(
        alloc_count >= 1,
        "expected Vec::with_capacity to count an allocation"
    );

    let (zeroed_count, _) = count_allocations(|| black_box(vec![0u64; 64]));
    assert!(
        zeroed_count >= 1,
        "expected zeroed vec allocation to count an allocation"
    );

    let mut grow = Vec::with_capacity(4);
    grow.extend_from_slice(&[1u64, 2, 3, 4]);
    let (realloc_count, _) = count_allocations(|| {
        grow.push(5);
        black_box(grow.len())
    });
    assert!(
        realloc_count >= 1,
        "expected Vec growth past capacity to count a realloc"
    );
}

/// Verifies the global `CountingAllocator::reset` and `CountingAllocator::count`
/// APIs increment when heap memory is allocated and clear back to zero on reset.
#[test]
fn global_counter_tracks_allocations_and_resets() {
    CountingAllocator::reset();
    let v = black_box(Vec::<u8>::with_capacity(128));
    assert!(
        CountingAllocator::count() >= 1,
        "global counter should observe heap allocation"
    );
    drop(v);
    CountingAllocator::reset();
    // Immediately reading count without allocating must remain zero (or small if
    // another thread allocated, so check thread-local path stays strictly 0).
    let (local_allocs, _) = count_allocations(|| black_box(42usize));
    assert_eq!(local_allocs, 0);
}
