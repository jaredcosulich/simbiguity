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
//! # simbiguity-flocks-wasm
//!
//! Hand-written browser bridge for [`simbiguity_flocks`]: plain `extern "C"`
//! exports over numbers driving instanced 3D flocks (`simbiguity-render`),
//! ambient wind (`simbiguity-weather`), and the live Vicsek order-parameter
//! plot (`simbiguity-plot`).
//!
//! Every export is named `flocks_<rest>` and paired with
//! `site/js/engines/flocks.js` and `site/docs/browser-api.md`.

mod determinism;
mod hud;
pub mod meshes;
mod scenes;
pub mod status;
#[cfg(test)]
mod tests;
pub mod view;

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use status::{fail, ERR_HANDLE, ERR_PARAM, OK};
pub use view::{FlocksView, SceneKind};

/// Browser API version spoken by this bridge (`flocks_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<FlocksView>>> = const { RefCell::new(Vec::new()) };
}

fn insert(view: FlocksView) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(pos) = slots.iter().position(Option::is_none) {
            slots[pos] = Some(view);
            (pos + 1) as u32
        } else {
            slots.push(Some(view));
            slots.len() as u32
        }
    })
}

fn with_view<T>(h: u32, default: T, f: impl FnOnce(&mut FlocksView) -> T) -> T {
    if h == 0 {
        fail(ERR_HANDLE, "invalid flocks handle 0".to_string());
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                fail(ERR_HANDLE, "unknown or freed flocks handle".to_string());
                default
            }
        }
    })
}

/// Reports the browser API version spoken by this WASM bridge.
#[no_mangle]
pub extern "C" fn flocks_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 bytes of the last error message.
#[no_mangle]
pub extern "C" fn flocks_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last error message.
#[no_mangle]
pub extern "C" fn flocks_last_error_len() -> u32 {
    status::last_error_len()
}

/// Builds collective-motion scene `kind` (`0` murmuration, `1` sardines,
/// `2` vicsek, `3` single bird) with `count` agents (`0` = scene default)
/// and deterministic `seed`; returns its handle, or `0` on failure.
#[no_mangle]
pub extern "C" fn flocks_new(kind: u32, count: u32, seed: u32) -> u32 {
    let Some(kind) = SceneKind::from_code(kind) else {
        fail(ERR_PARAM, "scene kind must be 0, 1, 2 or 3".to_string());
        return 0;
    };
    match FlocksView::new(kind, count as usize, u64::from(seed)) {
        Ok(view) => insert(view),
        Err(e) => {
            fail(ERR_PARAM, e.to_string());
            0
        }
    }
}

/// Frees flocks scene `h`.
#[no_mangle]
pub extern "C" fn flocks_free(h: u32) -> i32 {
    if h == 0 {
        return fail(ERR_HANDLE, "invalid flocks handle 0".to_string());
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "unknown or freed flocks handle".to_string()),
        }
    })
}

/// Advances flocks scene `h` by `dt` seconds and updates its packed instancing
/// transforms buffer and live order-parameter series.
#[no_mangle]
pub extern "C" fn flocks_step(h: u32, dt: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.step(dt) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Returns the current collective order parameter `φ ∈ [0, 1]` (`-1.0` on bad handle).
#[no_mangle]
pub extern "C" fn flocks_order_parameter(h: u32) -> f64 {
    with_view(h, -1.0, |v| v.order_parameter())
}

/// Pointer to packed instancing transforms (`12` floats per agent:
/// `[tx, ty, tz, scale, qx, qy, qz, qw, r, g, b, a]`).
#[no_mangle]
pub extern "C" fn flocks_transforms_ptr(h: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.ensure_synced();
        v.transforms.as_ptr()
    })
}

/// Float count of the packed instancing transforms buffer (`agents × 12`).
#[no_mangle]
pub extern "C" fn flocks_transforms_len(h: u32) -> u32 {
    with_view(h, 0, |v| {
        v.ensure_synced();
        v.transforms.len() as u32
    })
}

/// Enables (`active != 0`) or disables (`active == 0`) the predator.
#[no_mangle]
pub extern "C" fn flocks_set_predator_active(h: u32, active: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.set_predator_active(active != 0);
        OK
    })
}

