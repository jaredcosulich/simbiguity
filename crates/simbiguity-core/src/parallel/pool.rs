//! Persistent `std::thread` worker pool implementing [`super::Executor`].

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::vec::Vec;

use super::Executor;

/// Default minimum work units (cells) required before waking worker threads.
///
/// Keeps small grids such as the standard `24 × 40 × 24` (`23 040` cells)
/// candle room inline to avoid barrier overhead while parallelising `32³`
/// (`32 768`), `48 × 64 × 48` (`147 456`), and `64³` (`262 144`) grids.
pub const DEFAULT_MIN_PARALLEL_WORK: usize = 28_000;

/// Brief spin count before a worker parks on the condition variable between
/// consecutive sweeps of the same fluid step (keeps barrier latency < 1 µs
/// during active stepping while using 0% CPU when idle between frames).
const WORKER_SPIN_ITERS: usize = 20_000;

fn lock_unpoison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn wait_unpoison<'a, T>(cv: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    match cv.wait(guard) {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[repr(align(64))]
struct CachePadded<T>(T);

struct Shared {
    dispatch: CachePadded<(AtomicU64, AtomicBool, AtomicUsize, AtomicUsize)>,
    next_chunk: CachePadded<AtomicUsize>,
    remaining_workers: CachePadded<AtomicUsize>,
    parked_workers: CachePadded<AtomicUsize>,
    sleep_lock: Mutex<()>,
    work_cv: Condvar,
}

impl Shared {
    #[inline(always)]
    fn generation(&self) -> &AtomicU64 {
        &self.dispatch.0 .0
    }
    #[inline(always)]
    fn shutdown(&self) -> &AtomicBool {
        &self.dispatch.0 .1
    }
    #[inline(always)]
    fn chunks(&self) -> &AtomicUsize {
        &self.dispatch.0 .2
    }
    #[inline(always)]
    fn job_data(&self) -> &AtomicUsize {
        &self.dispatch.0 .3
    }
}

/// Persistent `std::thread` worker pool implementing [`Executor`].
///
/// Uses a lock-free atomic generation + chunk counter with brief spin-then-
/// park workers for sub-microsecond barrier dispatch across heterogeneous
/// performance/efficiency cores, runs tiny grids inline below
/// [`Self::min_work`], and joins all workers cleanly on [`Drop`].
pub struct ThreadPool {
    shared: Arc<Shared>,
    run_lock: Mutex<()>,
    workers: Vec<JoinHandle<()>>,
    threads: usize,
    min_work: usize,
}

impl core::fmt::Debug for ThreadPool {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ThreadPool")
            .field("threads", &self.threads)
            .field("min_work", &self.min_work)
            .finish()
    }
}

#[allow(unsafe_code)]
fn invoke_erased_job(data: usize, chunk_idx: usize) {
    // SAFETY: `data` is the address of a stack-pinned `&(dyn Fn(usize) + Sync)`
    // created in `ThreadPool::run_inner`, which waits for `remaining_workers`
    // to reach 0 (even on unwind via `RunGuard`) before returning.
    let job_ref: &&(dyn Fn(usize) + Sync) = unsafe { &*(data as *const &(dyn Fn(usize) + Sync)) };
    (*job_ref)(chunk_idx);
}

struct WorkerDoneGuard<'a> {
    shared: &'a Shared,
}

impl Drop for WorkerDoneGuard<'_> {
    fn drop(&mut self) {
        self.shared
            .remaining_workers
            .0
            .fetch_sub(1, Ordering::AcqRel);
    }
}

struct RunGuard<'a> {
    shared: &'a Shared,
    chunks: usize,
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        // Cancel any unclaimed chunks if the calling thread panicked.
        self.shared
            .next_chunk
            .0
            .store(self.chunks, Ordering::Release);
        let mut spins = 0usize;
        while self.shared.remaining_workers.0.load(Ordering::Acquire) > 0 {
            if spins < 4096 {
                core::hint::spin_loop();
                spins += 1;
            } else {
                thread::yield_now();
            }
        }
        self.shared.job_data().store(0, Ordering::Release);
    }
}

