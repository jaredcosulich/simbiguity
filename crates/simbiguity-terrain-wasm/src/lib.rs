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
//! # simbiguity-terrain-wasm
//!
//! Hand-written browser bridge for [`simbiguity_terrain`]: `terrain_new`,
//! `terrain_step`, shallow-water storm stepping, height/flow/water/sediment/
//! layer/lake/river mask exports, and clipmap 3D frame encoding for the
//! landscape demo.
//!
//! Every export is named `terrain_<rest>` and paired with
//! `site/js/engines/terrain.js` and `site/docs/browser-api.md`.

mod clipmap_field;
mod determinism;
mod sky;
pub mod status;
mod steepness;
pub mod view;

use std::cell::RefCell;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;

use status::{fail, ERR_HANDLE, ERR_INDEX, ERR_PARAM, OK};
use view::{preset_from_u32, TerrainView, TerrainViewMode, TERRAIN_READOUT_COUNT};

/// Browser API version spoken by this bridge (`terrain_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<TerrainView>>> = const { RefCell::new(Vec::new()) };
}

fn insert(view: TerrainView) -> u32 {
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

fn with_view<T>(h: u32, default: T, f: impl FnOnce(&mut TerrainView) -> T) -> T {
    if h == 0 {
        fail(ERR_HANDLE, String::from("invalid terrain handle 0"));
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                fail(ERR_HANDLE, String::from("unknown or freed terrain handle"));
                default
            }
        }
    })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn terrain_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn terrain_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn terrain_last_error_len() -> usize {
    status::last_error_len()
}

/// Creates a new noisy uplifted plateau landscape of `size × size` cells from
/// `seed`, returning its handle (`>= 1`) or `0` on invalid size.
#[no_mangle]
pub extern "C" fn terrain_new(seed: u64, size: u32) -> u32 {
    terrain_new_preset(0, seed, size)
}

/// Creates a curated preset landscape (`0` = Plateau, `1` = Mesa,
/// `2` = LakeBasin, `3` = StormSlope) of `size × size` cells from `seed`.
#[no_mangle]
pub extern "C" fn terrain_new_preset(preset: u32, seed: u64, size: u32) -> u32 {
    match TerrainView::new(preset_from_u32(preset), seed, size as usize) {
        Ok(view) => insert(view),
        Err(e) => {
            fail(ERR_PARAM, std::format!("{e}"));
            0
        }
    }
}

/// Releases a terrain handle.
#[no_mangle]
pub extern "C" fn terrain_free(handle: u32) -> i32 {
    let Some(idx) = handle.checked_sub(1).map(|i| i as usize) else {
        return fail(ERR_HANDLE, String::from("invalid terrain handle"));
    };
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut(idx) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, String::from("unknown or freed terrain handle")),
        }
    })
}

/// Resets a terrain simulation back to its initial state and overlook camera.
#[no_mangle]
pub extern "C" fn terrain_reset(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.reset();
        OK
    })
}

/// Advances geological stream-power + hillslope + talus erosion by `years`.
#[no_mangle]
pub extern "C" fn terrain_step(handle: u32, years: f64) -> i32 {
    if !years.is_finite() || years < 0.0 {
        return fail(ERR_PARAM, String::from("years must be finite and >= 0"));
    }
    with_view(handle, ERR_HANDLE, |v| {
        v.step_geological(years);
        OK
    })
}

/// Advances shallow-water virtual-pipe storm gully erosion by `seconds`.
#[no_mangle]
pub extern "C" fn terrain_storm_step(handle: u32, seconds: f64) -> i32 {
    if !seconds.is_finite() || seconds < 0.0 {
        return fail(ERR_PARAM, String::from("seconds must be finite and >= 0"));
    }
    with_view(handle, ERR_HANDLE, |v| {
        v.step_storm(seconds);
        OK
    })
}

