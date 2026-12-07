//! The Mechanisms demo's browser bridge: plain `extern "C"` functions over
//! [`Mechanisms`] handles. The room, its joints and every decision live in
//! [`simbiguity_physics_view::mechanisms`]; this file only moves numbers.

pub use simbiguity_physics_view::mechanisms::{Action, Mechanisms, Preset};

/// The handle-based C ABI for `site/demos/mechanisms`.
pub mod abi {
    use super::{Action, Mechanisms, Preset};
    use crate::status::{fail, ERR_HANDLE, OK};
    use std::cell::RefCell;
    use std::vec::Vec;

    thread_local! {
        static ROOMS: RefCell<Vec<Option<Mechanisms>>> = const { RefCell::new(Vec::new()) };
    }

    fn with<R>(h: u32, default: R, f: impl FnOnce(&mut Mechanisms) -> R) -> R {
        ROOMS.with(|v| {
            let mut v = v.borrow_mut();
            match v.get_mut((h as usize).wrapping_sub(1)) {
                Some(Some(s)) => f(s),
                _ => {
                    fail(ERR_HANDLE, "invalid mechanisms handle".into());
                    default
                }
            }
        })
    }

    /// A new room; 0 on failure.
    #[no_mangle]
    pub extern "C" fn physics_mech_new() -> u32 {
        match Mechanisms::new() {
            Ok(s) => ROOMS.with(|v| {
                let mut v = v.borrow_mut();
                v.push(Some(s));
                v.len() as u32
            }),
            Err(_) => {
                fail(-3, "could not build the mechanisms room".into());
                0
            }
        }
    }

    /// Advances by `real_dt` seconds of wall-clock time; returns the fixed
    /// steps run, or a negative status.
    #[no_mangle]
    pub extern "C" fn physics_mech_frame(h: u32, real_dt: f64) -> i32 {
        with(h, ERR_HANDLE, |s| match s.frame(real_dt) {
            Ok(n) => n as i32,
            Err(_) => fail(-3, "physics step failed".into()),
        })
    }

    /// Does action `which`: 0 push the door, 1 lock / solve the lock,
    /// 2 pull / push the drawer, 3 throw the lever, 4 bump the lamp.
    #[no_mangle]
    pub extern "C" fn physics_mech_act(h: u32, which: u32) -> i32 {
        with(h, ERR_HANDLE, |s| match Action::from_index(which) {
            Some(a) => {
                s.act(a);
                OK
            }
            None => fail(-2, "unknown action".into()),
        })
    }

    /// Jumps to preset `which` (see [`Preset`]): 0 start, 1 door closing,
    /// 2 locked and pushed, 3 unlocked and pushed, 4 drawer out, 5 lamp
    /// swinging.
    #[no_mangle]
    pub extern "C" fn physics_mech_preset(h: u32, which: u32) -> i32 {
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
    pub extern "C" fn physics_mech_pause(h: u32, on: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.set_paused(on != 0);
            OK
        })
    }

    /// `1` when the next frame at `width × height` would look the same as
    /// the last one ([`Mechanisms::idle`]), so the page can skip drawing.
    #[no_mangle]
    pub extern "C" fn physics_mech_idle(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| i32::from(s.idle(width, height)))
    }

    /// Readouts: `[time s, door °, locked 0/1, drawer cm, lever °, lamp °,
    /// bodies asleep]`; NaN past the end.
    #[no_mangle]
    pub extern "C" fn physics_mech_readout(h: u32, i: u32) -> f64 {
        with(h, f64::NAN, |s| {
            let r = s.readouts();
            match i {
                0 => r.time,
                1 => r.door_deg,
                2 => r.locked,
                3 => r.drawer_cm,
                4 => r.lever_deg,
                5 => r.lamp_deg,
                6 => r.sleeping,
                _ => f64::NAN,
            }
        })
    }

    /// Encodes a frame; returns its length in words (read from
    /// [`physics_mech_commands_ptr`]).
    #[no_mangle]
    pub extern "C" fn physics_mech_encode(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.encode(width, height).len() as i32)
    }

    /// The last encoded frame.
    #[no_mangle]
    pub extern "C" fn physics_mech_commands_ptr(h: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| s.commands().as_ptr())
    }

    /// Meshes to upload (by id).
    #[no_mangle]
    pub extern "C" fn physics_mech_mesh_count(h: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.scene().meshes.len() as i32)
    }

    /// Mesh `i`'s interleaved vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_mech_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
        with(h, core::ptr::null(), |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
        })
    }

    /// Length of mesh `i`'s vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_mech_mesh_vertices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }

    /// Mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_mech_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.indices.as_ptr())
        })
    }

    /// Length of mesh `i`'s indices.
    #[no_mangle]
    pub extern "C" fn physics_mech_mesh_indices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }

    /// Frees a room.
    #[no_mangle]
    pub extern "C" fn physics_mech_free(h: u32) -> i32 {
        ROOMS.with(
            |v| match v.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                Some(slot @ Some(_)) => {
                    *slot = None;
                    OK
                }
                _ => fail(ERR_HANDLE, "invalid mechanisms handle".into()),
            },
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The page's whole conversation with a room, natively: create it,
        /// bank one 60 Hz step, push the door, encode a frame, read the
        /// time back and free it.
        #[test]
        fn a_room_steps_acts_encodes_and_reads_out() {
            let h = physics_mech_new();
            assert_ne!(h, 0);
            assert_eq!(physics_mech_frame(h, 1.0 / 60.0), 1);
            assert_eq!(physics_mech_act(h, 0), OK);
            assert!(physics_mech_encode(h, 64, 40) > 0);
            assert!(!physics_mech_commands_ptr(h).is_null());
            assert!((physics_mech_readout(h, 0) - 1.0 / 60.0).abs() < 1e-12);
            assert!(physics_mech_readout(h, 99).is_nan());
            assert_eq!(physics_mech_free(h), OK);
        }

        /// Actions and presets reach the room: locking reads back as 1, a
        /// preset jumps to its moment, and numbers the room does not have
        /// are refused rather than guessed at.
        #[test]
        fn actions_and_presets_reach_the_room() {
            let h = physics_mech_new();
            assert_eq!(physics_mech_act(h, 1), OK);
            assert_eq!(physics_mech_readout(h, 2), 1.0);
            assert_eq!(physics_mech_preset(h, 4), OK);
            assert!(physics_mech_readout(h, 3) > 30.0);
            assert_eq!(physics_mech_act(h, 9), -2);
            assert_eq!(physics_mech_preset(h, 9), -2);
            assert_eq!(physics_mech_pause(h, 1), OK);
            assert_eq!(physics_mech_frame(h, 1.0), 0);
            physics_mech_free(h);
        }

        /// A freed handle is refused everywhere.
        #[test]
        fn freed_handles_are_refused() {
            let h = physics_mech_new();
            assert_eq!(physics_mech_free(h), OK);
            assert_eq!(physics_mech_free(h), ERR_HANDLE);
            assert_eq!(physics_mech_act(h, 0), ERR_HANDLE);
            assert!(physics_mech_commands_ptr(h).is_null());
            assert!(physics_mech_readout(h, 0).is_nan());
            assert_eq!(physics_mech_mesh_vertices_len(h, 0), ERR_HANDLE);
        }
    }
}
