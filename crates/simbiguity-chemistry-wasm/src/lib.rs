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
//! # simbiguity-chemistry-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_chemistry`]: plain
//! `extern "C"` functions over numbers, in the same style as the other
//! bridges.
//!
//! **The contract.**
//! - Each running scene lives in a table inside WASM; JS holds a `u32`
//!   **handle** (`0` means creation failed: read the reason from
//!   `chemistry_last_error_ptr()/chemistry_last_error_len()`).
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a code
//!   from [`status`].
//! - **Time acceleration**: `chemistry_advance(h, seconds)` runs as many fixed
//!   engine steps as fit in `seconds` of *simulated* time; the page passes
//!   real frame time multiplied by its speed setting.
//! - **Pictures**: `chemistry_draw(h, chart, w, h)` builds chart `0` (how far each
//!   change has gone) or chart `1` (what drives it: temperature, light dose
//!   or activity) as meshes plus a draw-command buffer for the WebGL2
//!   executor, and tick labels as JSON.
//! - **Flames**: `chemistry_flame_new(kind)` builds a flame scene (`0` a
//!   candle through an evening, `1` a candle by a door, `2` an oil lamp)
//!   into the same handle table. Its charts are `0` light, `1` the scene's
//!   second number (wax left, lean or heat) and `2` a picture of the flame;
//!   `chemistry_set_door` and `chemistry_set_wick` are its controls.
//! - **Words and numbers**: `chemistry_readouts` writes a JSON summary into the
//!   text buffer, already formatted for display.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

pub mod clock;
mod determinism;
pub mod flame_kind;
pub mod flame_picture;
pub mod flame_readouts;
pub mod flame_view;
pub mod kind;
pub mod readouts;
pub mod running;
mod slot;
pub mod status;
pub mod view;

use std::string::ToString;

use simbiguity_chemistry::ChemistryError;

pub use flame_kind::{FlameChart, FlameKind};
pub use flame_view::FlameView;
pub use kind::{Kind, Which};
pub use running::Running;
use slot::{view_ptr, with_view};
use status::{fail, ERR_PARAM, OK};
pub use view::View;

/// Builds scene `kind` (`0` letter, `1` painting, `2` radium) and returns its
/// handle, or `0` if it could not be built.
#[no_mangle]
pub extern "C" fn chemistry_new(kind: u32) -> u32 {
    let Some(kind) = Kind::from_code(kind) else {
        fail(ERR_PARAM, "scene kind must be 0, 1 or 2".to_string());
        return 0;
    };
    match View::new(kind) {
        Ok(view) => slot::insert(Running::Reactions(view)),
        Err(e) => {
            fail(ERR_PARAM, e.to_string());
            0
        }
    }
}

/// Builds flame scene `kind` (`0` a candle through an evening, `1` a candle
/// by a door, `2` an oil lamp) and returns its handle, or `0` if it could
/// not be built.
#[no_mangle]
pub extern "C" fn chemistry_flame_new(kind: u32) -> u32 {
    let Some(kind) = FlameKind::from_code(kind) else {
        fail(ERR_PARAM, "flame scene must be 0, 1 or 2".to_string());
        return 0;
    };
    match FlameView::new(kind) {
        Ok(view) => slot::insert(Running::Flame(view)),
        Err(e) => {
            fail(ERR_PARAM, e.to_string());
            0
        }
    }
}

/// Opens (`1`) or shuts (`0`) the door in flame scene `h`.
#[no_mangle]
pub extern "C" fn chemistry_set_door(h: u32, open: i32) -> i32 {
    with_view(h, |v| {
        only(v.as_flame_mut(), "this scene has no door", |f| {
            f.set_door(open != 0);
            Ok(())
        })
    })
}

/// Turns flame scene `h`'s wick to `setting`, 0.1 (low) to 1 (full).
#[no_mangle]
pub extern "C" fn chemistry_set_wick(h: u32, setting: f64) -> i32 {
    with_view(h, |v| {
        only(v.as_flame_mut(), "this scene has no wick", |f| {
            f.set_wick(setting)
        })
    })
}

/// Sets flame scene `h`'s physical 35 mm-equivalent focal length and fixed `EV₁₀₀`.
#[no_mangle]
pub extern "C" fn chemistry_set_lens(h: u32, focal_35mm: f64, ev100: f64) -> i32 {
    with_view(h, |v| {
        only(v.as_flame_mut(), "this scene has no lens", |f| {
            f.set_lens(focal_35mm, ev100)
        })
    })
}

