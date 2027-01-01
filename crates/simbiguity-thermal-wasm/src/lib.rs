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
//! # simbiguity-thermal-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_thermal`]: plain
//! `extern "C"` functions over numbers, in the same style as the other
//! bridges.
//!
//! **The contract.**
//! - Each running scene lives in a table inside WASM; JS holds a `u32`
//!   **handle** (`0` means creation failed: read the reason from
//!   `thermal_last_error_ptr()/thermal_last_error_len()`).
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a code
//!   from [`status`].
//! - **Time acceleration**: `thermal_advance(h, seconds)` runs as many fixed
//!   engine steps as fit in `seconds` of *simulated* time; the page passes
//!   real frame time multiplied by its speed setting.
//! - **Pictures**: `thermal_draw` builds the temperature chart as meshes plus a
//!   draw-command buffer for the WebGL2 executor, and tick labels as JSON.
//! - **Words and numbers**: `thermal_readouts` writes a JSON summary (time,
//!   temperatures, heat flows and the network drawn as a circuit) into the
//!   text buffer, already formatted for display.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

mod determinism;
mod fin;
pub mod readouts;
mod slot;
pub mod status;
pub mod view;

use std::string::ToString;

use slot::with_view;
use status::{fail, ERR_PARAM, OK};
pub use view::{Kind, View, COLORS};

#[inline(never)]
fn fail_param(e: simbiguity_thermal::ThermalError) -> i32 {
    fail(ERR_PARAM, e.to_string())
}

/// Builds scene `kind` (`0` tea, `1` room, `2` lamp, `3` fin) and returns its
/// handle, or `0` if it could not be built.
#[no_mangle]
pub extern "C" fn thermal_new(kind: u32) -> u32 {
    let Some(kind) = Kind::from_code(kind) else {
        fail(ERR_PARAM, "scene kind must be 0, 1, 2 or 3".to_string());
        return 0;
    };
    match View::new(kind) {
        Ok(view) => slot::insert(view),
        Err(e) => {
            fail_param(e);
            0
        }
    }
}

/// Frees scene `h`.
#[no_mangle]
pub extern "C" fn thermal_free(h: u32) -> i32 {
    slot::remove(h)
}

/// Advances scene `h` by `seconds` of simulated time; returns the number of
/// engine steps taken.
#[no_mangle]
pub extern "C" fn thermal_advance(h: u32, seconds: f64) -> i32 {
    with_view(h, |v| match v.advance(seconds) {
        Ok(steps) => steps as i32,
        Err(e) => fail_param(e),
    })
}

/// Switches scene `h`'s heater on (`1`) or off (`0`).
#[no_mangle]
pub extern "C" fn thermal_set_heater(h: u32, on: i32) -> i32 {
    with_view(h, |v| match v.set_heater(on != 0) {
        Ok(()) => OK,
        Err(e) => fail_param(e),
    })
}

/// Updates scene `h`'s cooling-fin length (m), convection `h` (W/(m²·K)) and
/// thermal conductivity `k` (W/(m·K)), and solves its steady state.
#[no_mangle]
pub extern "C" fn thermal_set_fin_params(
    h: u32,
    length: f64,
    convection: f64,
    conductivity: f64,
) -> i32 {
    with_view(h, |v| {
        match v.set_fin_params(length, convection, conductivity) {
            Ok(()) => OK,
            Err(e) => fail_param(e),
        }
    })
}

/// Builds the chart for a `width` × `height` canvas.
#[no_mangle]
pub extern "C" fn thermal_draw(h: u32, width: f64, height: f64) -> i32 {
    with_view(h, |v| {
        v.draw(width, height);
        OK
    })
}

/// Writes the readouts JSON to the text buffer; returns its length in bytes.
#[no_mangle]
pub extern "C" fn thermal_readouts(h: u32) -> i32 {
    with_view(h, |v| v.readouts().len() as i32)
}

/// Address of the text buffer `thermal_readouts` last wrote.
#[no_mangle]
pub extern "C" fn thermal_text_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        ptr = v.text.as_ptr();
        OK
    });
    ptr
}

/// Address of the chart's draw commands.
#[no_mangle]
pub extern "C" fn thermal_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        ptr = v.commands.as_ptr();
        OK
    });
    ptr
}

/// Number of `u32` words of draw commands.
#[no_mangle]
pub extern "C" fn thermal_commands_len(h: u32) -> i32 {
    with_view(h, |v| v.commands.len() as i32)
}

/// Number of chart meshes.
#[no_mangle]
pub extern "C" fn thermal_mesh_count(h: u32) -> i32 {
    with_view(h, |v| v.meshes.len() as i32)
}

/// Address of mesh `i`'s vertices (`f32`s).
#[no_mangle]
pub extern "C" fn thermal_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        if let Some(m) = v.meshes.get(i as usize) {
            ptr = m.vertices.as_ptr();
        }
        OK
    });
    ptr
}

/// Number of `f32`s in mesh `i`'s vertices.
#[no_mangle]
pub extern "C" fn thermal_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_view(h, |v| {
        v.meshes
            .get(i as usize)
            .map_or(0, |m| m.vertices.len() as i32)
    })
}

/// Address of mesh `i`'s indices (`u32`s).
#[no_mangle]
pub extern "C" fn thermal_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        if let Some(m) = v.meshes.get(i as usize) {
            ptr = m.indices.as_ptr();
        }
        OK
    });
    ptr
}

