//! WebAssembly browser bridge for [`simbiguity_surf`].
//!
//! Exports a flat C-ABI (`surf_*`) over shared linear memory for the
//! interactive 3D sunlit beach showcase (`site/demos/surf/`) and
//! native-vs-WASM bit-exact determinism checks (`surf_fingerprint`).
#![deny(missing_docs)]

#[cfg(test)]
mod boot_tests;
mod determinism;
mod geometry;
mod lighting;
mod markers;
mod noise;
mod presets;
mod readouts;
mod scene;
mod status;
mod tex_cache;
mod textures;
mod water_bake_prep;
mod water_kernels;
mod water_textures;

use std::boxed::Box;
use std::format;

pub use determinism::{surf_det_probe, surf_det_replay};
pub use presets::PresetKind;
pub use scene::SurfView;
pub use status::ABI_VERSION;
pub use textures::SURF_TEX_SIZE;

fn ptr_ref<'a>(handle: usize) -> Option<&'a SurfView> {
    if handle == 0 {
        status::set_error("null surf scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `surf_new` via `Box::into_raw`
    // and freed once by `surf_free`.
    Some(unsafe { &*(handle as *const SurfView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut SurfView> {
    if handle == 0 {
        status::set_error("null surf scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `surf_new` via `Box::into_raw`
    // and freed once by `surf_free`.
    Some(unsafe { &mut *(handle as *mut SurfView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn surf_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn surf_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn surf_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a coastal surf scene for `preset_code`
/// (`0 = spilling`, `1 = plunging`, `2 = rip`, `3 = longshore`).
#[no_mangle]
pub extern "C" fn surf_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        status::set_error(format!("unknown surf preset code {preset_code}"));
        return 0;
    };
    match SurfView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`surf_new`].
#[no_mangle]
pub extern "C" fn surf_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `surf_new`.
        let _ = unsafe { Box::from_raw(handle as *mut SurfView) };
    }
}

/// Advances the surf simulation by `dt` seconds.
#[no_mangle]
pub extern "C" fn surf_step(handle: usize, dt: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.step(dt);
    0
}

/// Updates offshore wave height (`m`), wave period (`s`), swell incidence angle
/// (`deg`), beach slope (`tan β`), and solar time (`hour`).
#[no_mangle]
pub extern "C" fn surf_set_params(
    handle: usize,
    offshore_height: f64,
    wave_period: f64,
    angle_deg: f64,
    beach_slope: f64,
    hour: f64,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_params(offshore_height, wave_period, angle_deg, beach_slope, hour) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets orbit camera spherical coordinates `(yaw, pitch, distance)`.
#[no_mangle]
pub extern "C" fn surf_set_camera(handle: usize, yaw: f64, pitch: f64, distance: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_camera(yaw, pitch, distance);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn surf_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn surf_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Injects fluorescent dye via 3D ray-pick through canvas pixel `(px, py)` on a
/// `width × height` viewport. Returns `1` on hit, `0` on miss, `-1` on error.
#[no_mangle]
pub extern "C" fn surf_drop_dye_at_pixel(
    handle: usize,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    i32::from(view.drop_dye_at_pixel(px, py, width, height))
}

/// Drops a Rhodamine WT dye patch into the active rip throat or surf zone.
#[no_mangle]
pub extern "C" fn surf_drop_dye_default(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.drop_dye_default();
    0
}

/// Clears all dye tracers from the surf zone.
#[no_mangle]
pub extern "C" fn surf_clear_dye(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.clear_dye();
    0
}

/// Returns the mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn surf_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, SurfView::mesh_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn surf_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, SurfView::fingerprint)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn surf_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn surf_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn surf_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn surf_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn surf_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn surf_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn surf_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn surf_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn surf_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn surf_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn surf_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Returns the per-texture revision counter for texture `id` (`0` on error).
#[no_mangle]
pub extern "C" fn surf_texture_version(handle: usize, id: u32) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.texture_version(id))
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn surf_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn surf_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
/// Returns the word count (or `-1` on error).
#[no_mangle]
pub extern "C" fn surf_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded WebGL2 command buffer words.
#[no_mangle]
pub extern "C" fn surf_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), SurfView::commands_ptr)
}

/// Refreshes and returns the byte length of the UTF-8 JSON readout buffer.
#[no_mangle]
pub extern "C" fn surf_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.text_len() as i32
}

/// Pointer to the UTF-8 JSON readout buffer.
#[no_mangle]
pub extern "C" fn surf_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), SurfView::text_ptr)
}

#[cfg(test)]
mod internal_tests {
    use super::*;
    use simbiguity_render::Scene;

    /// Verifies internal coastal geometry, lighting, markers, texture baking,
    /// presets, and fingerprinting helpers produce valid non-empty outputs.
    #[test]
    fn internal_scene_builders_and_textures_work() {
        let bed_rip = presets::build_bathymetry(PresetKind::Rip, 0.06);
        let bed_planar = presets::build_bathymetry(PresetKind::Spilling, 0.032);
        assert_eq!(bed_rip.len(), presets::GRID_W * presets::GRID_H);
        assert_eq!(bed_planar.len(), presets::GRID_W * presets::GRID_H);

        let (sim, hour) = presets::build_preset_surf(PresetKind::Rip).expect("rip preset");
        assert!(hour > 10.0);
        assert_ne!(readouts::compute_fingerprint(&sim), 0);

        let horizon = geometry::build_horizon_ocean_mesh();
        let beach = geometry::build_beach_mesh(&sim);
        let water = geometry::build_water_mesh(&sim);
        assert!(!horizon.indices.is_empty());
        assert!(!beach.vertices.is_empty());
        assert!(!water.vertices.is_empty());

        let mut buoys = markers::default_buoys(PresetKind::Rip);
        assert!(!buoys.is_empty());
        let before_x = buoys[0].x_m;
        markers::step_buoys(&sim, &mut buoys, 0.5);
        assert!(buoys[0].x_m.is_finite() && (buoys[0].x_m - before_x).abs() > 0.0);
        let buoy_pts = markers::build_buoy_offsets(&sim, &buoys);
        assert_eq!(buoy_pts.len(), buoys.len());
        let spray = markers::build_spray_offsets(&sim);
        assert!(spray.len() <= presets::GRID_W * presets::GRID_H);

        let mut scene = Scene::new();
        let tex = textures::create_surf_textures(&mut scene);
        let sun_dir = lighting::apply_coastal_lighting(&mut scene, hour, 1);
        assert!(sun_dir.y > 0.0);
        textures::bake_beach_textures(&mut scene, tex, &sim);
        water_textures::bake_water_textures(&mut scene, tex, &sim, sun_dir);
        assert!(scene.textures.iter().all(|t| !t.pixels.is_empty()));

        assert_eq!(surf_new(999), 0);
        assert!(surf_last_error_len() > 0 && !surf_last_error_ptr().is_null());
    }
}
