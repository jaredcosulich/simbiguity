//! Allocation-counting global allocator wrapper for zero-allocation step tests.

#[cfg(any(feature = "std", test))]
#[allow(unsafe_code)]
/// Tracking allocator and scoped allocation measurement helpers.
pub mod tracking {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// An allocator that counts heap allocations (`alloc`, `alloc_zeroed`, `realloc`).
    pub struct CountingAllocator;

    static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

    std::thread_local! {
        static THREAD_ALLOCS: Cell<usize> = const { Cell::new(0) };
    }

    #[inline]
    fn record_allocation() {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        let _ = THREAD_ALLOCS.try_with(|c| c.set(c.get().saturating_add(1)));
    }

    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record_allocation();
            System.alloc(layout)
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            System.dealloc(ptr, layout)
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record_allocation();
            System.alloc_zeroed(layout)
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            record_allocation();
            System.realloc(ptr, layout, new_size)
        }
    }

    impl CountingAllocator {
        /// Create a new [`CountingAllocator`].
        #[allow(clippy::new_without_default)]
        pub const fn new() -> Self {
            Self
        }

        /// Get total allocations recorded across all threads since the last reset.
        pub fn count() -> usize {
            ALLOCATIONS.load(Ordering::SeqCst)
        }

        /// Reset the global allocation counter to zero.
        pub fn reset() {
            ALLOCATIONS.store(0, Ordering::SeqCst);
        }
    }

    /// Runs `f` and returns `(allocations, result)` for the current thread.
    ///
    /// Requires [`CountingAllocator`] to be installed as the crate's
    /// `#[global_allocator]`. Because counting uses a zero-allocation
    /// thread-local counter, parallel tests in the same binary do not
    /// interfere with one another.
    pub fn count_allocations<F, R>(f: F) -> (usize, R)
    where
        F: FnOnce() -> R,
    {
        let before = THREAD_ALLOCS.with(Cell::get);
        let result = f();
        let after = THREAD_ALLOCS.with(Cell::get);
        (after.saturating_sub(before), result)
    }
}

#[cfg(any(feature = "std", test))]
pub use tracking::*;
