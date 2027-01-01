//! Browser bridge for the Brittle Fracture ("Things that break") demo
//! (`physics_breakage_*` exports).
//!
//! All fracture physics, Voronoi meshing and rendering live in
//! [`simbiguity_physics_view::breakage`]; this module only ferries handles and
//! slices across the C ABI.

pub use simbiguity_physics_view::breakage::{
    Breakage, BreakageConfig, BreakagePreset, BreakageReadouts, FloorKind,
};

/// Handle-based C ABI for `site/demos/breakage`.
pub mod abi {
    use super::{Breakage, BreakageConfig, BreakagePreset, FloorKind};
    use crate::status::{fail, ERR_HANDLE, OK};
    use std::cell::RefCell;
    use std::vec::Vec;

    thread_local! {
        static DEMOS: RefCell<Vec<Option<Breakage>>> = const { RefCell::new(Vec::new()) };
    }

    #[inline(never)]
    fn with<R>(h: u32, default: R, f: &mut dyn FnMut(&mut Breakage) -> R) -> R {
        DEMOS.with(|v| {
            let mut v = v.borrow_mut();
            match v.get_mut((h as usize).wrapping_sub(1)) {
                Some(Some(s)) => f(s),
                _ => {
                    fail(ERR_HANDLE, "invalid breakage handle".into());
                    default
                }
            }
        })
    }

    #[inline(never)]
    fn insert_demo(result: Result<Breakage, simbiguity_physics::error::PhysicsError>) -> u32 {
        match result {
            Ok(s) => DEMOS.with(|v| {
                let mut v = v.borrow_mut();
                v.push(Some(s));
                v.len() as u32
            }),
            Err(_) => {
                fail(-3, "could not build breakage demo".into());
                0
            }
        }
    }