/// Sets the uniform tectonic uplift rate in `m/yr`.
#[no_mangle]
pub extern "C" fn terrain_set_uplift(handle: u32, uplift_m_per_yr: f64) -> i32 {
    if !uplift_m_per_yr.is_finite() || uplift_m_per_yr < 0.0 {
        return fail(ERR_PARAM, String::from("uplift must be finite and >= 0"));
    }
    with_view(handle, ERR_HANDLE, |v| {
        v.set_uplift(uplift_m_per_yr);
        OK
    })
}

/// Sets solar time (`hour` in `0..24`) and atmospheric `turbidity` (`1.7..=10`).
#[no_mangle]
pub extern "C" fn terrain_set_sky(handle: u32, hour: f64, turbidity: f64) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.set_sky(hour, turbidity);
        OK
    })
}

/// Switches camera viewpoint (`0` = Walk overlook, `1` = Fly high).
#[no_mangle]
pub extern "C" fn terrain_set_view(handle: u32, view_mode: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.set_view_mode(TerrainViewMode::from_u32(view_mode));
        OK
    })
}

/// Toggles the clipmap debug rings colour overlay (`0` = off, nonzero = on).
#[no_mangle]
pub extern "C" fn terrain_set_debug_rings(handle: u32, on: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.set_debug_rings(on != 0);
        OK
    })
}

/// Turns the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn terrain_look(handle: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.look(d_yaw, d_pitch);
        OK
    })
}

/// Moves the camera with `(forward, strafe)` in `-1..=1` over `dt` seconds.
#[no_mangle]
pub extern "C" fn terrain_move(handle: u32, forward: f64, strafe: f64, dt: f64) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.move_camera(forward, strafe, dt);
        OK
    })
}

/// Side length (`size`) of the `size × size` heightfield grid.
#[no_mangle]
pub extern "C" fn terrain_size(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.sim.state().width as i32)
}

/// Cumulative geological years elapsed.
#[no_mangle]
pub extern "C" fn terrain_years(handle: u32) -> f64 {
    with_view(handle, 0.0, |v| v.sim.state().elapsed_years)
}

/// Cumulative storm-mode seconds elapsed.
#[no_mangle]
pub extern "C" fn terrain_storm_seconds(handle: u32) -> f64 {
    with_view(handle, 0.0, |v| v.sim.state().elapsed_storm_seconds)
}

/// Deterministic 64-bit FNV-1a hash of the exact `f64` heightfield values.
#[no_mangle]
pub extern "C" fn terrain_hash(handle: u32) -> u64 {
    with_view(handle, 0, |v| v.sim.state().height_hash())
}

/// Number of cells (`size * size`) in every per-cell buffer.
#[no_mangle]
pub extern "C" fn terrain_heights_len(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.heights_f32.len() as i32)
}

/// Pointer to per-cell bedrock elevations (`f32`, metres).
#[no_mangle]
pub extern "C" fn terrain_heights_ptr(handle: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| v.heights_f32.as_ptr())
}

/// Pointer to per-cell normalized log-flow accumulation (`f32`, `0..=1`).
#[no_mangle]
pub extern "C" fn terrain_flow_ptr(handle: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| v.flow_f32.as_ptr())
}

/// Pointer to per-cell water depth (`f32`, metres).
#[no_mangle]
pub extern "C" fn terrain_water_ptr(handle: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| v.water_f32.as_ptr())
}

/// Pointer to per-cell suspended sediment (`f32`, metres).
#[no_mangle]
pub extern "C" fn terrain_sediment_ptr(handle: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| v.sediment_f32.as_ptr())
}

/// Pointer to per-cell exposed rock layer code (`u8`, `0..=4`).
#[no_mangle]
pub extern "C" fn terrain_layers_ptr(handle: u32) -> *const u8 {
    with_view(handle, core::ptr::null(), |v| v.layers_u8.as_ptr())
}

