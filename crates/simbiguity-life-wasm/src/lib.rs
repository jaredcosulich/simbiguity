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
//! # simbiguity-life-wasm
//!
//! Hand-written browser bridge for [`simbiguity_life`]: plain `extern "C"`
//! exports over numbers driving Lotka–Volterra predator–prey cycles, the
//! three-species Conservatory predator garden, and Mendelian Punnett-square
//! crosses (`simbiguity-plot`).
//!
//! Every export is named `life_<rest>` and paired with
//! `site/js/engines/life.js` and `site/docs/browser-api.md`.

mod charts;
mod cross;
pub mod daisyworld_readouts;
mod daisyworld_view;
mod determinism;
pub mod readouts;
mod spatial_view;
pub mod status;
pub mod view;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::string::String;
use std::vec::Vec;

use simbiguity_life::LifeError;
use status::{fail, ERR_HANDLE, ERR_PARAM, OK};
pub use view::{LifeView, SceneKind};

fn life_error_msg(err: LifeError) -> String {
    match err {
        LifeError::InvalidParameter(name) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(name);
            s
        }
        LifeError::InvalidTimeStep => String::from("time step dt must be finite and non-negative"),
        LifeError::EmptySample => {
            String::from("sample counts and expected weights must be non-empty")
        }
    }
}

/// Browser API version spoken by this bridge (`life_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<LifeView>>> = const { RefCell::new(Vec::new()) };
}

fn insert(view: LifeView) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        slots.push(Some(view));
        slots.len() as u32
    })
}

#[inline(never)]
fn with_view_raw(h: u32, default: usize, f: &mut dyn FnMut(&mut LifeView) -> usize) -> usize {
    if h == 0 {
        fail(ERR_HANDLE, String::from("invalid life handle 0"));
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                fail(ERR_HANDLE, String::from("unknown or freed life handle"));
                default
            }
        }
    })
}

fn with_view_i32(h: u32, f: &mut dyn FnMut(&mut LifeView) -> i32) -> i32 {
    with_view_raw(h, ERR_HANDLE as isize as usize, &mut |v| {
        f(v) as isize as usize
    }) as isize as i32
}

#[inline(never)]
fn with_view_res(h: u32, f: &mut dyn FnMut(&mut LifeView) -> Result<(), LifeError>) -> i32 {
    with_view_i32(h, &mut |v| match f(v) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, life_error_msg(e)),
    })
}

fn with_view_u32(h: u32, f: &mut dyn FnMut(&mut LifeView) -> u32) -> u32 {
    with_view_raw(h, 0, &mut |v| f(v) as usize) as u32
}

fn with_view_ptr_u8(h: u32, f: &mut dyn FnMut(&mut LifeView) -> *const u8) -> *const u8 {
    with_view_raw(h, 0, &mut |v| f(v) as usize) as *const u8
}

fn with_view_ptr_f32(h: u32, f: &mut dyn FnMut(&mut LifeView) -> *const f32) -> *const f32 {
    with_view_raw(h, 0, &mut |v| f(v) as usize) as *const f32
}

fn with_view_ptr_u32(h: u32, f: &mut dyn FnMut(&mut LifeView) -> *const u32) -> *const u32 {
    with_view_raw(h, 0, &mut |v| f(v) as usize) as *const u32
}

/// Reports the browser API version spoken by this WASM bridge.
#[no_mangle]
pub extern "C" fn life_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 bytes of the last error message.
#[no_mangle]
pub extern "C" fn life_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last error message.
#[no_mangle]
pub extern "C" fn life_last_error_len() -> u32 {
    status::last_error_len()
}

/// Builds life scene `kind` (`0` Lotka–Volterra cycles, `1` Conservatory predator
/// garden, `2` breeding vines cross, `3` Mendel's 1866 peas, `4` Daisyworld
/// climate regulation, `5` spatial predators & prey across a landscape) with
/// deterministic `seed`; returns its handle, or `0` on failure.
#[no_mangle]
pub extern "C" fn life_new(kind: u32, seed: u32) -> u32 {
    let Some(kind) = SceneKind::from_code(kind) else {
        fail(
            ERR_PARAM,
            String::from("scene kind must be 0, 1, 2, 3, 4 or 5"),
        );
        return 0;
    };
    match LifeView::new(kind, u64::from(seed)) {
        Ok(view) => insert(view),
        Err(e) => {
            fail(ERR_PARAM, life_error_msg(e));
            0
        }
    }
}

/// Frees life scene `h`.
#[no_mangle]
pub extern "C" fn life_free(h: u32) -> i32 {
    if h == 0 {
        return fail(ERR_HANDLE, String::from("invalid life handle 0"));
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, String::from("unknown or freed life handle")),
        }
    })
}

/// Advances life scene `h` by `dt` time units and appends a sample to its charts.
#[no_mangle]
pub extern "C" fn life_step(h: u32, dt: f64) -> i32 {
    with_view_res(h, &mut |v| v.step(dt))
}

/// Integrates a full season of `duration` time units across `240` slices.
#[no_mangle]
pub extern "C" fn life_run_season(h: u32, duration: f64) -> i32 {
    with_view_res(h, &mut |v| v.run_season(duration))
}

/// Configures the two-species Lotka–Volterra scene with starting `(prey, predators)`
/// and rates `(alpha, beta, delta, gamma)` and runs its cycle trajectory.
#[no_mangle]
pub extern "C" fn life_set_cycles(
    h: u32,
    prey: f64,
    predators: f64,
    alpha: f64,
    beta: f64,
    delta: f64,
    gamma: f64,
) -> i32 {
    with_view_res(h, &mut |v| {
        v.set_cycles(prey, predators, alpha, beta, delta, gamma)
    })
}

