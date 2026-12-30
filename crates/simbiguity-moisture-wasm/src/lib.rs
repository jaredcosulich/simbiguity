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
//! # simbiguity-moisture-wasm
//!
//! Hand-written browser bridge for [`simbiguity_moisture`]: plain `extern "C"`
//! exports over numbers, turning porous moisture and stain grids into dynamic
//! `wet_material` PBR albedo and roughness textures for the WebGL2 renderer.
//!
//! Every export is named `moisture_<rest>` and paired with
//! `site/js/engines/moisture.js` and `site/docs/browser-api.md`.

mod bake;
mod determinism;
mod diagnostics;
#[cfg(test)]
mod perf_tests;
mod presets;
pub mod scene;
mod srgb;
pub mod status;

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

pub use scene::{LiquidKind, MoistureView, SceneKind};
use status::{fail, ERR_HANDLE, ERR_INDEX, ERR_PARAM, OK};

/// Browser API version spoken by this bridge (`moisture_abi_version`).
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static SLOTS: RefCell<Vec<Option<MoistureView>>> = const { RefCell::new(Vec::new()) };
}

fn insert(view: MoistureView) -> u32 {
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

fn with_view<T>(h: u32, default: T, f: impl FnOnce(&mut MoistureView) -> T) -> T {
    if h == 0 {
        fail(ERR_HANDLE, "invalid moisture handle 0".to_string());
        return default;
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize).and_then(Option::as_mut) {
            Some(view) => f(view),
            None => {
                fail(ERR_HANDLE, "unknown or freed moisture handle".to_string());
                default
            }
        }
    })
}

/// Reports the browser API version spoken by this WASM bridge.
#[no_mangle]
pub extern "C" fn moisture_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 bytes of the last error message.
#[no_mangle]
pub extern "C" fn moisture_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last error message.
#[no_mangle]
pub extern "C" fn moisture_last_error_len() -> u32 {
    status::last_error_len()
}

/// Builds moisture scene `kind` (`0` paper, `1` cotton cloth, `2` window glass,
/// `3` damp plaster comparison) and returns its handle, or `0` on failure.
#[no_mangle]
pub extern "C" fn moisture_new(kind: u32) -> u32 {
    let Some(kind) = SceneKind::from_code(kind) else {
        fail(ERR_PARAM, "scene kind must be 0, 1, 2 or 3".to_string());
        return 0;
    };
    match MoistureView::new(kind) {
        Ok(view) => insert(view),
        Err(e) => {
            fail(ERR_PARAM, e.to_string());
            0
        }
    }
}

/// Frees moisture scene `h`.
#[no_mangle]
pub extern "C" fn moisture_free(h: u32) -> i32 {
    if h == 0 {
        return fail(ERR_HANDLE, "invalid moisture handle 0".to_string());
    }
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match slots.get_mut((h - 1) as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "unknown or freed moisture handle".to_string()),
        }
    })
}

/// Advances moisture scene `h` by `seconds` of simulated time and updates its
/// PBR wetness/stain textures; returns the number of engine substeps taken.
#[no_mangle]
pub extern "C" fn moisture_advance(h: u32, seconds: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.advance(seconds) {
        Ok(steps) => steps as i32,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Drips liquid `liquid_code` (`0` water, `1` tea, `2` coffee, `3` ink) onto
/// normalised sheet coordinates `(u, v)` (`0..=1`).
#[no_mangle]
pub extern "C" fn moisture_drip(h: u32, u: f64, v: f64, liquid_code: u32) -> i32 {
    let Some(liquid) = LiquidKind::from_code(liquid_code) else {
        return fail(ERR_PARAM, "liquid code must be 0, 1, 2 or 3".to_string());
    };
    with_view(h, ERR_HANDLE, |view| match view.drip_uv(u, v, liquid) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Casts a camera ray through viewport pixel `(px, py)` (`width × height`) and
/// drips `liquid_code` where the ray hits a sheet. Returns `1` on hit, `0` on
/// miss, or `< 0` on error.
#[no_mangle]
pub extern "C" fn moisture_drip_screen(
    h: u32,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
    liquid_code: u32,
) -> i32 {
    let Some(liquid) = LiquidKind::from_code(liquid_code) else {
        return fail(ERR_PARAM, "liquid code must be 0, 1, 2 or 3".to_string());
    };
    with_view(h, ERR_HANDLE, |view| {
        match view.drip_screen(px, py, width, height, liquid) {
            Ok(true) => 1,
            Ok(false) => 0,
            Err(e) => fail(ERR_PARAM, e.to_string()),
        }
    })
}

/// Updates the room air temperature (`temp_c`, °C) and relative humidity
/// (`rh`, `0..=1`) for moisture scene `h`.
#[no_mangle]
pub extern "C" fn moisture_set_air(h: u32, temp_c: f64, rh: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.set_air(temp_c, rh) {
        Ok(()) => OK,
        Err(e) => fail(ERR_PARAM, e.to_string()),
    })
}

/// Orbits the camera of moisture scene `h` by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn moisture_orbit(h: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.orbit(d_yaw, d_pitch);
        OK
    })
}