fn worker_loop(shared: Arc<Shared>) {
    let mut seen_gen = 0u64;
    loop {
        let mut cur_gen = shared.generation().load(Ordering::Acquire);
        if cur_gen == seen_gen {
            let mut spins = 0usize;
            while cur_gen == seen_gen {
                if shared.shutdown().load(Ordering::Acquire) {
                    return;
                }
                if spins < WORKER_SPIN_ITERS {
                    core::hint::spin_loop();
                    spins += 1;
                } else {
                    let mut g = lock_unpoison(&shared.sleep_lock);
                    shared.parked_workers.0.fetch_add(1, Ordering::SeqCst);
                    while shared.generation().load(Ordering::SeqCst) == seen_gen
                        && !shared.shutdown().load(Ordering::SeqCst)
                    {
                        g = wait_unpoison(&shared.work_cv, g);
                    }
                    shared.parked_workers.0.fetch_sub(1, Ordering::SeqCst);
                    drop(g);
                    if shared.shutdown().load(Ordering::Acquire) {
                        return;
                    }
                    spins = 0;
                }
                cur_gen = shared.generation().load(Ordering::Acquire);
            }
        }
        seen_gen = cur_gen;
        let chunks = shared.chunks().load(Ordering::Acquire);
        let job_data = shared.job_data().load(Ordering::Acquire);
        let _done = WorkerDoneGuard { shared: &shared };
        if job_data != 0 {
            loop {
                let idx = shared.next_chunk.0.fetch_add(1, Ordering::Relaxed);
                if idx >= chunks {
                    break;
                }
                invoke_erased_job(job_data, idx);
            }
        }
    }
}

impl ThreadPool {
    /// Creates a pool with up to `threads` participating threads (including
    /// the caller), using [`DEFAULT_MIN_PARALLEL_WORK`] as the inline
    /// threshold.
    pub fn new(threads: usize) -> Self {
        Self::with_min_work(threads, DEFAULT_MIN_PARALLEL_WORK)
    }

    /// Creates a pool with up to `threads` participating threads and an
    /// explicit `min_work` threshold below which [`Executor::run_work`]
    /// executes inline without waking workers.
    pub fn with_min_work(threads: usize, min_work: usize) -> Self {
        let target = threads.max(1);
        let want_workers = target.saturating_sub(1);
        let shared = Arc::new(Shared {
            dispatch: CachePadded((
                AtomicU64::new(0),
                AtomicBool::new(false),
                AtomicUsize::new(0),
                AtomicUsize::new(0),
            )),
            next_chunk: CachePadded(AtomicUsize::new(0)),
            remaining_workers: CachePadded(AtomicUsize::new(0)),
            parked_workers: CachePadded(AtomicUsize::new(0)),
            sleep_lock: Mutex::new(()),
            work_cv: Condvar::new(),
        });
        let mut workers = Vec::with_capacity(want_workers);
        for _ in 0..want_workers {
            let s = Arc::clone(&shared);
            match thread::Builder::new().spawn(move || worker_loop(s)) {
                Ok(handle) => workers.push(handle),
                Err(_) => break,
            }
        }
        let spawned = workers.len();
        Self {
            shared,
            run_lock: Mutex::new(()),
            workers,
            threads: 1 + spawned,
            min_work,
        }
    }

    /// Minimum work units before worker threads are woken.
    pub fn min_work(&self) -> usize {
        self.min_work
    }

    fn run_inline(chunks: usize, job: &(dyn Fn(usize) + Sync)) {
        for idx in 0..chunks {
            job(idx);
        }
    }

    fn run_inner(&self, chunks: usize, job: &(dyn Fn(usize) + Sync)) {
        if chunks == 0 {
            return;
        }
        let worker_count = self.workers.len();
        if worker_count == 0 || chunks <= 1 {
            Self::run_inline(chunks, job);
            return;
        }
        let _serial_run = lock_unpoison(&self.run_lock);
        let job_slot: &(dyn Fn(usize) + Sync) = job;
        let job_data = (&raw const job_slot) as usize;
        self.shared.chunks().store(chunks, Ordering::Relaxed);
        self.shared.job_data().store(job_data, Ordering::Relaxed);
        self.shared.next_chunk.0.store(0, Ordering::Relaxed);
        self.shared
            .remaining_workers
            .0
            .store(worker_count, Ordering::Relaxed);
        self.shared.generation().fetch_add(1, Ordering::SeqCst);
        if self.shared.parked_workers.0.load(Ordering::SeqCst) > 0 {
            let _g = lock_unpoison(&self.shared.sleep_lock);
            self.shared.work_cv.notify_all();
        }
        let _guard = RunGuard {
            shared: &self.shared,
            chunks,
        };
        loop {
            let idx = self.shared.next_chunk.0.fetch_add(1, Ordering::Relaxed);
            if idx >= chunks {
                break;
            }
            job_slot(idx);
        }
    }
}

impl Executor for ThreadPool {
    fn threads(&self) -> usize {
        self.threads
    }

    fn run(&self, chunks: usize, job: &(dyn Fn(usize) + Sync)) {
        self.run_inner(chunks, job);
    }

    fn run_work(&self, chunks: usize, work_units: usize, job: &(dyn Fn(usize) + Sync)) {
        if self.workers.is_empty() || chunks <= 1 || work_units < self.min_work {
            Self::run_inline(chunks, job);
        } else {
            self.run_inner(chunks, job);
        }
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        self.shared.shutdown().store(true, Ordering::SeqCst);
        {
            let _g = lock_unpoison(&self.shared.sleep_lock);
            self.shared.work_cv.notify_all();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}