/// Runs a control on the one kind of scene it belongs to: `part` is that
/// scene, or `None` when the handle holds the other kind, which is refused
/// with `missing` ("this scene has no door"). A control's own refusal is
/// passed on as [`ERR_PARAM`] too.
pub fn only<T>(
    part: Option<T>,
    missing: &str,
    control: impl FnOnce(T) -> Result<(), ChemistryError>,
) -> i32 {
    let Some(part) = part else {
        return fail(ERR_PARAM, missing.to_string());
    };
    match control(part) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    }
}

/// Frees scene `h`.
#[no_mangle]
pub extern "C" fn chemistry_free(h: u32) -> i32 {
    slot::remove(h)
}

/// Advances scene `h` by `seconds` of simulated time; returns the number of
/// engine steps taken.
#[no_mangle]
pub extern "C" fn chemistry_advance(h: u32, seconds: f64) -> i32 {
    with_view(h, |v| match v.advance(seconds) {
        Ok(steps) => steps as i32,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Holds scene `h`'s letter to the lamp (`1`) or pulls it away (`0`).
#[no_mangle]
pub extern "C" fn chemistry_set_lamp(h: u32, on: i32) -> i32 {
    with_view(h, |v| {
        only(v.as_reactions_mut(), "this scene has no lamp", |r| {
            r.set_lamp(on != 0);
            Ok(())
        })
    })
}

/// Builds chart `chart` for a `width` × `height` canvas: `0` progress or
/// `1` condition for reactions; `0` light, `1` second number or `2`
/// picture for flames.
#[no_mangle]
pub extern "C" fn chemistry_draw(h: u32, chart: u32, width: f64, height: f64) -> i32 {
    with_view(h, |v| match v.draw(chart, width, height) {
        Ok(()) => OK,
        Err(why) => fail(ERR_PARAM, why),
    })
}

/// Writes the readouts JSON to the text buffer; returns its length in bytes.
#[no_mangle]
pub extern "C" fn chemistry_readouts(h: u32) -> i32 {
    with_view(h, |v| v.readouts() as i32)
}

/// Address of the text buffer `chemistry_readouts` last wrote.
#[no_mangle]
pub extern "C" fn chemistry_text_ptr(h: u32) -> *const u8 {
    view_ptr(h, |v| Some(v.text().as_ptr()))
}

/// Address of the last chart's draw commands.
#[no_mangle]
pub extern "C" fn chemistry_commands_ptr(h: u32) -> *const u32 {
    view_ptr(h, |v| Some(v.commands().as_ptr()))
}

/// Number of `u32` words of draw commands.
#[no_mangle]
pub extern "C" fn chemistry_commands_len(h: u32) -> i32 {
    with_view(h, |v| v.commands().len() as i32)
}

/// Number of chart meshes.
#[no_mangle]
pub extern "C" fn chemistry_mesh_count(h: u32) -> i32 {
    with_view(h, |v| v.meshes().len() as i32)
}

/// Address of mesh `i`'s vertices (`f32`s).
#[no_mangle]
pub extern "C" fn chemistry_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    view_ptr(h, |v| v.mesh(i).map(|m| m.vertices.as_ptr()))
}

/// Number of `f32`s in mesh `i`'s vertices.
#[no_mangle]
pub extern "C" fn chemistry_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_view(h, |v| v.mesh(i).map_or(0, |m| m.vertices.len() as i32))
}

/// Address of mesh `i`'s indices (`u32`s).
#[no_mangle]
pub extern "C" fn chemistry_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    view_ptr(h, |v| v.mesh(i).map(|m| m.indices.as_ptr()))
}

/// Number of indices in mesh `i`.
#[no_mangle]
pub extern "C" fn chemistry_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_view(h, |v| v.mesh(i).map_or(0, |m| m.indices.len() as i32))
}

/// Address of the last chart's tick labels as JSON `[[text, x, y], …]`.
#[no_mangle]
pub extern "C" fn chemistry_labels_ptr(h: u32) -> *const u8 {
    view_ptr(h, |v| Some(v.labels().as_ptr()))
}

