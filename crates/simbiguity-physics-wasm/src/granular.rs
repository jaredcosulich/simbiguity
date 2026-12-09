//! Browser bridge for the Granular Materials demo (`physics_granular_*` exports).
//!
//! All granular XPBD physics, deformable height-field and 3D scene building
//! live in [`simbiguity_physics_view::granular`]; this module only ferries
//! handles and memory pointers across the C ABI.

pub use simbiguity_physics_view::granular::{
    GranularDemo, GranularMaterialKind, GranularPreset, GranularReadouts,
};

/// Handle-based C ABI for `site/demos/granular`.
pub mod abi {
    use super::{GranularDemo, GranularMaterialKind, GranularPreset};
    use crate::status::{fail, ERR_HANDLE, OK};
    use std::cell::RefCell;
    use std::vec::Vec;

    thread_local! {
        static DEMOS: RefCell<Vec<Option<GranularDemo>>> = const { RefCell::new(Vec::new()) };
    }

    fn with<R>(h: u32, default: R, f: impl FnOnce(&mut GranularDemo) -> R) -> R {
        DEMOS.with(|v| {
            let mut v = v.borrow_mut();
            match v.get_mut((h as usize).wrapping_sub(1)) {
                Some(Some(s)) => f(s),
                _ => {
                    fail(ERR_HANDLE, "invalid granular handle".into());
                    default
                }
            }
        })
    }

    /// Creates a new Granular Materials demo session; returns `0` on failure.
    #[no_mangle]
    pub extern "C" fn physics_granular_new() -> u32 {
        match GranularDemo::new() {
            Ok(s) => DEMOS.with(|v| {
                let mut v = v.borrow_mut();
                v.push(Some(s));
                v.len() as u32
            }),
            Err(_) => {
                fail(-3, "could not build granular demo".into());
                0
            }
        }
    }

    /// Switches to preset `which` (`0..=4`); returns `0` on success.
    #[no_mangle]
    pub extern "C" fn physics_granular_preset(h: u32, which: u32) -> i32 {
        with(h, ERR_HANDLE, |s| match GranularPreset::from_index(which) {
            Some(p) => match s.load_preset(p) {
                Ok(()) => OK,
                Err(_) => fail(-3, "granular preset build failed".into()),
            },
            None => fail(-2, "unknown granular preset".into()),
        })
    }

