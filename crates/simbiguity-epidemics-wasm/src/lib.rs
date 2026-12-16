#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![deny(missing_docs)]
//! # simbiguity-epidemics-wasm
//!
//! Hand-written browser bridge for [`simbiguity_epidemics`]: plain `extern "C"`
//! exports over numbers driving contact-network village outbreaks, SIR/SEIR
//! ODE curves, stochastic Gillespie fade-out ensembles, hub vs random
//! vaccination comparisons, and distancing curve flattening.
//!
//! Every export is named `epidemics_<rest>` and paired with
//! `site/js/engines/epidemics.js` and `site/docs/browser-api.md`.

mod determinism;
pub mod scene;
mod setup;
pub mod status;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::string::String;
use std::vec::Vec;

use scene::{EpidemicScene, ENSEMBLE_RUNS, ENSEMBLE_STRIDE, HISTORY_STRIDE, READOUT_COUNT};
use simbiguity_epidemics::EpidemicsError;
use status::{fail, ERR_HANDLE, ERR_PARAM, OK};

/// Browser API version spoken by this bridge (`epidemics_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<EpidemicScene>>> = const { RefCell::new(Vec::new()) };
}

fn error_message(err: EpidemicsError) -> String {
    match err {
        EpidemicsError::InvalidParameter(name) => {
            let mut s = String::from("invalid epidemic parameter: ");
            s.push_str(name);
            s
        }
        EpidemicsError::InvalidTimeStep => {
            String::from("time step dt must be finite and non-negative")
        }
        EpidemicsError::EmptyPopulation => String::from("population must be non-empty"),
        EpidemicsError::InvalidPerson(_) => String::from("person id is out of bounds"),
        EpidemicsError::InvalidNetwork(reason) => {
            let mut s = String::from("invalid contact network: ");
            s.push_str(reason);
            s
        }
        EpidemicsError::PositionCountMismatch { .. } => String::from("position count mismatch"),
    }
}

fn insert(scene: EpidemicScene) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        slots.push(Some(scene));
        slots.len() as u32
    })
}

fn with_scene_raw(h: u32, default: usize, f: &mut dyn FnMut(&mut EpidemicScene) -> usize) -> usize {
    if h == 0 {
        fail(ERR_HANDLE, String::from("invalid epidemics handle 0"));
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(scene) => f(scene),
            None => {
                fail(
                    ERR_HANDLE,
                    String::from("unknown or freed epidemics handle"),
                );
                default
            }
        }
    })
}

fn with_scene_res(
    h: u32,
    f: &mut dyn FnMut(&mut EpidemicScene) -> Result<(), EpidemicsError>,
) -> i32 {
    with_scene_raw(h, ERR_HANDLE as isize as usize, &mut |scene| {
        let code = match f(scene) {
            Ok(()) => OK,
            Err(err) => fail(ERR_PARAM, error_message(err)),
        };
        code as isize as usize
    }) as isize as i32
}

/// Reports the browser API version spoken by this WASM bridge.
#[no_mangle]
pub extern "C" fn epidemics_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the most recent failed call.
#[no_mangle]
pub extern "C" fn epidemics_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the most recent error message.
#[no_mangle]
pub extern "C" fn epidemics_last_error_len() -> u32 {
    status::last_error_len()
}

/// Creates a new epidemic scene handle (`>= 1`), or returns `0` on error.
#[no_mangle]
pub extern "C" fn epidemics_new(
    scene_code: u32,
    network_code: u32,
    r0: f64,
    vax_cov: f64,
    strategy_code: u32,
    dist_scale: f64,
    iso_rate: f64,
    seed: u32,
) -> u32 {
    match EpidemicScene::new(
        scene_code,
        network_code,
        r0,
        vax_cov,
        strategy_code,
        dist_scale,
        iso_rate,
        seed,
    ) {
        Ok(scene) => insert(scene),
        Err(err) => {
            fail(ERR_PARAM, error_message(err));
            0
        }
    }
}

/// Releases a previously created epidemic scene handle.
#[no_mangle]
pub extern "C" fn epidemics_free(h: u32) -> i32 {
    if h == 0 {
        return fail(ERR_HANDLE, String::from("invalid epidemics handle 0"));
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(
                ERR_HANDLE,
                String::from("unknown or freed epidemics handle"),
            ),
        }
    })
}

/// Advances the epidemic scene by `steps` fixed steps of duration `dt` days.
#[no_mangle]
pub extern "C" fn epidemics_step(h: u32, dt: f64, steps: u32) -> i32 {
    with_scene_res(h, &mut |scene| scene.step(dt, steps))
}