/// Pointer to per-cell lake mask (`u8`, `0..=255`).
#[no_mangle]
pub extern "C" fn terrain_lake_mask_ptr(handle: u32) -> *const u8 {
    with_view(handle, core::ptr::null(), |v| v.lake_mask_u8.as_ptr())
}

/// Pointer to per-cell river mask (`u8`, `0..=255`).
#[no_mangle]
pub extern "C" fn terrain_river_mask_ptr(handle: u32) -> *const u8 {
    with_view(handle, core::ptr::null(), |v| v.river_mask_u8.as_ptr())
}

/// Encodes one clipmap 3D frame into the command buffer and returns its word count.
#[no_mangle]
pub extern "C" fn terrain_encode(handle: u32, width: u32, height: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.encode(width, height) as i32)
}

/// Pointer to the encoded command buffer's `u32` words.
#[no_mangle]
pub extern "C" fn terrain_commands_ptr(handle: u32) -> *const u32 {
    with_view(handle, core::ptr::null(), |v| v.cmds.words().as_ptr())
}

/// Number of clipmap meshes registered in this terrain scene.
#[no_mangle]
pub extern "C" fn terrain_mesh_count(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| v.scene.meshes.len() as i32)
}

/// Float count of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn terrain_mesh_vertices_len(handle: u32, id: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.scene.meshes.get(id as usize).map_or_else(
            || fail(ERR_INDEX, String::from("mesh index out of range")),
            |m| m.vertices.len() as i32,
        )
    })
}