/// Zooms the camera of moisture scene `h` by `factor`.
#[no_mangle]
pub extern "C" fn moisture_zoom(h: u32, factor: f64) -> i32 {
    with_view(h, ERR_HANDLE, |v| {
        v.camera.zoom(factor);
        OK
    })
}

/// Number of static meshes in moisture scene `h`.
#[no_mangle]
pub extern "C" fn moisture_mesh_count(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.scene.meshes.len() as i32)
}

/// Pointer to interleaved `[px, py, pz, nx, ny, nz]` vertex floats of mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Float count of `vertices` for mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to `u32` triangle indices of mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Index count of mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to interleaved UV/tangent floats of mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_surface_ptr(h: u32, id: u32) -> *const f32 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
}

/// Float count of `surface` for mesh `id`.
#[no_mangle]
pub extern "C" fn moisture_mesh_surface_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.surface.len() as u32)
    })
}

/// Number of textures in moisture scene `h` (2 per sheet: albedo + metal/rough).
#[no_mangle]
pub extern "C" fn moisture_texture_count(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.scene.textures.len() as i32)
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn moisture_texture_width(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.width)
    })
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn moisture_texture_height(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.height)
    })
}

/// `1` if texture `id` stores sRGB colour, `0` if linear data, or `< 0` on error.
#[no_mangle]
pub extern "C" fn moisture_texture_srgb(h: u32, id: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| match v.scene.textures.get(id as usize) {
        Some(t) => i32::from(t.srgb),
        None => fail(ERR_INDEX, "texture id out of range".to_string()),
    })
}

/// Pointer to RGBA8 pixel bytes of texture `id`.
#[no_mangle]
pub extern "C" fn moisture_texture_pixels_ptr(h: u32, id: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
}

/// Byte length of RGBA8 pixels for texture `id`.
#[no_mangle]
pub extern "C" fn moisture_texture_pixels_len(h: u32, id: u32) -> u32 {
    with_view(h, 0, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.pixels.len() as u32)
    })
}

/// Encodes one 3D frame for viewport `width × height`; returns the draw-command
/// word count (or `< 0` on error).
#[no_mangle]
pub extern "C" fn moisture_encode(h: u32, width: u32, height: u32) -> i32 {
    if width == 0 || height == 0 {
        return fail(
            ERR_PARAM,
            "viewport width and height must be > 0".to_string(),
        );
    }
    with_view(h, ERR_HANDLE, |v| v.encode(width, height).len() as i32)
}

/// Pointer to the encoded `u32` draw-command words from [`moisture_encode`].
#[no_mangle]
pub extern "C" fn moisture_commands_ptr(h: u32) -> *const u32 {
    with_view(h, core::ptr::null(), |v| v.commands_ptr())
}

/// Writes the current JSON readouts into the text buffer and returns byte length.
#[no_mangle]
pub extern "C" fn moisture_readouts(h: u32) -> i32 {
    with_view(h, ERR_HANDLE, |v| v.format_readouts().len() as i32)
}

