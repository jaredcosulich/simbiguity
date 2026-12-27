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

    /// Does action `which` (0–14, see [`Action::from_index`]): door, lock,
    /// drawer, lever, lamp, Atwood, sash, sash-break, tackle, crank gears,
    /// wind ratchet, release pawl, right key, wrong key, start clock.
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

    /// Jumps to preset `which` (0–15, see [`Preset::from_index`]).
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

    /// Readouts: slots 0–13 for room joints & ropes, and slots 14–27 for
    /// the clockwork bench (gear turns & ratio, ratchet clicks/slip/pawl/runback,
    /// five-lever lock bolt/thrown/blocker, and escapement ticks/interval/length);
    /// NaN past slot 27.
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
                7 => r.atwood_accel,
                8 => r.atwood_tension,
                9 => r.sash_cm,
                10 => r.sash_tension,
                11 => r.sash_parted,
                12 => r.tackle_tension,
                13 => r.tackle_cm,
                14 => r.gear_driver_turns,
                15 => r.gear_follower_turns,
                16 => r.gear_ratio,
                17 => r.ratchet_clicks,
                18 => r.ratchet_slip_mrad,
                19 => r.ratchet_pawl_engaged,
                20 => r.ratchet_released_rad,
                21 => r.lock_bolt_mm,
                22 => r.lock_thrown,
                23 => r.lock_blocked_lever,
                24 => r.lock_blocked_mm,
                25 => r.clock_ticks,
                26 => r.clock_interval_s,
                27 => r.clock_length_m,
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
            assert_eq!(physics_mech_act(h, 99), -2);
            assert_eq!(physics_mech_preset(h, 99), -2);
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

        /// The page uploads every mesh by reading it straight out of WASM
        /// memory: a pointer from `*_ptr` plus a length from `*_len`. This
        /// reads each mesh through those exports exactly as the page does
        /// and checks the floats and indices are the very ones the room's
        /// scene holds, that vertices come in whole (position, normal)
        /// groups of six, that triangles come in whole groups of three, and
        /// that every index names a vertex that exists, because an index
        /// past the end would make the GPU read garbage.
        #[test]
        fn mesh_buffers_read_through_pointers_match_the_scene() {
            let h = physics_mech_new();
            let count = physics_mech_mesh_count(h);
            let expected = with(h, Vec::new(), |s| s.scene().meshes.clone());
            assert!(count > 0);
            assert_eq!(count as usize, expected.len());
            for (i, mesh) in expected.iter().enumerate() {
                let i = i as u32;
                let v_len = physics_mech_mesh_vertices_len(h, i) as usize;
                let i_len = physics_mech_mesh_indices_len(h, i) as usize;
                assert_eq!(v_len, mesh.vertices.len());
                assert_eq!(i_len, mesh.indices.len());
                assert_eq!(v_len % 6, 0, "six floats per vertex");
                assert_eq!(i_len % 3, 0, "three corners per triangle");
                // SAFETY: the room is alive and not mutated while we read;
                // the pointer and length come from the same mesh.
                let verts = unsafe {
                    core::slice::from_raw_parts(physics_mech_mesh_vertices_ptr(h, i), v_len)
                };
                // SAFETY: as above, for the index buffer.
                let idx = unsafe {
                    core::slice::from_raw_parts(physics_mech_mesh_indices_ptr(h, i), i_len)
                };
                assert_eq!(verts, mesh.vertices.as_slice());
                assert_eq!(idx, mesh.indices.as_slice());
                let vertex_count = (v_len / 6) as u32;
                assert!(idx.iter().all(|&k| k < vertex_count));
            }
            physics_mech_free(h);
        }

        /// Asking for a mesh the room does not have, or asking a room that
        /// does not exist, gives a null pointer and a zero or error length,
        /// so the page never reads memory that belongs to something else.
        #[test]
        fn missing_meshes_and_handles_give_null_and_errors() {
            let h = physics_mech_new();
            let past = physics_mech_mesh_count(h) as u32;
            assert!(physics_mech_mesh_vertices_ptr(h, past).is_null());
            assert!(physics_mech_mesh_indices_ptr(h, past).is_null());
            assert_eq!(physics_mech_mesh_indices_len(h, past), 0);
            physics_mech_free(h);
            assert_eq!(physics_mech_mesh_count(h), ERR_HANDLE);
            assert_eq!(physics_mech_mesh_indices_len(h, 0), ERR_HANDLE);
            assert!(physics_mech_mesh_vertices_ptr(h, 0).is_null());
            assert!(physics_mech_mesh_indices_ptr(h, 0).is_null());
            assert_eq!(physics_mech_mesh_count(0), ERR_HANDLE);
        }

        /// Skipping frames saves battery, but only when nothing could have
        /// changed. A running room is never idle; once paused and drawn at
        /// a size it is idle at that size, but not at a new size (the
        /// canvas was resized, so the picture must be redrawn), and
        /// resuming makes it busy again. An unknown handle is an error.
        #[test]
        fn idle_only_when_paused_and_already_drawn_at_this_size() {
            let h = physics_mech_new();
            physics_mech_encode(h, 64, 40);
            assert_eq!(physics_mech_idle(h, 64, 40), 0, "running is never idle");
            assert_eq!(physics_mech_pause(h, 1), OK);
            assert_eq!(physics_mech_idle(h, 64, 40), 0, "not drawn since pausing");
            physics_mech_encode(h, 64, 40);
            assert_eq!(physics_mech_idle(h, 64, 40), 1);
            assert_eq!(physics_mech_idle(h, 80, 40), 0, "a resize must redraw");
            assert_eq!(physics_mech_pause(h, 0), OK);
            assert_eq!(physics_mech_idle(h, 64, 40), 0);
            physics_mech_free(h);
            assert_eq!(physics_mech_idle(h, 64, 40), ERR_HANDLE);
        }

        /// Clockwork presets (10–15) and actions (9–14) cross the bridge and
        /// populate readout slots 14–27, while slot 28 returns NaN.
        #[test]
        fn clockwork_actions_presets_and_readouts_cross_the_bridge() {
            let h = physics_mech_new();
            assert_eq!(physics_mech_preset(h, 10), OK);
            assert!((physics_mech_readout(h, 16) - 21.0 / 9.0).abs() < 1e-3);
            assert_eq!(physics_mech_preset(h, 11), OK);
            assert!(physics_mech_readout(h, 17) >= 15.0);
            assert_eq!(physics_mech_readout(h, 19), 1.0);
            assert_eq!(physics_mech_preset(h, 12), OK);
            assert_eq!(physics_mech_readout(h, 22), 0.0);
            assert_eq!(physics_mech_readout(h, 23), 3.0);
            assert_eq!(physics_mech_preset(h, 15), OK);
            assert_eq!(physics_mech_readout(h, 22), 1.0);
            assert!(physics_mech_readout(h, 27) > 0.99);
            assert!(physics_mech_readout(h, 28).is_nan());
            assert_eq!(physics_mech_act(h, 9), OK);
            assert_eq!(physics_mech_act(h, 14), OK);
            assert_eq!(physics_mech_free(h), OK);
        }
    }
}