    /// Switches the granular material (`0..=4`: dry sand, wet sand, gravel, sugar, soil).
    #[no_mangle]
    pub extern "C" fn physics_granular_set_material(h: u32, mat: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            match GranularMaterialKind::from_index(mat) {
                Some(m) => match s.set_material(m) {
                    Ok(()) => OK,
                    Err(_) => fail(-3, "granular material change failed".into()),
                },
                None => fail(-2, "unknown granular material".into()),
            }
        })
    }

    /// Sets live moisture (`0..=1`) without restarting the scene.
    #[no_mangle]
    pub extern "C" fn physics_granular_set_moisture(h: u32, moisture: f64) -> i32 {
        with(h, ERR_HANDLE, |s| match s.set_moisture(moisture) {
            Ok(()) => OK,
            Err(_) => fail(-2, "invalid granular moisture".into()),
        })
    }

    /// Sets interactive walking wish `(fx, fz)` for the Beach Walk preset.
    #[no_mangle]
    pub extern "C" fn physics_granular_walk(h: u32, fx: f64, fz: f64) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.set_walk(fx, fz);
            OK
        })
    }

    /// Restarts the current preset live from `t = 0`.
    #[no_mangle]
    pub extern "C" fn physics_granular_reset(h: u32) -> i32 {
        with(h, ERR_HANDLE, |s| match s.reset_live() {
            Ok(()) => OK,
            Err(_) => fail(-3, "granular reset failed".into()),
        })
    }

    /// Deterministically seeks to `steps` fixed steps from `t = 0`.
    #[no_mangle]
    pub extern "C" fn physics_granular_seek(h: u32, steps: u32) -> i32 {
        with(h, ERR_HANDLE, |s| match s.seek_steps(steps as usize) {
            Ok(()) => OK,
            Err(_) => fail(-3, "granular seek failed".into()),
        })
    }

    /// Advances by `real_dt` seconds of wall-clock time; returns steps run.
    #[no_mangle]
    pub extern "C" fn physics_granular_frame(h: u32, real_dt: f64) -> i32 {
        with(h, ERR_HANDLE, |s| match s.frame(real_dt) {
            Ok(n) => n as i32,
            Err(_) => fail(-3, "granular step failed".into()),
        })
    }

    /// Pauses (`on != 0`) or resumes the simulation.
    #[no_mangle]
    pub extern "C" fn physics_granular_pause(h: u32, on: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.set_paused(on != 0);
            OK
        })
    }

    /// Orbits the demo camera by `(dyaw, dpitch)` radians.
    #[no_mangle]
    pub extern "C" fn physics_granular_orbit(h: u32, dyaw: f64, dpitch: f64) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.orbit(dyaw, dpitch);
            OK
        })
    }

    /// Zooms the demo camera by `factor`.
    #[no_mangle]
    pub extern "C" fn physics_granular_zoom(h: u32, factor: f64) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.zoom(factor);
            OK
        })
    }

    /// `1` when redrawing at `width × height` would repeat the last frame.
    #[no_mangle]
    pub extern "C" fn physics_granular_idle(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| i32::from(s.is_idle(width, height)))
    }

    /// Indexed readout (`0..=11`); `NaN` past the end.
    #[no_mangle]
    pub extern "C" fn physics_granular_readout(h: u32, i: u32) -> f64 {
        with(h, f64::NAN, |s| {
            if i <= 11 {
                s.readouts().get(i)
            } else {
                f64::NAN
            }
        })
    }

    /// Deterministic 64-bit state hash (low 32 bits).
    #[no_mangle]
    pub extern "C" fn physics_granular_hash_lo(h: u32) -> u32 {
        with(h, 0, |s| s.state_hash() as u32)
    }

    /// Deterministic 64-bit state hash (high 32 bits).
    #[no_mangle]
    pub extern "C" fn physics_granular_hash_hi(h: u32) -> u32 {
        with(h, 0, |s| (s.state_hash() >> 32) as u32)
    }

    /// Encodes a frame; returns its length in `u32` words.
    #[no_mangle]
    pub extern "C" fn physics_granular_encode(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.encode(width, height).len() as i32)
    }

    /// Pointer to the last encoded frame command buffer.
    #[no_mangle]
    pub extern "C" fn physics_granular_commands_ptr(h: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| s.commands().as_ptr())
    }

    /// Number of meshes in the current scene.
    #[no_mangle]
    pub extern "C" fn physics_granular_mesh_count(h: u32) -> i32 {
        with(h, ERR_HANDLE, |s| s.scene.meshes.len() as i32)
    }

    /// Mesh `i`'s interleaved vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_granular_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
        with(h, core::ptr::null(), |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
        })
    }

    /// Length of mesh `i`'s vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_granular_mesh_vertices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }

    /// Mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_granular_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
        with(h, core::ptr::null(), |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.indices.as_ptr())
        })
    }

    /// Length of mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_granular_mesh_indices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }

    /// Frees a Granular Materials demo handle.
    #[no_mangle]
    pub extern "C" fn physics_granular_free(h: u32) -> i32 {
        DEMOS.with(
            |v| match v.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                Some(slot @ Some(_)) => {
                    *slot = None;
                    OK
                }
                _ => fail(ERR_HANDLE, "invalid granular handle".into()),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::abi::*;
    use super::{GranularDemo, GranularPreset};

    /// C ABI handle lifecycle, presets, material/moisture/walk/seek/reset controls,
    /// readouts, frame encoding, deterministic 64-bit hash match, and error paths.
    #[test]
    fn granular_abi_roundtrip_and_hash_match() {
        let h = physics_granular_new();
        assert!(h > 0);
        assert_eq!(physics_granular_preset(h, 0), 0);
        assert!(physics_granular_mesh_count(h) >= 4);
        assert!(physics_granular_mesh_vertices_len(h, 0) > 0);
        assert!(!physics_granular_mesh_vertices_ptr(h, 0).is_null());
        assert!(physics_granular_mesh_indices_len(h, 0) > 0);
        assert!(!physics_granular_mesh_indices_ptr(h, 0).is_null());
        assert!(physics_granular_encode(h, 320, 200) > 0);
        assert!(!physics_granular_commands_ptr(h).is_null());
        assert!(physics_granular_encode(h, 320, 200) > 0);
        assert_eq!(physics_granular_idle(h, 320, 200), 1);

        let lo = u64::from(physics_granular_hash_lo(h));
        let hi = u64::from(physics_granular_hash_hi(h));
        let abi_hash = (hi << 32) | lo;
        let native = GranularDemo::new().unwrap();
        assert_eq!(abi_hash ^ native.state_hash(), 0);
        assert!(physics_granular_readout(h, 3) > 100.0);
        assert!(physics_granular_readout(h, 99).is_nan());

        // Beach Walk preset produces volume-conserving footprints and matching hash.
        assert_eq!(physics_granular_preset(h, 3), 0);
        let mut native_beach = GranularDemo::new().unwrap();
        native_beach.load_preset(GranularPreset::BeachWalk).unwrap();
        let beach_hash =
            (u64::from(physics_granular_hash_hi(h)) << 32) | u64::from(physics_granular_hash_lo(h));
        assert_eq!(beach_hash ^ native_beach.state_hash(), 0);
        assert!(physics_granular_readout(h, 10) > 0.0);
        assert!(physics_granular_readout(h, 11) <= 1e-9);

        // Interactive controls and error paths.
        assert_eq!(physics_granular_set_material(h, 2), 0);
        assert_eq!(physics_granular_set_moisture(h, 0.35), 0);
        assert_eq!(physics_granular_walk(h, 1.0, 0.0), 0);
        assert_eq!(physics_granular_reset(h), 0);
        assert_eq!(physics_granular_seek(h, 5), 0);
        assert_eq!(physics_granular_orbit(h, 0.1, 0.1), 0);
        assert_eq!(physics_granular_zoom(h, 1.05), 0);
        assert_eq!(physics_granular_pause(h, 0), 0);
        assert!(physics_granular_frame(h, 1.0 / 30.0) >= 1);

        assert_eq!(physics_granular_preset(h, 99), -2);
        assert_eq!(physics_granular_set_material(h, 99), -2);
        assert_eq!(physics_granular_set_moisture(h, 2.0), 0);
        assert_eq!(physics_granular_set_moisture(h, f64::NAN), -2);
        assert_eq!(physics_granular_free(h), 0);
        assert!(physics_granular_free(h) < 0);
        assert!(physics_granular_preset(0, 0) < 0);
    }
}
