//! The Hands demo's browser bridge: plain `extern "C"` functions over
//! [`Hands`] handles. The room, the hand and every decision live in
//! [`simbiguity_physics_view::hands`]; this file only moves numbers.

pub use simbiguity_physics_view::hands::{Hands, Preset};

/// The handle-based C ABI for `site/demos/hands`.
pub mod abi {
    use super::{Hands, Preset};
    use crate::status::{fail, ERR_HANDLE, OK};
    use std::cell::RefCell;
    use std::vec::Vec;

    thread_local! {
        static ROOMS: RefCell<Vec<Option<Hands>>> = const { RefCell::new(Vec::new()) };
    }

    fn with<R>(h: u32, default: R, f: impl FnOnce(&mut Hands) -> R) -> R {
        ROOMS.with(|v| {
            let mut v = v.borrow_mut();
            match v.get_mut((h as usize).wrapping_sub(1)) {
                Some(Some(s)) => f(s),
                _ => {
                    fail(ERR_HANDLE, "invalid hands handle".into());
                    default
                }
            }
        })
    }

    /// A new room; 0 on failure.
    #[no_mangle]
    pub extern "C" fn physics_hands_new() -> u32 {
        match Hands::new() {
            Ok(s) => ROOMS.with(|v| {
                let mut v = v.borrow_mut();
                v.push(Some(s));
                v.len() as u32
            }),
            Err(_) => {
                fail(-3, "could not build the hands room".into());
                0
            }
        }
    }

    /// Advances by `real_dt` seconds of wall-clock time; returns the fixed
    /// steps run, or a negative status.
    #[no_mangle]
    pub extern "C" fn physics_hands_frame(h: u32, real_dt: f64) -> i32 {
        with(h, ERR_HANDLE, |s| match s.frame(real_dt) {
            Ok(n) => n as i32,
            Err(_) => fail(-3, "physics step failed".into()),
        })
    }