/// Applies an interactive per-person action (`0 = vaccinate`, `1 = infect`, `2 = toggle isolate`).
#[no_mangle]
pub extern "C" fn epidemics_toggle_person(h: u32, person_id: u32, action: u32) -> i32 {
    with_scene_res(h, &mut |scene| scene.toggle_person(person_id, action))
}

/// Number of villagers in the contact network.
#[no_mangle]
pub extern "C" fn epidemics_node_count(h: u32) -> u32 {
    with_scene_raw(h, 0, &mut |scene| scene.node_count() as usize) as u32
}

/// Pointer to packed `[x, y, degree]` floats (`3 * node_count`).
#[no_mangle]
pub extern "C" fn epidemics_node_positions_ptr(h: u32) -> *const f32 {
    with_scene_raw(h, 0, &mut |scene| scene.node_positions_ptr() as usize) as *const f32
}

/// Number of undirected contact edges.
#[no_mangle]
pub extern "C" fn epidemics_edge_count(h: u32) -> u32 {
    with_scene_raw(h, 0, &mut |scene| scene.edge_count() as usize) as u32
}

/// Pointer to packed `[u, v]` edge index pairs (`2 * edge_count`).
#[no_mangle]
pub extern "C" fn epidemics_edges_ptr(h: u32) -> *const u32 {
    with_scene_raw(h, 0, &mut |scene| scene.edges_ptr() as usize) as *const u32
}

/// Pointer to encoded primary village statuses (`node_count` bytes).
#[no_mangle]
pub extern "C" fn epidemics_statuses_ptr(h: u32) -> *const u8 {
    with_scene_raw(h, 0, &mut |scene| scene.statuses_ptr() as usize) as *const u8
}

/// Pointer to encoded comparison village statuses (`node_count` bytes).
#[no_mangle]
pub extern "C" fn epidemics_cmp_statuses_ptr(h: u32) -> *const u8 {
    with_scene_raw(h, 0, &mut |scene| scene.cmp_statuses_ptr() as usize) as *const u8
}

/// Number of time-series samples currently stored in the history buffer.
#[no_mangle]
pub extern "C" fn epidemics_history_len(h: u32) -> u32 {
    with_scene_raw(h, 0, &mut |scene| scene.history_len() as usize) as u32
}

/// Number of `f32` values per history sample (`8`).
#[no_mangle]
pub extern "C" fn epidemics_history_stride() -> u32 {
    HISTORY_STRIDE as u32
}

/// Pointer to packed time-series history floats.
#[no_mangle]
pub extern "C" fn epidemics_history_ptr(h: u32) -> *const f32 {
    with_scene_raw(h, 0, &mut |scene| scene.history_ptr() as usize) as *const f32
}

/// Number of precomputed Gillespie trajectories in the stochastic ensemble.
#[no_mangle]
pub extern "C" fn epidemics_ensemble_runs() -> u32 {
    ENSEMBLE_RUNS as u32
}

/// Number of samples per Gillespie ensemble trajectory.
#[no_mangle]
pub extern "C" fn epidemics_ensemble_stride() -> u32 {
    ENSEMBLE_STRIDE as u32
}

/// Pointer to packed Gillespie ensemble floats (`runs * stride`).
#[no_mangle]
pub extern "C" fn epidemics_ensemble_ptr(h: u32) -> *const f32 {
    with_scene_raw(h, 0, &mut |scene| scene.ensemble_ptr() as usize) as *const f32
}

/// Number of `f64` summary readouts returned by [`epidemics_readouts_ptr`].
#[no_mangle]
pub extern "C" fn epidemics_readouts_len() -> u32 {
    READOUT_COUNT as u32
}

/// Pointer to cached summary readouts (`24` f64 values).
#[no_mangle]
pub extern "C" fn epidemics_readouts_ptr(h: u32) -> *const f64 {
    with_scene_raw(h, 0, &mut |scene| scene.readouts_ptr() as usize) as *const f64
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn epidemics_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn epidemics_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of epidemic scene `h`, or `0`
/// for an invalid or freed handle.
#[no_mangle]
pub extern "C" fn epidemics_fingerprint(h: u32) -> u64 {
    if h == 0 {
        return 0;
    }
    SLOTS.with(|slots| {
        let slots = slots.borrow();
        slots
            .get((h - 1) as usize)
            .and_then(Option::as_ref)
            .map_or(0, EpidemicScene::fingerprint)
    })
}
