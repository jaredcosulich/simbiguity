//! Thread-pool management for the waves ocean WASM bridge.

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
use std::cell::RefCell;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use std::sync::Arc;
#[cfg(target_os = "wasi")]
use std::sync::Mutex;

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::{Executor, ThreadPool};

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use crate::ocean_bridge::with_ocean_slots_mut;
use crate::ocean_scene::OceanWorld;

/// Maximum worker threads useful for the 4 independent wave cascades.
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
const MAX_OCEAN_THREADS: u32 = 4;

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
thread_local! {
    static POOL: RefCell<Option<Arc<ThreadPool>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "wasi")]
static POOL: Mutex<Option<Arc<ThreadPool>>> = Mutex::new(None);

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
fn with_pool<R>(f: impl FnOnce(&Option<Arc<ThreadPool>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        POOL.with(|pool| f(&pool.borrow()))
    }
    #[cfg(target_os = "wasi")]
    {
        let guard = match POOL.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&guard)
    }
}

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
fn with_pool_mut<R>(f: impl FnOnce(&mut Option<Arc<ThreadPool>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        POOL.with(|pool| f(&mut pool.borrow_mut()))
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match POOL.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }
}

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
fn attach_pool(world: &mut OceanWorld, pool: Option<&Arc<ThreadPool>>) {
    if let Some(p) = pool {
        let exec: Arc<dyn Executor> = Arc::clone(p) as Arc<dyn Executor>;
        world.set_executor(exec);
    } else {
        world.clear_executor();
    }
}

/// Attaches the currently configured thread pool (if any) to a newly created
/// [`OceanWorld`].
#[allow(unused_variables)]
pub(crate) fn attach_current_pool(world: &mut OceanWorld) {
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    with_pool(|pool| {
        if let Some(p) = pool.as_ref() {
            attach_pool(world, Some(p));
        }
    });
}

/// Configures the thread pool for all active and future ocean worlds,
/// returning the actual thread count (`1` on non-threads WASM targets).
pub(crate) fn set_pool_threads(n: u32) -> u32 {
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    {
        // Four independent cascades cap useful parallelism at 4 workers; spawning
        // extra idle threads would only contend with spin-wait barriers.
        let clamped = n.clamp(1, MAX_OCEAN_THREADS) as usize;
        let next = if clamped <= 1 {
            None
        } else {
            Some(Arc::new(ThreadPool::new(clamped)))
        };
        let actual = next.as_ref().map_or(1, |p| p.threads() as u32);
        with_ocean_slots_mut(|slots| {
            for world in slots.iter_mut().flatten() {
                attach_pool(world, next.as_ref());
            }
        });
        with_pool_mut(|pool| *pool = next);
        actual
    }
    #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
    {
        let _ = n;
        1
    }
}

/// Returns the currently active ocean solver thread count (`1` when serial or
/// on non-threads targets).
pub(crate) fn active_pool_threads() -> u32 {
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    {
        with_pool(|pool| pool.as_ref().map_or(1, |p| p.threads() as u32))
    }
    #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
    {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `set_pool_threads` clamps counts to `1..=4`, reports the active
    /// count via `active_pool_threads`, and attaches the active pool to newly
    /// created `OceanWorld` instances.
    #[test]
    fn pool_threads_clamp_and_attach_to_ocean_world() {
        assert_eq!(set_pool_threads(0), 1);
        assert_eq!(active_pool_threads(), 1);

        assert_eq!(set_pool_threads(2), 2);
        assert_eq!(active_pool_threads(), 2);

        let mut world = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).expect("world");
        assert_eq!(world.threads(), 1);
        attach_current_pool(&mut world);
        assert_eq!(world.threads(), 2);

        assert_eq!(set_pool_threads(8), 4);
        assert_eq!(active_pool_threads(), 4);
        attach_current_pool(&mut world);
        assert_eq!(world.threads(), 4);

        // Reset thread-local pool to serial so sibling tests stay unaffected.
        assert_eq!(set_pool_threads(1), 1);
        assert_eq!(active_pool_threads(), 1);
    }
}
