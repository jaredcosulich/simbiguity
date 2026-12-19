#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-circuits-view-wasm
//!
//! A hand-written bridge from JavaScript to the circuits engine seen in 3D
//! (`simbiguity-circuits-view`), plus the puzzle and sandbox boards built
//! on it. Same style as `simbiguity-circuits-wasm`: plain `extern "C"`
//! functions over numbers, opaque `u32` handles, status codes, and shared
//! linear memory for bulk data.
//!
//! **Why a bridge of its own.** These exports used to live in
//! `simbiguity-render-wasm`, which made the renderer depend on circuits.
//! The renderer only draws; it should never know what a battery is. They do
//! not go in `simbiguity-circuits-wasm` either: that bridge is the circuits
//! engine alone, the `.wasm` a learner copies to embed a circuit in their
//! own page, and the 3D view with its puzzle levels would double its size.
//! Two bridges, one per crate they serve, like `simbiguity-house-wasm`.
//!
//! **The contract.**
//! - `circuits_view_new` builds a 3D hello circuit and returns its handle (never `0`).
//! - Meshes are static: read them once with `c3d_mesh_*` and upload them.
//! - Each frame: `circuits_view_advance(dt)` (or `circuits_view_seek(t)` for a fixed moment),
//!   then `circuits_view_encode(w, h)` returns the word count of a draw-command
//!   buffer at `circuits_view_commands_ptr` (layout: `simbiguity_render::commands`).
//!   `site/js/webgl2-executor.js` replays it.
//! - `circuits_view_pick(x, y, w, h)` returns what is under a pixel (`0` nothing,
//!   `1` battery, `2` switch, `3` bulb).
//! - `puzzle_*` and `sandbox_*` boards are 3D views too: their handles work
//!   with every `c3d_*` export.
//! - Calls that can fail return `i32 < 0` with a message at
//!   `circuits_view_last_error_ptr()/circuits_view_last_error_len()`.
#![deny(missing_docs)]

mod board_core;
mod determinism;
pub mod memory;
pub mod meshes;
pub mod part_codes;
pub mod probes;
pub mod puzzle;
mod puzzle_core;
pub mod readouts;
pub mod sandbox;
mod sandbox_core;
#[cfg(test)]
mod sandbox_tests;
mod slot;
pub mod status;
#[cfg(test)]
mod tests;

use simbiguity_circuits_view::board_layout::BoardLayout;
use simbiguity_circuits_view::CircuitView;

pub use memory::{circuits_view_mem_alloc, circuits_view_mem_free};
pub use meshes::{
    circuits_view_mesh_count, circuits_view_mesh_indices_len, circuits_view_mesh_indices_ptr,
    circuits_view_mesh_vertices_len, circuits_view_mesh_vertices_ptr, circuits_view_vertex_stride,
};
pub use probes::{
    circuits_view_add_probe, circuits_view_probe_samples_len, circuits_view_probe_samples_ptr,
};
pub use readouts::{pack_readouts, READOUT_COUNT};
use slot::with_view;
pub use status::{last_error, ERR_HANDLE, ERR_INDEX, OK};

/// Builds a 3D hello circuit at `volts` with the switch closed when
/// `closed != 0`; returns its handle.
#[no_mangle]
pub extern "C" fn circuits_view_new(volts: f64, closed: i32) -> u32 {
    slot::insert(CircuitView::new(volts, closed != 0))
}

/// Maximum length of a layout buffer, in words.
pub const MAX_LAYOUT_WORDS: usize = 65536;

/// Builds a 3D view from a packed board layout (`BoardLayout::pack`) of
/// `len` words at `ptr`; returns its handle, or `0` with a message in
/// `sb_last_error_*` when the buffer is not a valid layout.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn circuits_view_new_from_layout(ptr: *const u32, len: u32) -> u32 {
    if ptr.is_null() || len as usize > MAX_LAYOUT_WORDS {
        let _ = status::fail(-2, "invalid layout buffer");
        return 0;
    }
    // SAFETY: The caller guarantees `ptr` points to `len` consecutive valid `u32`s
    // allocated by `circuits_view_mem_alloc`. We enforce a non-null pointer and a maximum length
    // to bound the slice within reasonable memory limits.
    let words = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    match view_from_layout_words(words) {
        Ok(view) => slot::insert(view),
        Err(message) => {
            let _ = status::fail(-2, message);
            0
        }
    }
}

/// Unpacks a board layout (`BoardLayout::pack`) and builds its 3D view.
/// Either stage can refuse the words: a malformed buffer, or a layout whose
/// parts do not fit the circuit it describes. The error says which.
pub fn view_from_layout_words(words: &[u32]) -> Result<CircuitView, &'static str> {
    let (circuit, layout) = BoardLayout::unpack(words).map_err(|e| e.as_str())?;
    CircuitView::from_layout(circuit, layout).map_err(|e| e.as_str())
}

/// Flips part `id` if it can be flipped (a switch); returns `1` if it did.
#[no_mangle]
pub extern "C" fn circuits_view_toggle_part(h: u32, id: u32) -> i32 {
    with_view(h, |s| i32::from(s.view.toggle_part_by_index(id as usize)))
}