/// Length in bytes of the tick-label JSON.
#[no_mangle]
pub extern "C" fn chemistry_labels_len(h: u32) -> i32 {
    with_view(h, |v| v.labels().len() as i32)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn chemistry_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn chemistry_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of chemistry scene `h`, or `0`
/// for an invalid or freed handle.
#[no_mangle]
pub extern "C" fn chemistry_fingerprint(h: u32) -> u64 {
    let mut fp = 0u64;
    with_view(h, |v| {
        fp = determinism::fingerprint_running(v);
        OK
    });
    fp
}

#[cfg(test)]
mod tests {
    //! Every export called exactly as `site/js/chemistry-bridge.js` calls it.

    use super::*;
    use crate::status::{last_error, ERR_HANDLE};

    /// Copies `len` items starting at `ptr` out of "linear memory".
    fn copy<T: Clone>(ptr: *const T, len: i32) -> std::vec::Vec<T> {
        assert!(!ptr.is_null() && len >= 0);
        // SAFETY: the bridge just reported this buffer's address and length.
        unsafe { std::slice::from_raw_parts(ptr, len as usize) }.to_vec()
    }

    /// A scene number the page does not know gives handle 0 and a reason
    /// the page can show, instead of a crash.
    #[test]
    fn chemistry_new_refuses_an_unknown_scene() {
        assert_eq!(chemistry_new(9), 0);
        assert_eq!(last_error(), "scene kind must be 0, 1 or 2");
    }

    /// The page's whole loop: build the letter, advance a minute, draw
    /// both charts and read the meshes, commands, labels and readouts back
    /// out of memory, then free the scene.
    #[test]
    fn chemistry_exports_run_the_page_loop() {
        let h = chemistry_new(0);
        assert_ne!(h, 0);
        assert_eq!(chemistry_advance(h, 60.0), 60);
        for chart in [0, 1] {
            assert_eq!(chemistry_draw(h, chart, 640.0, 320.0), OK);
            assert!(!copy(chemistry_commands_ptr(h), chemistry_commands_len(h)).is_empty());
            let meshes = chemistry_mesh_count(h);
            assert!(meshes > 0);
            let last = meshes as u32 - 1;
            assert!(!copy(
                chemistry_mesh_vertices_ptr(h, last),
                chemistry_mesh_vertices_len(h, last)
            )
            .is_empty());
            assert!(!copy(
                chemistry_mesh_indices_ptr(h, last),
                chemistry_mesh_indices_len(h, last)
            )
            .is_empty());
            let labels = copy(chemistry_labels_ptr(h), chemistry_labels_len(h));
            assert_eq!(labels.first(), Some(&b'['));
        }
        let len = chemistry_readouts(h);
        let text = std::string::String::from_utf8(copy(chemistry_text_ptr(h), len)).unwrap();
        assert!(text.contains("\"lamp\":\"on\""));
        assert_eq!(chemistry_free(h), OK);
        assert_eq!(chemistry_advance(h, 1.0), ERR_HANDLE);
    }

    /// A mesh number past the end has no vertices or indices and a null
    /// address, so a confused page reads nothing rather than stray memory.
    #[test]
    fn chemistry_mesh_past_the_end_is_empty() {
        let h = chemistry_new(2);
        assert_eq!(chemistry_draw(h, 0, 100.0, 100.0), OK);
        let past = chemistry_mesh_count(h) as u32;
        assert!(chemistry_mesh_vertices_ptr(h, past).is_null());
        assert!(chemistry_mesh_indices_ptr(h, past).is_null());
        assert_eq!(chemistry_mesh_vertices_len(h, past), 0);
        assert_eq!(chemistry_mesh_indices_len(h, past), 0);
    }

    /// Bad numbers from the page are refused with a reason: a chart that
    /// does not exist, and time running backwards.
    #[test]
    fn chemistry_bad_parameters_are_refused() {
        let h = chemistry_new(1);
        assert_eq!(chemistry_draw(h, 2, 100.0, 100.0), ERR_PARAM);
        assert_eq!(last_error(), "chart must be 0 or 1");
        assert_eq!(chemistry_advance(h, -1.0), ERR_PARAM);
        assert_eq!(last_error(), "invalid parameter: seconds to advance");
    }

    /// The lamp switch reaches the scene: pulled away, the readouts say off.
    #[test]
    fn chemistry_set_lamp_switches_the_lamp() {
        let h = chemistry_new(0);
        assert_eq!(chemistry_set_lamp(h, 0), OK);
        let len = chemistry_readouts(h);
        let text = std::string::String::from_utf8(copy(chemistry_text_ptr(h), len)).unwrap();
        assert!(text.contains("\"lamp\":\"off\""));
    }

    /// A dead handle gives null addresses for every pointer export.
    #[test]
    fn chemistry_pointers_are_null_for_a_dead_handle() {
        assert!(chemistry_text_ptr(0).is_null());
        assert!(chemistry_commands_ptr(0).is_null());
        assert!(chemistry_labels_ptr(0).is_null());
    }

    fn readouts_text(h: u32) -> std::string::String {
        let len = chemistry_readouts(h);
        std::string::String::from_utf8(copy(chemistry_text_ptr(h), len)).unwrap()
    }

    /// The flames page's loop: build the door scene, run a second (200
    /// steps of 5 ms), draw all three charts, open the door, read the
    /// readouts and free it.
    #[test]
    fn chemistry_flame_exports_run_the_page_loop() {
        let h = chemistry_flame_new(1);
        assert_ne!(h, 0);
        assert_eq!(chemistry_advance(h, 1.0), 200);
        for chart in [0, 1, 2] {
            assert_eq!(chemistry_draw(h, chart, 400.0, 300.0), OK);
            assert!(chemistry_mesh_count(h) > 0);
        }
        assert!(readouts_text(h).contains("\"door\":\"shut\""));
        assert_eq!(chemistry_set_door(h, 1), OK);
        assert!(readouts_text(h).contains("\"door\":\"open\""));
        assert_eq!(chemistry_free(h), OK);
    }

    /// An unknown flame scene gives handle 0 and a reason.
    #[test]
    fn chemistry_flame_new_refuses_an_unknown_scene() {
        assert_eq!(chemistry_flame_new(3), 0);
        assert_eq!(last_error(), "flame scene must be 0, 1 or 2");
    }

    /// The lamp's wick turns to 1 and back, and a setting below the
    /// lowest that burns is refused with the engine's reason.
    #[test]
    fn chemistry_set_wick_turns_the_lamp() {
        let h = chemistry_flame_new(2);
        assert_eq!(chemistry_set_wick(h, 1.0), OK);
        assert!(readouts_text(h).contains("\"wick\":1.00"));
        assert_eq!(chemistry_set_wick(h, 0.0), ERR_PARAM);
        assert!(last_error().contains("wick setting"));
    }

    /// Each control belongs to one kind of scene: a letter has no door or
    /// wick and a candle no lamp switch, and each says so.
    #[test]
    fn chemistry_controls_refuse_the_wrong_scene() {
        let letter = chemistry_new(0);
        assert_eq!(chemistry_set_door(letter, 1), ERR_PARAM);
        assert_eq!(last_error(), "this scene has no door");
        assert_eq!(chemistry_set_wick(letter, 0.5), ERR_PARAM);
        assert_eq!(last_error(), "this scene has no wick");
        let candle = chemistry_flame_new(0);
        assert_eq!(chemistry_set_lamp(candle, 1), ERR_PARAM);
        assert_eq!(last_error(), "this scene has no lamp");
        assert_eq!(chemistry_set_lens(letter, 50.0, 10.0), ERR_PARAM);
        assert_eq!(last_error(), "this scene has no lens");
        assert_eq!(chemistry_set_lens(candle, 50.0, 10.0), OK);
        assert_eq!(chemistry_set_lens(0, 50.0, 10.0), ERR_HANDLE);
        assert_eq!(chemistry_set_door(0, 1), ERR_HANDLE);
    }

    /// `only` runs the control on the right scene and passes on its result;
    /// with no scene it refuses with the given reason and never runs it.
    #[test]
    fn only_runs_the_control_on_the_right_scene() {
        assert_eq!(only(Some(1), "no", |_| Ok(())), OK);
        let refused = only(Some(1), "no", |_| {
            Err(ChemistryError::InvalidParameter("wick setting"))
        });
        assert_eq!(refused, ERR_PARAM);
        let mut ran = false;
        assert_eq!(
            only(None::<u8>, "this scene has no door", |_| {
                ran = true;
                Ok(())
            }),
            ERR_PARAM
        );
        assert!(!ran);
        assert_eq!(last_error(), "this scene has no door");
    }
}