    /// Decodes raw C ABI sentinel arguments into a validated [`BreakageConfig`].
    pub(super) fn decode_boot_config(
        preset: u32,
        floor: i32,
        height_m: f64,
        seed: u32,
        steps: i32,
    ) -> Result<BreakageConfig, &'static str> {
        let preset = BreakagePreset::from_index(preset).ok_or("unknown breakage preset")?;
        let floor = if floor < 0 {
            None
        } else {
            Some(FloorKind::from_index(floor as u32).ok_or("unknown breakage floor")?)
        };
        let drop_height = if height_m.is_finite() && height_m >= 0.0 {
            Some(height_m)
        } else {
            None
        };
        let seed = if seed == 0 {
            None
        } else {
            Some(u64::from(seed))
        };
        let steps = if steps < 0 {
            None
        } else {
            Some(steps as usize)
        };
        Ok(BreakageConfig {
            preset,
            floor,
            drop_height,
            seed,
            steps,
        })
    }

    /// Creates a new Breakage demo session; returns `0` on failure.
    #[no_mangle]
    pub extern "C" fn physics_breakage_new() -> u32 {
        insert_demo(Breakage::new())
    }

    /// Creates a new Breakage demo session directly in the requested boot
    /// configuration (`preset` `0..=4`; `floor` `< 0` for preset default or
    /// `0..=2`; `height_m` `< 0` or `NaN` for default `0.75 m`; `seed` `0` for
    /// default `42`; `steps` `< 0` for preset showcase/default or `>= 0` to
    /// seek); returns `0` on failure.
    #[no_mangle]
    pub extern "C" fn physics_breakage_new_with(
        preset: u32,
        floor: i32,
        height_m: f64,
        seed: u32,
        steps: i32,
    ) -> u32 {
        match decode_boot_config(preset, floor, height_m, seed, steps) {
            Ok(config) => insert_demo(Breakage::with_config(config)),
            Err(msg) => {
                fail(-2, msg.into());
                0
            }
        }
    }

    /// Switches to preset `which` (`0..=4`); returns `0` on success.
    #[no_mangle]
    pub extern "C" fn physics_breakage_preset(h: u32, which: u32) -> i32 {
        with(
            h,
            ERR_HANDLE,
            &mut |s| match BreakagePreset::from_index(which) {
                Some(p) => match s.load_preset(p) {
                    Ok(()) => OK,
                    Err(_) => fail(-3, "breakage preset build failed".into()),
                },
                None => fail(-2, "unknown breakage preset".into()),
            },
        )
    }

    /// Sets the drop height in metres (`0.10..=2.50`) and re-drops.
    #[no_mangle]
    pub extern "C" fn physics_breakage_set_height(h: u32, height_m: f64) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match s.set_drop_height(height_m) {
            Ok(()) => OK,
            Err(_) => fail(-3, "breakage drop height failed".into()),
        })
    }

    /// Sets the floor material (`0` stone, `1` oak, `2` wool carpet) and re-drops.
    #[no_mangle]
    pub extern "C" fn physics_breakage_set_floor(h: u32, floor: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match FloorKind::from_index(floor) {
            Some(f) => match s.set_floor(f) {
                Ok(()) => OK,
                Err(_) => fail(-3, "breakage floor change failed".into()),
            },
            None => fail(-2, "unknown breakage floor".into()),
        })
    }

    /// Sets the Weibull/Voronoi seed and re-drops.
    #[no_mangle]
    pub extern "C" fn physics_breakage_set_seed(h: u32, seed: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match s.set_seed(u64::from(seed)) {
            Ok(()) => OK,
            Err(_) => fail(-3, "breakage seed reset failed".into()),
        })
    }

    /// Resets the current scene and starts dropping live from `t = 0`.
    #[no_mangle]
    pub extern "C" fn physics_breakage_drop(h: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match s.reset_live() {
            Ok(()) => OK,
            Err(_) => fail(-3, "breakage drop failed".into()),
        })
    }

    /// Seeks deterministically to `steps` fixed steps from `t = 0`.
    #[no_mangle]
    pub extern "C" fn physics_breakage_seek(h: u32, steps: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match s.seek_steps(steps as usize) {
            Ok(()) => OK,
            Err(_) => fail(-3, "breakage seek failed".into()),
        })
    }

    /// Advances by `real_dt` seconds of wall-clock time; returns steps run.
    #[no_mangle]
    pub extern "C" fn physics_breakage_frame(h: u32, real_dt: f64) -> i32 {
        with(h, ERR_HANDLE, &mut |s| match s.frame(real_dt) {
            Ok(n) => n as i32,
            Err(_) => fail(-3, "breakage step failed".into()),
        })
    }

    /// Pauses (`on != 0`) or resumes the simulation.
    #[no_mangle]
    pub extern "C" fn physics_breakage_pause(h: u32, on: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| {
            s.set_paused(on != 0);
            OK
        })
    }

    /// Orbits the demo camera by `(dyaw, dpitch)` radians.
    #[no_mangle]
    pub extern "C" fn physics_breakage_orbit(h: u32, dyaw: f64, dpitch: f64) -> i32 {
        with(h, ERR_HANDLE, &mut |s| {
            s.orbit(dyaw, dpitch);
            OK
        })
    }

    /// Zooms the demo camera by `factor`.
    #[no_mangle]
    pub extern "C" fn physics_breakage_zoom(h: u32, factor: f64) -> i32 {
        with(h, ERR_HANDLE, &mut |s| {
            s.zoom(factor);
            OK
        })
    }

    /// `1` when redrawing at `width × height` would repeat the last frame.
    #[no_mangle]
    pub extern "C" fn physics_breakage_idle(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| i32::from(s.idle(width, height)))
    }

    /// Indexed readout (`0..=10`); `NaN` past the end.
    #[no_mangle]
    pub extern "C" fn physics_breakage_readout(h: u32, i: u32) -> f64 {
        with(h, f64::NAN, &mut |s| {
            s.readouts().slot(i).unwrap_or(f64::NAN)
        })
    }

    /// Deterministic 64-bit state hash (low 32 bits).
    #[no_mangle]
    pub extern "C" fn physics_breakage_hash_lo(h: u32) -> u32 {
        with(h, 0, &mut |s| s.state_hash() as u32)
    }

    /// Deterministic 64-bit state hash (high 32 bits).
    #[no_mangle]
    pub extern "C" fn physics_breakage_hash_hi(h: u32) -> u32 {
        with(h, 0, &mut |s| (s.state_hash() >> 32) as u32)
    }

    /// Encodes a frame; returns its length in `u32` words.
    #[no_mangle]
    pub extern "C" fn physics_breakage_encode(h: u32, width: u32, height: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| s.encode(width, height).len() as i32)
    }

    /// Pointer to the last encoded frame command buffer.
    #[no_mangle]
    pub extern "C" fn physics_breakage_commands_ptr(h: u32) -> *const u32 {
        with(h, core::ptr::null(), &mut |s| s.commands().as_ptr())
    }

    /// Number of meshes in the current scene.
    #[no_mangle]
    pub extern "C" fn physics_breakage_mesh_count(h: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| s.scene.meshes.len() as i32)
    }

    /// Mesh `i`'s interleaved vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_breakage_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
        with(h, core::ptr::null(), &mut |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
        })
    }

    /// Length of mesh `i`'s vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_breakage_mesh_vertices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }

    /// Mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_breakage_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
        with(h, core::ptr::null(), &mut |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.indices.as_ptr())
        })
    }

    /// Length of mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_breakage_mesh_indices_len(h: u32, i: u32) -> i32 {
        with(h, ERR_HANDLE, &mut |s| {
            s.scene
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }

    /// Frees a Breakage demo handle.
    #[no_mangle]
    pub extern "C" fn physics_breakage_free(h: u32) -> i32 {
        DEMOS.with(
            |v| match v.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                Some(slot @ Some(_)) => {
                    *slot = None;
                    OK
                }
                _ => fail(ERR_HANDLE, "invalid breakage handle".into()),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::abi::*;
    use super::{Breakage, BreakagePreset};

    /// C ABI handle lifecycle, presets, floor/height/seed/seek/drop controls,
    /// readouts, encoding, deterministic 64-bit hash split, and error paths.
    #[test]
    fn breakage_abi_roundtrip_and_hash_match() {
        let h = physics_breakage_new();
        assert!(h > 0);
        assert_eq!(physics_breakage_preset(h, 0), 0);
        assert!(physics_breakage_mesh_count(h) >= 5);
        assert!(physics_breakage_mesh_vertices_len(h, 0) > 0);
        assert!(!physics_breakage_mesh_vertices_ptr(h, 0).is_null());
        assert!(physics_breakage_mesh_indices_len(h, 0) > 0);
        assert!(!physics_breakage_mesh_indices_ptr(h, 0).is_null());
        assert!(physics_breakage_encode(h, 320, 200) > 0);
        assert!(!physics_breakage_commands_ptr(h).is_null());
        assert_eq!(physics_breakage_idle(h, 320, 200), 1);

        let lo = u64::from(physics_breakage_hash_lo(h));
        let hi = u64::from(physics_breakage_hash_hi(h));
        let abi_hash = (hi << 32) | lo;
        let native = Breakage::new().unwrap();
        assert_eq!(abi_hash ^ native.state_hash(), 0);

        // Glass on stone broke into multiple shards.
        assert!(physics_breakage_readout(h, 8) > 1.0);
        assert!(physics_breakage_readout(h, 99).is_nan());

        // Glass on carpet survives intact.
        assert_eq!(physics_breakage_preset(h, 1), 0);
        assert_eq!(physics_breakage_readout(h, 8), 1.0);
        let mut native_carpet = Breakage::new().unwrap();
        native_carpet
            .load_preset(BreakagePreset::GlassOnCarpet)
            .unwrap();
        let carpet_hash =
            (u64::from(physics_breakage_hash_hi(h)) << 32) | u64::from(physics_breakage_hash_lo(h));
        assert_eq!(carpet_hash ^ native_carpet.state_hash(), 0);

        // Interactive controls and invalid inputs.
        assert_eq!(physics_breakage_preset(h, 4), 0);
        assert_eq!(physics_breakage_set_floor(h, 1), 0);
        assert_eq!(physics_breakage_set_height(h, 1.4), 0);
        assert_eq!(physics_breakage_set_seed(h, 77), 0);
        assert_eq!(physics_breakage_seek(h, 30), 0);
        assert_eq!(physics_breakage_drop(h), 0);
        assert_eq!(physics_breakage_orbit(h, 0.1, 0.1), 0);
        assert_eq!(physics_breakage_zoom(h, 1.05), 0);
        assert_eq!(physics_breakage_pause(h, 0), 0);
        assert!(physics_breakage_frame(h, 1.0 / 30.0) >= 1);

        assert_eq!(physics_breakage_preset(h, 99), -2);
        assert_eq!(physics_breakage_set_floor(h, 99), -2);
        assert_eq!(physics_breakage_free(h), 0);
        assert!(physics_breakage_free(h) < 0);
        assert!(physics_breakage_preset(0, 0) < 0);
    }

    /// `decode_boot_config` decodes default sentinels, explicit overrides,
    /// non-finite heights, zero seeds, and rejects unknown preset or floor
    /// indices with clear diagnostic messages.
    #[test]
    fn decode_boot_config_handles_sentinels_overrides_and_errors() {
        let def = decode_boot_config(0, -1, -1.0, 0, -1).expect("default config");
        assert_eq!(def.preset, BreakagePreset::GlassOnStone);
        assert_eq!(def.floor, None);
        assert_eq!(def.drop_height, None);
        assert_eq!(def.seed, None);
        assert_eq!(def.steps, None);

        let full = decode_boot_config(4, 1, 1.80, 77, 30).expect("full override");
        assert_eq!(full.preset, BreakagePreset::DropBench);
        assert_eq!(full.floor, Some(super::FloorKind::Oak));
        assert_eq!(full.drop_height, Some(1.80));
        assert_eq!(full.seed, Some(77));
        assert_eq!(full.steps, Some(30));

        let nan_h = decode_boot_config(1, -1, f64::NAN, 0, 0).expect("nan height");
        assert_eq!(nan_h.drop_height, None);
        assert_eq!(nan_h.steps, Some(0));

        assert_eq!(
            decode_boot_config(99, -1, -1.0, 0, -1),
            Err("unknown breakage preset")
        );
        assert_eq!(
            decode_boot_config(0, 99, -1.0, 0, -1),
            Err("unknown breakage floor")
        );
    }

    /// `physics_breakage_new_with` constructs a single-build session whose
    /// state hash, readouts, and encoded frame match the legacy `new` + setter
    /// sequence and returns handle `0` on invalid preset or floor indices.
    #[test]
    fn breakage_new_with_matches_legacy_and_rejects_invalid_inputs() {
        let h_fast = physics_breakage_new_with(4, 1, 1.4, 77, 30);
        assert!(h_fast > 0);
        let h_ref = physics_breakage_new();
        assert!(h_ref > 0);
        assert_eq!(physics_breakage_preset(h_ref, 4), 0);
        assert_eq!(physics_breakage_set_floor(h_ref, 1), 0);
        assert_eq!(physics_breakage_set_height(h_ref, 1.4), 0);
        assert_eq!(physics_breakage_set_seed(h_ref, 77), 0);
        assert_eq!(physics_breakage_seek(h_ref, 30), 0);

        assert_eq!(
            physics_breakage_hash_lo(h_fast),
            physics_breakage_hash_lo(h_ref)
        );
        assert_eq!(
            physics_breakage_hash_hi(h_fast),
            physics_breakage_hash_hi(h_ref)
        );
        for slot in 0..=10 {
            assert_eq!(
                physics_breakage_readout(h_fast, slot).to_bits(),
                physics_breakage_readout(h_ref, slot).to_bits()
            );
        }
        assert!(physics_breakage_encode(h_fast, 200, 150) > 0);
        assert_eq!(physics_breakage_free(h_fast), 0);
        assert_eq!(physics_breakage_free(h_ref), 0);

        // Same-floor boot also emits identical command buffer length.
        let h_same_fast = physics_breakage_new_with(0, -1, -1.0, 0, -1);
        let h_same_ref = physics_breakage_new();
        assert_eq!(
            physics_breakage_encode(h_same_fast, 200, 150),
            physics_breakage_encode(h_same_ref, 200, 150)
        );
        assert_eq!(physics_breakage_free(h_same_fast), 0);
        assert_eq!(physics_breakage_free(h_same_ref), 0);

        assert_eq!(physics_breakage_new_with(99, -1, -1.0, 0, -1), 0);
        assert_eq!(physics_breakage_new_with(0, 99, -1.0, 0, -1), 0);
    }
}
