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
pub mod readouts;
pub mod status;
pub mod view;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use status::{fail, ERR_HANDLE, ERR_PARAM, OK};
pub use view::{LifeView, SceneKind};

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

fn with_view<T>(h: u32, default: T, f: impl FnOnce(&mut LifeView) -> T) -> T {
    if h == 0 {
        fail(ERR_HANDLE, "invalid life handle 0".to_string());
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                fail(ERR_HANDLE, "unknown or freed life handle".to_string());
                default
            }
        }
    })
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
/// climate regulation) with deterministic `seed`; returns its handle, or `0` on
/// failure.
#[no_mangle]
pub extern "C" fn life_new(kind: u32, seed: u32) -> u32 {
    let Some(kind) = SceneKind::from_code(kind) else {
        fail(ERR_PARAM, "scene kind must be 0, 1, 2, 3 or 4".to_string());
        return 0;
    };
    match LifeView::new(kind, u64::from(seed)) {
        Ok(view) => insert(view),
        Err(e) => {
            fail(ERR_PARAM, e.to_string());
            0
        }
    }
}

/// Frees life scene `h`.
#[no_mangle]
pub extern "C" fn life_free(h: u32) -> i32 {
    if h == 0 {
        return fail(ERR_HANDLE, "invalid life handle 0".to_string());
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "unknown or freed life handle".to_string()),
        }
    })
}

/// Advances life scene `h` by `dt` time units and appends a sample to its charts.
#[no_mangle]
pub extern "C" fn life_step(h: u32, dt: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.step(dt) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Integrates a full season of `duration` time units across `240` slices.
#[no_mangle]
pub extern "C" fn life_run_season(h: u32, duration: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.run_season(duration) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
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
    with_view(h, ERR_HANDLE, |v| {
        match v.set_cycles(prey, predators, alpha, beta, delta, gamma) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Sets the Conservatory garden's starting `(aphids, ladybirds, birds)` populations
/// and integrates a 90-day growing season.
#[no_mangle]
pub extern "C" fn life_set_garden(h: u32, aphids: f64, ladybirds: f64, birds: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        match v.set_garden(aphids, ladybirds, birds) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Configures a Daisyworld planet at star `luminosity` (`lifeless != 0` disables
/// daisies to show the bare-planet baseline) and updates the sweep plots.
#[no_mangle]
pub extern "C" fn life_set_daisyworld(h: u32, luminosity: f64, lifeless: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        match v.set_daisyworld(luminosity, lifeless != 0) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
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
    with_view(h, ERR_HANDLE, |v| {
        match v.set_cross(mode, parent_a, parent_b, count, seed) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Builds `simbiguity-plot` chart `chart` (`0` = primary time series / convergence,
/// `1` = phase-plane loop / expected-vs-observed bars) for a `width × height` canvas.
#[no_mangle]
pub extern "C" fn life_draw(h: u32, chart: u32, width: f64, height: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        match v.draw_chart(chart, width, height) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Number of line-strip meshes in the latest chart built by [`life_draw`].
#[no_mangle]
pub extern "C" fn life_mesh_count(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.chart_meshes.len() as i32)
}

/// Pointer to vertex floats of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of vertex data for chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to triangle indices of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of chart mesh `id`.
#[no_mangle]
pub extern "C" fn life_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to encoded `u32` draw commands for the latest chart.
#[no_mangle]
pub extern "C" fn life_commands_ptr(h: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| v.chart_commands.as_ptr())
}

/// Word count of encoded draw commands for the latest chart.
#[no_mangle]
pub extern "C" fn life_commands_len(h: u32) -> u32 {
    with_view(h, 0, |v| v.chart_commands.len() as u32)
}

/// Pointer to UTF-8 JSON tick labels for the latest chart.
#[no_mangle]
pub extern "C" fn life_labels_ptr(h: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| v.chart_labels.as_ptr())
}

/// Byte length of the UTF-8 JSON tick labels for the latest chart.
#[no_mangle]
pub extern "C" fn life_labels_len(h: u32) -> u32 {
    with_view(h, 0, |v| v.chart_labels.len() as u32)
}

/// Writes the current JSON readouts into the text buffer and returns byte length.
#[no_mangle]
pub extern "C" fn life_readouts(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.format_readouts().len() as i32)
}

/// Pointer to the UTF-8 readout JSON written by [`life_readouts`].
#[no_mangle]
pub extern "C" fn life_text_ptr(h: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| v.text_ptr())
}