/// Pointer to mesh `id`'s interleaved position+normal floats.
#[no_mangle]
pub extern "C" fn terrain_mesh_vertices_ptr(handle: u32, id: u32) -> *const f32 {
    with_view(handle, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn terrain_mesh_indices_len(handle: u32, id: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.scene.meshes.get(id as usize).map_or_else(
            || fail(ERR_INDEX, String::from("mesh index out of range")),
            |m| m.indices.len() as i32,
        )
    })
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn terrain_mesh_indices_ptr(handle: u32, id: u32) -> *const u32 {
    with_view(handle, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Refreshes and returns the number of live terrain readouts (`18`).
#[no_mangle]
pub extern "C" fn terrain_readouts(handle: u32) -> i32 {
    with_view(handle, ERR_HANDLE, |v| {
        v.update_readouts();
        TERRAIN_READOUT_COUNT as i32
    })
}

/// Pointer to the terrain readouts `f64` array.
#[no_mangle]
pub extern "C" fn terrain_readouts_ptr(handle: u32) -> *const f64 {
    with_view(handle, core::ptr::null(), |v| v.readouts.as_ptr())
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn terrain_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn terrain_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of terrain handle `handle`'s
/// heightfield simulation state, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn terrain_fingerprint(handle: u32) -> u64 {
    if handle == 0 {
        return 0;
    }
    SLOTS.with(|slots| {
        let slots = slots.borrow();
        match slots.get((handle - 1) as usize).and_then(Option::as_ref) {
            Some(view) => determinism::fingerprint_sim(&view.sim),
            None => 0,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::compute_terrain_sky;

    /// Exercises the full C ABI handle lifecycle, mutators, clipmap frame
    /// encoding, readouts, reset, and invalid-handle / out-of-range error codes.
    #[test]
    fn terrain_c_abi_lifecycle_and_error_reporting() {
        assert_eq!(terrain_abi_version(), 1);
        // Invalid handle 0 reports error status and message.
        assert_eq!(terrain_step(0, 1000.0), ERR_HANDLE);
        assert!(terrain_last_error_len() > 0);
        assert!(!terrain_last_error_ptr().is_null());

        let h = terrain_new_preset(0, 42, 32);
        assert!(h > 0);
        assert_eq!(terrain_size(h), 32);
        assert_eq!(terrain_heights_len(h), 32 * 32);

        let hash_before = terrain_hash(h);
        assert_eq!(terrain_step(h, 250_000.0), OK);
        assert_ne!(terrain_hash(h), hash_before);
        assert!(terrain_years(h) >= 250_000.0);

        assert_eq!(terrain_set_uplift(h, 2e-4), OK);
        assert_eq!(terrain_set_sky(h, 17.5, 2.5), OK);
        assert_eq!(terrain_set_view(h, 0), OK);
        assert_eq!(terrain_set_debug_rings(h, 1), OK);
        assert_eq!(terrain_look(h, 0.1, -0.05), OK);
        assert_eq!(terrain_move(h, 1.0, 0.0, 0.05), OK);

        let words = terrain_encode(h, 320, 200);
        assert!(words > 0);
        assert!(!terrain_commands_ptr(h).is_null());

        assert_eq!(terrain_readouts(h), TERRAIN_READOUT_COUNT as i32);
        assert!(!terrain_readouts_ptr(h).is_null());
        assert!(terrain_mesh_count(h) > 0);
        assert!(terrain_mesh_vertices_len(h, 0) > 0);
        assert!(terrain_mesh_indices_len(h, 0) > 0);
        assert_eq!(terrain_mesh_vertices_len(h, 999), ERR_INDEX);

        assert_eq!(terrain_reset(h), OK);
        assert_eq!(terrain_years(h), 0.0);
        assert_eq!(terrain_free(h), OK);
        assert_eq!(terrain_free(h), ERR_HANDLE);
    }

    /// Verifies storm preset C ABI stepping and Preetham/Rayleigh sky lighting
    /// contrast between solar noon and sunset.
    #[test]
    fn storm_preset_and_sky_lighting_work() {
        let h = terrain_new_preset(3, 9, 24);
        assert!(h > 0);
        assert_eq!(terrain_storm_step(h, 10.0), OK);
        assert!(terrain_storm_seconds(h) >= 10.0);
        assert!(terrain_encode(h, 160, 100) > 0);
        assert_eq!(terrain_free(h), OK);

        let noon = compute_terrain_sky(12.0, 2.0);
        let sunset = compute_terrain_sky(17.75, 2.5);
        assert!(noon.sun_elevation_deg > sunset.sun_elevation_deg);
        assert!(noon.transmittance_4km[0] > noon.transmittance_4km[2]);
        assert!(noon.transmittance_10km_g > 0.0 && noon.transmittance_10km_g < 1.0);
    }

    /// Directly exercises `preset_from_u32` and all public `TerrainView`
    /// camera, sky, uplift, debug-ring, and readout methods.
    #[test]
    fn terrain_view_methods_and_preset_mapping() {
        assert_eq!(
            preset_from_u32(0),
            simbiguity_terrain::LandscapePreset::Plateau
        );
        assert_eq!(
            preset_from_u32(1),
            simbiguity_terrain::LandscapePreset::Mesa
        );
        assert_eq!(
            preset_from_u32(2),
            simbiguity_terrain::LandscapePreset::LakeBasin
        );
        assert_eq!(
            preset_from_u32(3),
            simbiguity_terrain::LandscapePreset::StormSlope
        );

        let mut tv = TerrainView::new(preset_from_u32(0), 42, 24).unwrap();
        tv.set_uplift(2.5e-4);
        tv.set_sky(15.0, 2.4);
        tv.set_view_mode(TerrainViewMode::Walk);
        tv.set_debug_rings(true);
        tv.move_camera(1.0, 0.5, 0.05);
        tv.reset_camera();
        tv.update_readouts();
        assert_eq!(tv.readouts[4], 15.0);
        assert!(tv.readouts[11] > 0.0);
    }

    /// Exercises `terrain_new` and all per-cell field and mesh buffer pointer
    /// C ABI exports on valid, out-of-range, and invalid handles.
    #[test]
    fn terrain_new_and_buffer_pointer_exports_work() {
        assert!(terrain_heights_ptr(0).is_null());
        assert!(terrain_flow_ptr(0).is_null());
        assert!(terrain_water_ptr(0).is_null());
        assert!(terrain_sediment_ptr(0).is_null());
        assert!(terrain_layers_ptr(0).is_null());
        assert!(terrain_lake_mask_ptr(0).is_null());
        assert!(terrain_river_mask_ptr(0).is_null());
        assert!(terrain_mesh_vertices_ptr(0, 0).is_null());
        assert!(terrain_mesh_indices_ptr(0, 0).is_null());

        let h = terrain_new(42, 16);
        assert!(h > 0);
        assert_eq!(terrain_size(h), 16);
        let cells = terrain_heights_len(h) as usize;
        assert_eq!(cells, 16 * 16);

        assert_eq!(terrain_step(h, 10_000.0), OK);
        assert!(terrain_encode(h, 160, 100) > 0);

        let heights_ptr = terrain_heights_ptr(h);
        let flow_ptr = terrain_flow_ptr(h);
        let water_ptr = terrain_water_ptr(h);
        let sediment_ptr = terrain_sediment_ptr(h);
        let layers_ptr = terrain_layers_ptr(h);
        let lake_ptr = terrain_lake_mask_ptr(h);
        let river_ptr = terrain_river_mask_ptr(h);
        assert!(!heights_ptr.is_null());
        assert!(!flow_ptr.is_null());
        assert!(!water_ptr.is_null());
        assert!(!sediment_ptr.is_null());
        assert!(!layers_ptr.is_null());
        assert!(!lake_ptr.is_null());
        assert!(!river_ptr.is_null());

        unsafe {
            let heights = core::slice::from_raw_parts(heights_ptr, cells);
            let flow = core::slice::from_raw_parts(flow_ptr, cells);
            let water = core::slice::from_raw_parts(water_ptr, cells);
            let sediment = core::slice::from_raw_parts(sediment_ptr, cells);
            let layers = core::slice::from_raw_parts(layers_ptr, cells);
            let lakes = core::slice::from_raw_parts(lake_ptr, cells);
            let rivers = core::slice::from_raw_parts(river_ptr, cells);
            assert!(heights.iter().all(|v| v.is_finite()));
            assert!(flow.iter().all(|v| v.is_finite()));
            assert!(water.iter().all(|v| v.is_finite()));
            assert!(sediment.iter().all(|v| v.is_finite()));
            assert!(layers.iter().all(|&l| l <= 4));
            assert_eq!(lakes.len(), cells);
            assert_eq!(rivers.len(), cells);
        }

        assert!(!terrain_mesh_vertices_ptr(h, 0).is_null());
        assert!(terrain_mesh_vertices_ptr(h, 999).is_null());
        assert!(!terrain_mesh_indices_ptr(h, 0).is_null());
        assert!(terrain_mesh_indices_ptr(h, 999).is_null());

        assert_eq!(terrain_free(h), OK);
    }

    /// On the curated Plateau preset evolved for 20 Myr with hillslope
    /// diffusion turned off, the bridge channel-steepness readout `k_s`
    /// (`readouts[16]`) matches the rock-and-uplift target `U/K`
    /// (`readouts[17]`) within 0.5%.
    #[test]
    fn plateau_steady_state_readout_matches_u_over_k() {
        let mut tv = TerrainView::new(preset_from_u32(0), 42, 32).unwrap();
        tv.sim.params_mut().diffusivity = 0.0;
        for _ in 0..10 {
            tv.step_geological(2_000_000.0);
        }
        tv.update_readouts();

        let ks = tv.readouts[16];
        let u_over_k = tv.readouts[17];
        assert!(
            ks > 0.0 && u_over_k > 0.0,
            "expected positive steepness readouts, got ({ks}, {u_over_k})"
        );
        let rel_err = (ks - u_over_k).abs() / u_over_k;
        assert!(
            rel_err <= 0.005,
            "plateau steady-state k_s={ks:.4} m differed from U/K={u_over_k:.4} m by {:.3}% (> 0.5%)",
            rel_err * 100.0
        );
    }
}