/// Steers the predator toward world-space target `(x, y, z)`.
#[no_mangle]
pub extern "C" fn flocks_steer_predator(h: u32, x: f64, y: f64, z: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.steer_predator(x, y, z) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Projects viewport pixel `(px, py)` (`width × height`) onto the flock plane
/// and steers the predator there.
#[no_mangle]
pub extern "C" fn flocks_steer_predator_screen(
    h: u32,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        match v.steer_predator_screen(px, py, width, height) {
            Ok(()) => OK,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Switches the predator back to autonomous swooping pursuit.
#[no_mangle]
pub extern "C" fn flocks_set_predator_pursue(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.set_predator_pursue();
        OK
    })
}

/// Sets Vicsek angular noise `η ∈ [0, 2π]` or boid wander noise.
#[no_mangle]
pub extern "C" fn flocks_set_noise(h: u32, eta: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.set_noise(eta) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Sets the wind multiplier (`0..=3`) applied from `WeatherSim` to outdoor flocks.
#[no_mangle]
pub extern "C" fn flocks_set_wind(h: u32, scale: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.set_wind_scale(scale) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Orbits the camera of flocks scene `h` by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn flocks_orbit(h: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.orbit(d_yaw, d_pitch);
        OK
    })
}

/// Zooms the camera of flocks scene `h` by `factor`.
#[no_mangle]
pub extern "C" fn flocks_zoom(h: u32, factor: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.zoom(factor);
        OK
    })
}

/// Number of static meshes in flocks scene `h`.
#[no_mangle]
pub extern "C" fn flocks_mesh_count(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.scene.meshes.len() as i32)
}

/// Pointer to interleaved `[px, py, pz, nx, ny, nz]` vertex floats of mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of `vertices` for mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to `u32` triangle indices of mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Encodes one 3D instanced frame for viewport `width × height`; returns the
/// draw-command word count (or `< 0` on error).
#[no_mangle]
pub extern "C" fn flocks_encode(h: u32, width: u32, height: u32) -> i32 {
    if width == 0 || height == 0 {
        return fail(
            ERR_PARAM,
            "viewport width and height must be > 0".to_string(),
        );
    }
    with_view(h, ERR_HANDLE, |v| v.encode(width, height).len() as i32)
}

/// Pointer to the encoded `u32` draw-command words from [`flocks_encode`].
#[no_mangle]
pub extern "C" fn flocks_commands_ptr(h: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| v.commands_ptr())
}

/// Builds the live `simbiguity-plot` order-parameter chart for a `width × height` canvas.
#[no_mangle]
pub extern "C" fn flocks_chart_draw(h: u32, width: f64, height: f64) -> i32 {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return fail(ERR_PARAM, "chart dimensions must be > 0".to_string());
    }
    with_view(h, ERR_HANDLE, |v| {
        v.draw_chart(width, height);
        OK
    })
}

/// Number of line-strip meshes in the latest order-parameter chart.
#[no_mangle]
pub extern "C" fn flocks_chart_mesh_count(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.chart_meshes.len() as i32)
}

/// Pointer to vertex floats of chart mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_chart_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of vertex data for chart mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_chart_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to triangle indices of chart mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_chart_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of chart mesh `id`.
#[no_mangle]
pub extern "C" fn flocks_chart_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.chart_meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to encoded `u32` draw commands for the order-parameter chart.
#[no_mangle]
pub extern "C" fn flocks_chart_commands_ptr(h: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| v.chart_commands.as_ptr())
}

/// Word count of encoded draw commands for the order-parameter chart.
#[no_mangle]
pub extern "C" fn flocks_chart_commands_len(h: u32) -> u32 {
    with_view(h, 0, |v| v.chart_commands.len() as u32)
}

/// Pointer to UTF-8 JSON tick labels for the order-parameter chart.
#[no_mangle]
pub extern "C" fn flocks_chart_labels_ptr(h: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| v.chart_labels.as_ptr())
}

/// Byte length of the UTF-8 JSON tick labels for the order-parameter chart.
#[no_mangle]
pub extern "C" fn flocks_chart_labels_len(h: u32) -> u32 {
    with_view(h, 0, |v| v.chart_labels.len() as u32)
}

/// Writes the current JSON readouts into the text buffer and returns byte length.
#[no_mangle]
pub extern "C" fn flocks_readouts(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.format_readouts().len() as i32)
}

/// Pointer to the UTF-8 readout JSON written by [`flocks_readouts`].
#[no_mangle]
pub extern "C" fn flocks_text_ptr(h: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| v.text_ptr())
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn flocks_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn flocks_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of flocks scene `h`, or `0`
/// for an invalid or freed handle.
#[no_mangle]
pub extern "C" fn flocks_fingerprint(h: u32) -> u64 {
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
