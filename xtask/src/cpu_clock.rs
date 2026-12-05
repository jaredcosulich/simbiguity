//! A stopwatch that counts only the CPU time the current thread spends
//! working.
//!
//! A wall clock (`std::time::Instant`) measures how long you waited, which
//! includes every moment the operating system parked the thread so another
//! process could run. On a quiet machine that is the same thing as the cost
//! of the work; on a machine also running the whole test suite it can be
//! three times larger, and a performance budget then fails for reasons that
//! have nothing to do with the code under test. The thread's CPU clock only
//! advances while the thread is actually on a core, so it measures the work
//! itself, the thing the budgets in `site/bench-budget.txt` are about.
//!
//! On Unix this reads `CLOCK_THREAD_CPUTIME_ID` through `clock_gettime`, which
//! the C library already provides (no extra dependency). Elsewhere it falls
//! back to the wall clock.

/// A started stopwatch; read it with [`CpuStopwatch::elapsed_us`].
pub struct CpuStopwatch {
    start: Clock,
}

impl CpuStopwatch {
    /// Starts timing now.
    pub fn start() -> CpuStopwatch {
        CpuStopwatch { start: now() }
    }

    /// Microseconds of this thread's CPU time since [`CpuStopwatch::start`].
    pub fn elapsed_us(&self) -> f64 {
        since(&self.start)
    }
}

/// Asks the scheduler to run this thread on the machine's fastest cores.
///
/// Apple Silicon has performance cores and slower efficiency cores. When the
/// machine is busy, an ordinary thread can be moved onto an efficiency core,
/// and the same work then takes longer even on the CPU clock. Marking the
/// thread "user interactive" (the class macOS uses for the app in front of
/// you) keeps it on performance cores, which is the hardware the budgets
/// describe. Elsewhere this does nothing.
pub fn prefer_performance_cores() {
    #[cfg(target_os = "macos")]
    {
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        extern "C" {
            fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
        }
        // SAFETY: plain call on the current thread; a nonzero return only
        // means the hint was not applied, which is harmless.
        let _ = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    }
}

#[cfg(unix)]
type Clock = u128;

#[cfg(unix)]
mod sys {
    #[repr(C)]
    pub struct Timespec {
        pub tv_sec: i64,
        pub tv_nsec: i64,
    }

    #[cfg(target_os = "macos")]
    pub const CLOCK_THREAD_CPUTIME_ID: i32 = 16;
    #[cfg(not(target_os = "macos"))]
    pub const CLOCK_THREAD_CPUTIME_ID: i32 = 3;

    extern "C" {
        pub fn clock_gettime(clock_id: i32, tp: *mut Timespec) -> i32;
    }
}

/// Nanoseconds of thread CPU time, or 0 if the clock cannot be read (the
/// stopwatch then reports 0 rather than inventing a number).
#[cfg(unix)]
fn now() -> Clock {
    let mut ts = sys::Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid, writable timespec for the duration of the call.
    let rc = unsafe { sys::clock_gettime(sys::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    if rc != 0 {
        return 0;
    }
    (ts.tv_sec as u128) * 1_000_000_000 + ts.tv_nsec as u128
}

#[cfg(unix)]
fn since(start: &Clock) -> f64 {
    now().saturating_sub(*start) as f64 / 1_000.0
}

#[cfg(not(unix))]
type Clock = std::time::Instant;

#[cfg(not(unix))]
fn now() -> Clock {
    std::time::Instant::now()
}

#[cfg(not(unix))]
fn since(start: &Clock) -> f64 {
    start.elapsed().as_micros() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Sleeping is waiting, not working: a thread that sleeps for 60 ms has
    /// been away from the CPU the whole time. The wall clock counts all 60 ms;
    /// the CPU stopwatch counts almost none of it. This is exactly the
    /// difference that keeps a busy machine from failing a benchmark: time
    /// spent parked while other processes run is not charged to the code.
    #[cfg(unix)]
    #[test]
    fn sleeping_costs_no_cpu_time() {
        let wall = Instant::now();
        let cpu = CpuStopwatch::start();
        std::thread::sleep(Duration::from_millis(60));
        assert!(wall.elapsed() >= Duration::from_millis(60));
        assert!(
            cpu.elapsed_us() < 10_000.0,
            "sleeping charged {} us of CPU time",
            cpu.elapsed_us()
        );
    }

    /// Real work does register: spinning on arithmetic for 30 ms of wall time
    /// on an otherwise idle thread charges a clearly nonzero amount of CPU
    /// time, so the stopwatch is not simply stuck at zero.
    #[test]
    fn busy_work_costs_cpu_time() {
        let cpu = CpuStopwatch::start();
        let wall = Instant::now();
        let mut x = 0u64;
        while wall.elapsed() < Duration::from_millis(30) {
            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
        }
        std::hint::black_box(x);
        assert!(
            cpu.elapsed_us() > 1_000.0,
            "30 ms of spinning charged only {} us",
            cpu.elapsed_us()
        );
    }
}