/// Sets the Conservatory garden's starting `(aphids, ladybirds, birds)` populations
/// and integrates a 90-day growing season.
#[no_mangle]
pub extern "C" fn life_set_garden(h: u32, aphids: f64, ladybirds: f64, birds: f64) -> i32 {
    with_view_res(h, &mut |v| v.set_garden(aphids, ladybirds, birds))
}

/// Configures a Daisyworld planet at star `luminosity` (`lifeless != 0` disables
/// daisies to show the bare-planet baseline) and updates the sweep plots.
#[no_mangle]
pub extern "C" fn life_set_daisyworld(h: u32, luminosity: f64, lifeless: u32) -> i32 {
    with_view_res(h, &mut |v| v.set_daisyworld(luminosity, lifeless != 0))
}

/// Configures the spatial landscape scene (`preset`: `0` invasion wave, `1` spirals
/// & patches, `2` refuge rescue, `3` seasonal migration), diffusivity, migration
/// advection strength, and optional seeded demographic noise (`stochastic != 0`).
#[no_mangle]
pub extern "C" fn life_set_spatial(
    h: u32,
    preset: u32,
    diffusion: f64,
    advection: f64,
    stochastic: u32,
) -> i32 {
    with_view_res(h, &mut |v| {
        v.set_spatial(preset, diffusion, advection, stochastic != 0)
    })
}

/// Applies an interactive brush on the spatial landscape (`tool`: `0` release
/// rabbits, `1` release foxes, `2` paint refuge, `3` erase refuge) at normalized
/// canvas coordinates `(u, v)` with normalized brush `radius`.
#[no_mangle]
pub extern "C" fn life_spatial_action(h: u32, tool: u32, u: f64, v: f64, radius: f64) -> i32 {
    with_view_res(h, &mut |view| view.spatial_action(tool, u, v, radius))
}

/// Pointer to the RGBA pixel buffer (`64 × 64 × 4` bytes) of the spatial map.
#[no_mangle]
pub extern "C" fn life_spatial_rgba_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, &mut |v| v.spatial_rgba_ptr())
}

/// Byte length of the spatial map RGBA pixel buffer.
#[no_mangle]
pub extern "C" fn life_spatial_rgba_len(h: u32) -> u32 {
    with_view_u32(h, &mut |v| v.spatial_rgba_len())
}

/// Configures a Mendelian cross (`mode`: `0` vines, `1` Mendel monohybrid, `2` dihybrid,
/// `3` Mendel 1866 historical counts) for `parent_a × parent_b` with `count` seeded
/// offspring from `seed`.
#[no_mangle]
pub extern "C" fn life_set_cross(
    h: u32,
    mode: u32,
    parent_a: u32,
    parent_b: u32,
    count: u32,
    seed: u32,
) -> i32 {
    with_view_res(h, &mut |v| {
        v.set_cross(mode, parent_a, parent_b, count, seed)
    })
}

/// Builds `simbiguity-plot` chart `chart` (`0` = primary time series / convergence,
/// `1` = phase-plane loop / expected-vs-observed bars) for a `width × height` canvas.
#[no_mangle]
pub extern "C" fn life_draw(h: u32, chart: u32, width: f64, height: f64) -> i32 {
    with_view_res(h, &mut |v| v.draw_chart(chart, width, height))
}

/// Number of line-strip meshes in the latest chart built by [`life_draw`].
#[no_mangle]
pub extern "C" fn life_mesh_count(h: u32) -> i32 {
    with_view_i32(h, &mut |v| v.chart_meshes.len() as i32)
}

/// Pointer to vertex floats of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view_ptr_f32(h, &mut |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of vertex data for chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view_u32(h, &mut |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to triangle indices of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view_ptr_u32(h, &mut |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view_u32(h, &mut |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to encoded `u32` draw commands for the latest chart.
#[no_mangle]
pub extern "C" fn life_commands_ptr(h: u32) -> *const u32 {
    with_view_ptr_u32(h, &mut |v| v.chart_commands.as_ptr())
}

/// Word count of encoded draw commands for the latest chart.
#[no_mangle]
pub extern "C" fn life_commands_len(h: u32) -> u32 {
    with_view_u32(h, &mut |v| v.chart_commands.len() as u32)
}

/// Pointer to UTF-8 JSON tick labels for the latest chart.
#[no_mangle]
pub extern "C" fn life_labels_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, &mut |v| v.chart_labels.as_ptr())
}

/// Byte length of the UTF-8 JSON tick labels for the latest chart.
#[no_mangle]
pub extern "C" fn life_labels_len(h: u32) -> u32 {
    with_view_u32(h, &mut |v| v.chart_labels.len() as u32)
}

/// Writes the current JSON readouts into the text buffer and returns byte length.
#[no_mangle]
pub extern "C" fn life_readouts(h: u32) -> i32 {
    with_view_i32(h, &mut |v| v.format_readouts().len() as i32)
}

/// Pointer to the UTF-8 readout JSON written by [`life_readouts`].
#[no_mangle]
pub extern "C" fn life_text_ptr(h: u32) -> *const u8 {
    with_view_ptr_u8(h, &mut |v| v.text_ptr())
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn life_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn life_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of life scene `h`, or `0` for
/// an invalid or freed handle.
#[no_mangle]
pub extern "C" fn life_fingerprint(h: u32) -> u64 {
    if h == 0 {
        return 0;
    }
    SLOTS.with(|slots| {
        let slots = slots.borrow();
        slots
            .get((h - 1) as usize)
            .and_then(Option::as_ref)
            .map_or(0, determinism::fingerprint_view)
    })
}