    /// The pointer went down at pixel `(px, py)` of a `width × height`
    /// canvas: returns 1 + the index of the body taken hold of, or 0 for
    /// nothing movable (negative numbers are errors).
    #[no_mangle]
    pub extern "C" fn physics_hands_pointer_down(
        h: u32,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.pointer_down(px, py, width, height)
                .map_or(0, |b| b as i32 + 1)
        })
    }

    /// The pointer moved to `(px, py)`.
    #[no_mangle]
    pub extern "C" fn physics_hands_pointer_move(
        h: u32,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.pointer_move(px, py, width, height);
            OK
        })
    }

    /// The pointer came up: the hand lets go.
    #[no_mangle]
    pub extern "C" fn physics_hands_pointer_up(h: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.pointer_up();
            OK
        })
    }

    /// Moves the held point `delta` metres away from the eye (negative:
    /// toward it).
    #[no_mangle]
    pub extern "C" fn physics_hands_push(h: u32, delta: f64) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.push_pull(delta);
            OK
        })
    }

    /// Turns the hand `radians` about the line of sight.
    #[no_mangle]
    pub extern "C" fn physics_hands_tilt(h: u32, radians: f64) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.tilt(radians);
            OK
        })
    }

    /// Precision mode on (`on` non-zero) or off.
    #[no_mangle]
    pub extern "C" fn physics_hands_precision(h: u32, on: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.set_precision(on != 0);
            OK
        })
    }

    /// Jumps to preset `which` (see [`Preset`]): 0 start, 1 book lifted,
    /// 2 box tilted, 3 wardrobe too heavy, 4 wardrobe dragged, 5 door
    /// against its stop, 6 door pushed open, 7 drawer out, 8 pin in the
    /// keyhole.
    #[no_mangle]
    pub extern "C" fn physics_hands_preset(h: u32, which: u32) -> i32 {
        with(h, ERR_HANDLE, |s| match Preset::from_index(which) {
            Some(p) => match s.preset(p) {
                Ok(()) => OK,
                Err(_) => fail(-3, "physics step failed".into()),
            },
            None => fail(-2, "unknown preset".into()),
        })
    }

    /// Pauses (`on` non-zero) or resumes the simulation.
    #[no_mangle]
    pub extern "C" fn physics_hands_pause(h: u32, on: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.set_paused(on != 0);
            OK
        })
    }

    /// `1` when the next frame at `width × height` would look the same as
    /// the last one ([`Hands::idle`]), so the page can skip drawing.
    #[no_mangle]
    pub extern "C" fn physics_hands_idle(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| i32::from(s.idle(width, height)))
    }

    /// Readouts: `[time s, body held (−1 none), strain %, sag mm, book cm,
    /// marble cm, wardrobe lift mm, wardrobe dragged cm, door °, drawer
    /// cm, pin depth mm, precision 0/1, box tilt °, marble speed cm/s]`;
    /// NaN past the end.
    #[no_mangle]
    pub extern "C" fn physics_hands_readout(h: u32, i: u32) -> f64 {
        with(h, f64::NAN, |s| s.readouts().slot(i).unwrap_or(f64::NAN))
    }

    /// Encodes a frame; returns its length in words (read from
    /// [`physics_hands_commands_ptr`]).
    #[no_mangle]
    pub extern "C" fn physics_hands_encode(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.encode(width, height).len() as i32)
    }

    /// The last encoded frame.
    #[no_mangle]
    pub extern "C" fn physics_hands_commands_ptr(h: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| s.commands().as_ptr())
    }

    /// Meshes to upload (by id).
    #[no_mangle]
    pub extern "C" fn physics_hands_mesh_count(h: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.scene().meshes.len() as i32)
    }

    /// Mesh `i`'s interleaved vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_hands_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
        with(h, core::ptr::null(), |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
        })
    }

    /// Length of mesh `i`'s vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_hands_mesh_vertices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }

    /// Mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_hands_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.indices.as_ptr())
        })
    }

    /// Length of mesh `i`'s indices.
    #[no_mangle]
    pub extern "C" fn physics_hands_mesh_indices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }

    /// Frees a room.
    #[no_mangle]
    pub extern "C" fn physics_hands_free(h: u32) -> i32 {
        ROOMS.with(
            |v| match v.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                Some(slot @ Some(_)) => {
                    *slot = None;
                    OK
                }
                _ => fail(ERR_HANDLE, "invalid hands handle".into()),
            },
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The page's whole conversation with a room, natively: create it,
        /// bank one 60 Hz step, encode a frame, upload its meshes, read the
        /// time back and free it.
        #[test]
        fn a_room_steps_encodes_and_reads_out() {
            let h = physics_hands_new();
            assert_ne!(h, 0);
            assert_eq!(physics_hands_frame(h, 1.0 / 60.0), 1);
            assert!(physics_hands_encode(h, 64, 40) > 0);
            assert!(!physics_hands_commands_ptr(h).is_null());
            assert!(physics_hands_mesh_count(h) >= 2);
            assert!(physics_hands_mesh_vertices_len(h, 0) > 0);
            assert!(physics_hands_mesh_indices_len(h, 0) > 0);
            assert!(!physics_hands_mesh_vertices_ptr(h, 0).is_null());
            assert!(!physics_hands_mesh_indices_ptr(h, 0).is_null());
            assert_eq!(physics_hands_mesh_vertices_len(h, 99), 0);
            assert!(physics_hands_mesh_indices_ptr(h, 99).is_null());
            assert!((physics_hands_readout(h, 0) - 1.0 / 60.0).abs() < 1e-12);
            assert_eq!(physics_hands_readout(h, 1), -1.0, "nothing held");
            assert!(physics_hands_readout(h, 14).is_nan());
            assert_eq!(physics_hands_free(h), OK);
        }

        /// `pointer_down` answers 1 + the body taken hold of (so 0 can
        /// mean "nothing"), and the held readout agrees with it. Clicking
        /// the sky answers 0.
        #[test]
        fn pointer_down_returns_body_plus_one() {
            let h = physics_hands_new();
            assert_eq!(physics_hands_pointer_down(h, 400.0, 1.0, 800.0, 600.0), 0);
            let hit = (0..30)
                .flat_map(|j| (0..40).map(move |i| (i as f64 * 20.0, j as f64 * 20.0)))
                .map(|(x, y)| physics_hands_pointer_down(h, x, y, 800.0, 600.0))
                .find(|&r| r > 0)
                .expect("some body is in view");
            assert_eq!(physics_hands_readout(h, 1), f64::from(hit - 1));
            assert_eq!(
                physics_hands_pointer_move(h, 410.0, 300.0, 800.0, 600.0),
                OK
            );
            assert_eq!(physics_hands_push(h, 0.01), OK);
            assert_eq!(physics_hands_tilt(h, 0.1), OK);
            assert_eq!(physics_hands_pointer_up(h), OK);
            assert_eq!(physics_hands_free(h), OK);
        }

        /// Presets and switches reach the room: precision reads back as 1
        /// after a step, a preset jumps to its moment, pause makes a drawn
        /// frame idle, and an unknown preset is refused.
        #[test]
        fn presets_precision_and_pause_reach_the_room() {
            let h = physics_hands_new();
            assert_eq!(physics_hands_precision(h, 1), OK);
            assert_eq!(physics_hands_frame(h, 1.0 / 60.0), 1);
            assert_eq!(physics_hands_readout(h, 11), 1.0);
            assert_eq!(physics_hands_preset(h, 7), OK);
            assert!(physics_hands_readout(h, 9) > 25.0, "drawer pulled out");
            assert_eq!(physics_hands_preset(h, 9), -2);
            assert_eq!(physics_hands_pause(h, 1), OK);
            assert!(physics_hands_encode(h, 32, 32) > 0);
            assert_eq!(physics_hands_idle(h, 32, 32), 1);
            assert_eq!(physics_hands_free(h), OK);
        }

        /// A handle that was never issued, or was freed, is refused with
        /// ERR_HANDLE (or NaN / null for the reads), never a crash.
        #[test]
        fn bad_handles_are_refused() {
            let h = physics_hands_new();
            assert_eq!(physics_hands_free(h), OK);
            assert_eq!(physics_hands_free(h), ERR_HANDLE);
            assert_eq!(physics_hands_frame(h, 0.1), ERR_HANDLE);
            assert_eq!(
                physics_hands_pointer_down(0, 0.0, 0.0, 1.0, 1.0),
                ERR_HANDLE
            );
            assert!(physics_hands_readout(9999, 0).is_nan());
            assert!(physics_hands_commands_ptr(9999).is_null());
        }
    }
}
