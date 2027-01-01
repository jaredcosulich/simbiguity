//! Thread-pool management for the fluids WASM bridge.

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
use std::cell::RefCell;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use std::sync::Arc;
#[cfg(target_os = "wasi")]
use std::sync::Mutex;

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::{Executor, ThreadPool};

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use super::with_slots_mut;
use super::Session;

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
thread_local! {
    static POOL: RefCell<Option<Arc<ThreadPool>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "wasi")]
static POOL: Mutex<Option<Arc<ThreadPool>>> = Mutex::new(None);

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
fn attach_pool(session: &mut Session, pool: Option<&Arc<ThreadPool>>) {
    let fluid = match session {
        Session::Room(r) => &mut r.fluid,
        Session::Tank(t) => &mut t.fluid,
        Session::Pool(_) | Session::Surface(_) => return,
    };
    if let Some(p) = pool {
        let exec: Arc<dyn Executor> = Arc::clone(p) as Arc<dyn Executor>;
        fluid.set_executor(exec);
    } else {
        fluid.clear_executor();
    }
}

/// Attaches the currently configured thread pool (if any) to a newly created session.
#[allow(unused_variables)]
pub(super) fn attach_current_pool(session: &mut Session) {
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
    POOL.with(|pool| {
        let borrowed = pool.borrow();
        if let Some(p) = borrowed.as_ref() {
            attach_pool(session, Some(p));
        }
    });
    #[cfg(target_os = "wasi")]
    {
        let guard = match POOL.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(p) = guard.as_ref() {
            attach_pool(session, Some(p));
        }
    }
}

/// Configures the thread pool for all active and future sessions, returning
/// the actual thread count (`1` on non-threads WASM targets).
pub(super) fn set_pool_threads(n: u32) -> u32 {
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    {
        let clamped = n.clamp(1, 16) as usize;
        let next = if clamped <= 1 {
            None
        } else {
            Some(Arc::new(ThreadPool::new(clamped)))
        };
        let actual = next.as_ref().map_or(1, |p| p.threads() as u32);
        with_slots_mut(|slots| {
            for slot in slots.iter_mut().flatten() {
                attach_pool(&mut slot.session, next.as_ref());
            }
        });
        #[cfg(not(target_os = "wasi"))]
        POOL.with(|pool| {
            *pool.borrow_mut() = next;
        });
        #[cfg(target_os = "wasi")]
        {
            let mut guard = match POOL.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard = next;
        }
        actual
    }
    #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
    {
        let _ = n;
        1
    }
}

/// Returns the currently active solver thread count (`1` when serial or on
/// non-threads targets).
pub(super) fn active_pool_threads() -> u32 {
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "wasi")))]
    {
        POOL.with(|pool| pool.borrow().as_ref().map_or(1, |p| p.threads() as u32))
    }
    #[cfg(target_os = "wasi")]
    {
        let guard = match POOL.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.as_ref().map_or(1, |p| p.threads() as u32)
    }
    #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
    {
        1
    }
}