/// Number of parts in the view's circuit.
#[no_mangle]
pub extern "C" fn circuits_view_part_count(h: u32) -> i32 {
    with_view(h, |s| s.view.circuit().parts().len() as i32)
}

/// What part `id` is: `1` battery, `2` switch, `3` bulb, `4` wire, `0`
/// anything else (or no such part).
#[no_mangle]
pub extern "C" fn circuits_view_part_kind(h: u32, id: u32) -> i32 {
    with_view(h, |s| {
        s.view
            .circuit()
            .parts()
            .get(id as usize)
            .map_or(0, |p| part_codes::component_kind_code(&p.component))
    })
}

/// Frees a view. Freeing it again is [`status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn circuits_view_free(h: u32) -> i32 {
    slot::remove(h)
}

/// Flips the switch; returns `1` if now closed, `0` if open.
#[no_mangle]
pub extern "C" fn circuits_view_toggle(h: u32) -> i32 {
    with_view(h, |s| i32::from(s.view.toggle_switch()))
}

/// Sets the battery voltage.
#[no_mangle]
pub extern "C" fn circuits_view_set_volts(h: u32, volts: f64) -> i32 {
    with_view(h, |s| {
        s.view.set_volts(volts);
        OK
    })
}

/// Screws in a fresh bulb.
#[no_mangle]
pub extern "C" fn circuits_view_replace_bulb(h: u32) -> i32 {
    with_view(h, |s| {
        s.view.replace_bulb();
        OK
    })
}

/// Advances the animation by `dt` seconds of wall-clock time.
#[no_mangle]
pub extern "C" fn circuits_view_advance(h: u32, dt: f64) -> i32 {
    with_view(h, |s| {
        s.view.advance(dt);
        OK
    })
}

/// Restarts the animation and runs it to exactly `t` seconds.
#[no_mangle]
pub extern "C" fn circuits_view_seek(h: u32, t: f64) -> i32 {
    with_view(h, |s| {
        s.view.seek(t);
        OK
    })
}

/// Places the camera: yaw and pitch in degrees, distance in board units
/// (clamped to the camera's limits).
#[no_mangle]
pub extern "C" fn circuits_view_set_camera(
    h: u32,
    yaw_deg: f64,
    pitch_deg: f64,
    distance: f64,
) -> i32 {
    with_view(h, |s| {
        let c = &mut s.view.camera;
        c.yaw = yaw_deg.to_radians();
        c.pitch = pitch_deg.to_radians();
        c.distance = distance;
        c.clamp();
        OK
    })
}

/// Orbits the camera by degrees (pitch is clamped).
#[no_mangle]
pub extern "C" fn circuits_view_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_view(h, |s| {
        s.view
            .camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn circuits_view_zoom(h: u32, factor: f64) -> i32 {
    with_view(h, |s| {
        s.view.camera.zoom(factor);
        OK
    })
}

/// Encodes the current frame; returns its length in `u32` words.
#[no_mangle]
pub extern "C" fn circuits_view_encode(h: u32, width: u32, height: u32) -> i32 {
    with_view(h, |s| s.view.encode(width, height).len() as i32)
}

/// Address of the frame [`circuits_view_encode`] wrote. Valid until the next call
/// into this view.
#[no_mangle]
pub extern "C" fn circuits_view_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_view(h, |s| {
        ptr = s.view.commands().as_ptr();
        OK
    });
    ptr
}

/// What is under pixel `(x, y)` of a `width × height` view: `0` nothing,
/// otherwise a pick tag (`1` battery, `2` switch, `3` bulb).
#[no_mangle]
pub extern "C" fn circuits_view_pick(h: u32, x: f64, y: f64, width: f64, height: f64) -> i32 {
    with_view(h, |s| {
        s.view.pick(x, y, width, height).map_or(0, |t| t as i32)
    })
}

/// Refreshes the readouts buffer; returns its length ([`READOUT_COUNT`]).
#[no_mangle]
pub extern "C" fn circuits_view_readouts(h: u32) -> i32 {
    with_view(h, |s| {
        s.readouts = pack_readouts(&s.view.readouts(), &s.view.camera, s.view.time());
        READOUT_COUNT as i32
    })
}

/// Address of the readouts [`circuits_view_readouts`] filled.
#[no_mangle]
pub extern "C" fn circuits_view_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_view(h, |s| {
        ptr = s.readouts.as_ptr();
        OK
    });
    ptr
}

/// Bit-exact 64-bit FNV-1a fingerprint of the 3D circuit view behind handle
/// `h`, or `0` if `h` is not a live handle.
#[no_mangle]
pub extern "C" fn circuits_view_fingerprint(h: u32) -> u64 {
    slot::fingerprint(h)
}

/// Runs a fixed seeded 3D circuit view for `steps` animation steps, encodes a
/// `64 × 64` frame, and returns its canonical 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn circuits_view_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the 3D circuit view probe at
/// `steps + k` steps and returns its canonical 64-bit FNV-1a fingerprint (or
/// `0` on mismatch).
#[no_mangle]
pub extern "C" fn circuits_view_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}