/// Number of indices in mesh `i`.
#[no_mangle]
pub extern "C" fn thermal_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_view(h, |v| {
        v.meshes
            .get(i as usize)
            .map_or(0, |m| m.indices.len() as i32)
    })
}

/// Address of the chart's tick labels as JSON `[[text, x, y], …]`.
#[no_mangle]
pub extern "C" fn thermal_labels_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        ptr = v.labels.as_ptr();
        OK
    });
    ptr
}

/// Length in bytes of the tick-label JSON.
#[no_mangle]
pub extern "C" fn thermal_labels_len(h: u32) -> i32 {
    with_view(h, |v| v.labels.len() as i32)
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn thermal_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn thermal_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of scene `h`'s thermal network
/// state, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn thermal_fingerprint(h: u32) -> u64 {
    let mut fp = 0u64;
    with_view(h, |v| {
        fp = determinism::fingerprint_network(&v.scene().network);
        OK
    });
    fp
}

#[cfg(test)]
mod tests {
    //! Every export called exactly as `site/js/thermal-bridge.js` calls it.

    use super::*;
    use crate::status::{last_error, ERR_HANDLE};

    /// Copies `len` items starting at `ptr` out of "linear memory".
    fn copy<T: Clone>(ptr: *const T, len: i32) -> std::vec::Vec<T> {
        assert!(!ptr.is_null() && len >= 0);
        // SAFETY: the bridge just reported this buffer's address and length.
        unsafe { std::slice::from_raw_parts(ptr, len as usize) }.to_vec()
    }

    /// An unknown scene number gives handle 0 and a reason the page can
    /// show.
    #[test]
    fn thermal_new_refuses_an_unknown_scene() {
        assert_eq!(thermal_new(9), 0);
        assert_eq!(last_error(), "scene kind must be 0, 1, 2 or 3");
    }

    /// Cooling-fin exports build the copper pin fin, draw its axial chart,
    /// emit network-vs-formula readouts, update fin parameters, and reject
    /// invalid dimensions.
    #[test]
    fn exports_run_cooling_fin_and_update_params() {
        let h = thermal_new(3);
        assert_ne!(h, 0);
        assert_eq!(thermal_draw(h, 640.0, 320.0), OK);
        assert!(thermal_mesh_count(h) > 0);
        let len = thermal_readouts(h);
        let text = std::string::String::from_utf8(copy(thermal_text_ptr(h), len)).unwrap();
        assert!(text.contains("\"simHeat\":\"2.54 W\""), "{text}");
        assert!(text.contains("\"simTip\":\"84.5 °C\""), "{text}");

        assert_eq!(thermal_set_fin_params(h, 1.0, 25.0, 400.0), OK);
        let len = thermal_readouts(h);
        let long = std::string::String::from_utf8(copy(thermal_text_ptr(h), len)).unwrap();
        assert!(long.contains("\"simHeat\":\"4.16 W\""), "{long}");
        assert!(long.contains("\"formulaHeat\":\"4.17 W\""), "{long}");
        assert!(long.contains("\"simEfficiency\":\"0.14\""), "{long}");

        assert_eq!(thermal_set_fin_params(h, -0.1, 25.0, 400.0), ERR_PARAM);
        assert_eq!(thermal_free(h), OK);
    }

    /// The page's whole loop through the exports: build the room, advance
    /// a minute (six 10 s steps), switch the fire off, then read the
    /// readouts JSON back out of the text buffer.
    #[test]
    fn exports_run_a_scene_and_read_its_words() {
        let h = thermal_new(1);
        assert_ne!(h, 0);
        assert_eq!(thermal_advance(h, 60.0), 6);
        assert_eq!(thermal_set_heater(h, 0), OK);
        let len = thermal_readouts(h);
        let text = std::string::String::from_utf8(copy(thermal_text_ptr(h), len)).unwrap();
        assert!(text.starts_with("{\"time\":\"1 min 00 s\""), "{text}");
        assert!(text.contains("\"heater\":\"off\""));
        assert_eq!(thermal_advance(h, -1.0), ERR_PARAM);
        assert_eq!(last_error(), "invalid parameter: seconds to advance");
        assert_eq!(thermal_free(h), OK);
        assert_eq!(thermal_advance(h, 1.0), ERR_HANDLE);
    }

    /// Drawing through the exports yields the meshes, draw commands and
    /// tick labels the WebGL2 executor and the label layer need; a mesh
    /// index past the end reads as empty.
    #[test]
    fn exports_hand_out_the_chart() {
        let h = thermal_new(0);
        assert_eq!(thermal_advance(h, 120.0), 120);
        assert_eq!(thermal_draw(h, 800.0, 400.0), OK);
        let words = copy(thermal_commands_ptr(h), thermal_commands_len(h));
        assert!(!words.is_empty());
        let n = thermal_mesh_count(h);
        assert!(n > 0);
        let vertices = copy(
            thermal_mesh_vertices_ptr(h, 0),
            thermal_mesh_vertices_len(h, 0),
        );
        let indices = copy(
            thermal_mesh_indices_ptr(h, 0),
            thermal_mesh_indices_len(h, 0),
        );
        assert!(!vertices.is_empty() && indices.len() % 3 == 0);
        assert_eq!(thermal_mesh_indices_len(h, n as u32), 0);
        assert!(thermal_mesh_vertices_ptr(h, n as u32).is_null());
        let labels = copy(thermal_labels_ptr(h), thermal_labels_len(h));
        assert_eq!(labels.first(), Some(&b'['));
    }
}