/// Pointer to the UTF-8 readout JSON written by [`moisture_readouts`].
#[no_mangle]
pub extern "C" fn moisture_text_ptr(h: u32) -> *const u8 {
    with_view(h, core::ptr::null(), |v| v.text_ptr())
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn moisture_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn moisture_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of moisture scene `h`, or `0`
/// for an invalid or freed handle.
#[no_mangle]
pub extern "C" fn moisture_fingerprint(h: u32) -> u64 {
    if h == 0 {
        return 0;
    }
    SLOTS.with(|slots| {
        let slots = slots.borrow();
        slots
            .get((h - 1) as usize)
            .and_then(Option::as_ref)
            .map_or(0, MoistureView::fingerprint)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ABI version matches ABI_VERSION and invalid handles or codes populate the error buffer.
    #[test]
    fn abi_version_and_invalid_handles_report_errors() {
        assert_eq!(moisture_abi_version(), ABI_VERSION);
        assert_eq!(moisture_new(99), 0);
        assert!(moisture_last_error_len() > 0);
        assert!(!moisture_last_error_ptr().is_null());
        assert!(status::last_error_len() > 0);
        assert!(!status::last_error_ptr().is_null());

        assert!(moisture_free(0) < 0);
        assert!(moisture_free(999_999) < 0);
        assert!(moisture_advance(0, 1.0) < 0);
        assert!(moisture_encode(0, 0, 100) < 0);
        assert!(moisture_drip(0, 0.5, 0.5, 99) < 0);
        assert!(moisture_drip_screen(0, 10.0, 10.0, 100.0, 100.0, 99) < 0);
    }

    /// Every scene preset (paper, cloth, glass, plaster) builds, steps, drips, encodes and frees cleanly.
    #[test]
    fn every_scene_preset_builds_advances_drips_and_encodes() {
        for code in 0..=3u32 {
            let h = moisture_new(code);
            assert!(h > 0, "scene {code} failed to build");
            assert!(moisture_mesh_count(h) >= 2);
            assert!(moisture_mesh_vertices_len(h, 0) > 0);
            assert!(!moisture_mesh_vertices_ptr(h, 0).is_null());
            assert!(moisture_mesh_indices_len(h, 0) > 0);
            assert!(!moisture_mesh_indices_ptr(h, 0).is_null());
            assert!(moisture_mesh_surface_len(h, 1) > 0);
            assert!(!moisture_mesh_surface_ptr(h, 1).is_null());

            let expected_tex = if code == 3 { 4 } else { 2 };
            assert_eq!(moisture_texture_count(h), expected_tex);
            assert_eq!(moisture_texture_width(h, 0), scene::GRID_SIZE as u32);
            assert_eq!(moisture_texture_height(h, 0), scene::GRID_SIZE as u32);
            assert_eq!(moisture_texture_srgb(h, 0), 1);
            assert_eq!(moisture_texture_srgb(h, 1), 0);
            assert!(moisture_texture_srgb(h, 99) < 0);
            assert_eq!(
                moisture_texture_pixels_len(h, 0),
                (scene::GRID_SIZE * scene::GRID_SIZE * 4) as u32
            );
            assert!(!moisture_texture_pixels_ptr(h, 0).is_null());

            assert!(moisture_advance(h, 10.0) >= 1);
            assert_eq!(moisture_drip(h, 0.4, 0.5, LiquidKind::Coffee as u32), 0);
            assert_eq!(moisture_set_air(h, 26.0, 0.35), 0);
            assert_eq!(moisture_orbit(h, 0.1, -0.05), 0);
            assert_eq!(moisture_zoom(h, 0.95), 0);

            let words = moisture_encode(h, 320, 240);
            assert!(words > 0);
            assert!(!moisture_commands_ptr(h).is_null());

            let json_len = moisture_readouts(h);
            assert!(json_len > 20);
            assert!(!moisture_text_ptr(h).is_null());

            assert_eq!(moisture_free(h), 0);
            assert!(moisture_free(h) < 0);
        }
    }

    /// Camera raycast hits the sheet centre, misses the far corner and rejects zero viewports.
    #[test]
    fn screen_raycast_hits_centre_and_misses_corner() {
        let mut view = MoistureView::new(SceneKind::Paper).unwrap();
        view.drip_uv(0.5, 0.5, LiquidKind::Tea).unwrap();
        view.set_air(24.0, 0.45).unwrap();
        assert!(!view.encode(320, 240).is_empty());
        assert!(!view.commands_ptr().is_null());
        assert!(!view.format_readouts().is_empty());
        assert!(!view.text_ptr().is_null());
        let hit = view
            .drip_screen(320.0, 240.0, 640.0, 480.0, LiquidKind::Ink)
            .unwrap();
        assert!(hit, "centre ray should hit the paper sheet");
        let miss = view
            .drip_screen(2.0, 2.0, 640.0, 480.0, LiquidKind::Ink)
            .unwrap();
        assert!(!miss, "far corner ray should miss the paper sheet");
        assert!(view
            .drip_screen(10.0, 10.0, 0.0, 480.0, LiquidKind::Water)
            .is_err());
    }

    /// Glass readouts report 0.000 uL absorbed and plaster readouts identify lime-plaster.
    #[test]
    fn glass_scene_reports_zero_absorbed_and_plaster_dries_warm_faster() {
        let mut glass = MoistureView::new(SceneKind::Glass).unwrap();
        glass.advance(10.0).unwrap();
        let json = std::str::from_utf8(glass.format_readouts()).unwrap();
        assert!(
            json.contains("\"absorbed_ul\":0.000"),
            "glass must keep zero absorbed water: {json}"
        );

        let mut plaster = MoistureView::new(SceneKind::Plaster).unwrap();
        plaster.advance(400.0).unwrap();
        let json = std::str::from_utf8(plaster.format_readouts()).unwrap();
        assert!(json.contains("\"scene\":\"plaster\""));
        assert!(json.contains("\"material\":\"lime-plaster\""));
    }

    /// SceneKind and LiquidKind map all valid codes to metadata and reject out-of-range codes.
    #[test]
    fn liquid_and_scene_kind_metadata_cover_all_variants() {
        for (code, slug) in [(0, "paper"), (1, "cloth"), (2, "glass"), (3, "plaster")] {
            let sk = SceneKind::from_code(code).unwrap();
            assert_eq!(sk.slug(), slug);
            assert!(!sk.material_id().is_empty());
        }
        assert!(SceneKind::from_code(4).is_none());

        for (code, name) in [(0, "Water"), (1, "Tea"), (2, "Coffee"), (3, "Ink")] {
            let lk = LiquidKind::from_code(code).unwrap();
            assert_eq!(lk.name(), name);
            assert!(lk.concentration() >= 0.0);
            assert!(lk.tint_rgb().iter().all(|&c| (0.0..=1.0).contains(&c)));
        }
        assert!(LiquidKind::from_code(4).is_none());
    }
}
