//! WebAssembly browser bridge for `simbiguity-rivers`.
//!
//! Exposes a flat C ABI for creating, stepping, and manipulating the four
//! shallow-water river presets (`valley`, `dam-break`, `weir`, `basin`),
//! reading their bed, depth, velocity, Froude, and summary arrays, and
//! encoding 3D PBR frames via `simbiguity-render` for `WebGL2Executor`.

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod determinism;
pub mod geometry;
mod ground;
pub mod scene;
pub mod scenes;
pub mod textures;

#[cfg(test)]
mod tests;

use alloc::string::String;

use scene::RiversView;
use scenes::{RiverScene, SceneKind};
use simbiguity_core::Simulation;
use simbiguity_rivers::RiversError;

/// Active 3D river view in WASM linear memory.
static mut VIEW: Option<RiversView> = None;
/// Last UTF-8 error message read by JS via `rivers_last_error_*`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn rivers_error_str(err: &RiversError) -> &'static str {
    match err {
        RiversError::InvalidGridDimensions { .. } => "invalid grid dimensions",
        RiversError::BedLengthMismatch { .. } => "bed slice length mismatch",
        RiversError::InvalidCellSize { .. } => "invalid cell size",
        RiversError::InvalidManningN { .. } => "Manning roughness n must be finite and >= 0",
        RiversError::ManningLengthMismatch { .. } => "Manning slice length mismatch",
        RiversError::NonFiniteBed { .. } => "bed elevation contains a non-finite value",
        RiversError::InvalidDepth { .. } => "water depth must be finite and >= 0",
        RiversError::InvalidRate { .. } => "rainfall or source rate is invalid",
        RiversError::RainLengthMismatch { .. } => "rain slice length mismatch",
        RiversError::CellOutOfBounds { .. } => "cell coordinate out of bounds",
        RiversError::InvalidTimeStep { .. } => "time step dt must be finite and >= 0",
    }
}

unsafe fn fail(msg: &'static str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

/// Browser ABI version spoken by this bridge (`rivers_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/rivers.js` on load.
#[no_mangle]
pub extern "C" fn rivers_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rivers_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rivers_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Creates a new interactive river scene preset (`0=valley, 1=dam-break, 2=weir, 3=basin`).
///
/// Returns `1` on success, `0` on failure (read `rivers_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn rivers_new(
    scene_code: u32,
    manning_n: f64,
    rain_mm_hr: f64,
    dam_broken: u32,
    weir_height: f64,
) -> u32 {
    clear_err();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        return fail("unknown river scene code");
    };
    match RiverScene::build(kind, manning_n, rain_mm_hr, dam_broken != 0, weir_height) {
        Ok(scene) => {
            VIEW = Some(RiversView::new(scene));
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Advances the active river scene by `steps` fixed steps of `dt` seconds.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_step(steps: u32, dt: f64) -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    match view.sim.step(steps, dt) {
        Ok(()) => {
            view.rebuild_visuals();
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Breaches the earthen dam in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_breach_dam() -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    match view.sim.breach_dam() {
        Ok(()) => {
            view.rebuild_visuals();
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Updates rainfall rate (mm/hr) in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_rain(rain_mm_hr: f64) -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    match view.sim.set_rain_mm_hr(rain_mm_hr) {
        Ok(()) => {
            view.rebuild_visuals();
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Raises or lowers the transverse weir crest (metres) in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_weir(weir_height: f64) -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    match view.sim.set_weir_height(weir_height) {
        Ok(()) => {
            view.rebuild_visuals();
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Updates uniform Manning roughness `n` in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_manning(manning_n: f64) -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    match view.sim.set_manning(manning_n) {
        Ok(()) => {
            view.rebuild_visuals();
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Switches the 3D water overlay (`0 = depth`, `1 = froude`).
#[no_mangle]
pub unsafe extern "C" fn rivers_set_overlay(froude_mode: u32) -> u32 {
    clear_err();
    let Some(view) = VIEW.as_mut() else {
        return fail("no active river scene");
    };
    view.set_overlay(froude_mode != 0);
    1
}

/// Grid width in cells of the active river scene, or `0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_width() -> u32 {
    VIEW.as_ref()
        .map_or(0, |v| v.sim.field.state().width() as u32)
}

/// Grid height in cells of the active river scene, or `0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_height() -> u32 {
    VIEW.as_ref()
        .map_or(0, |v| v.sim.field.state().height() as u32)
}

/// Cell spacing in metres of the active river scene, or `0.0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_cell_size() -> f64 {
    VIEW.as_ref()
        .map_or(0.0, |v| v.sim.field.state().cell_size())
}

/// Pointer to the row-major bed elevation buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_bed_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.field.state().bed().as_ptr())
}

/// Pointer to the row-major water depth buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_depth_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.field.state().depth().as_ptr())
}

/// Pointer to the row-major x-velocity buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_vx_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.vx.as_ptr())
}

/// Pointer to the row-major z-velocity buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_vz_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.vz.as_ptr())
}

/// Pointer to the row-major Froude number buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_froude_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.froude.as_ptr())
}

/// Pointer to the flat summary readouts array (`rivers_readouts_len()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_readouts_ptr() -> *const f64 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.sim.readouts.as_ptr())
}

/// Number of `f64` entries in the summary readouts array.
#[no_mangle]
pub unsafe extern "C" fn rivers_readouts_len() -> usize {
    VIEW.as_ref().map_or(0, |v| v.sim.readouts.len())
}

/// Encodes one 3D WebGL2 command buffer frame and returns its `u32` word length.
#[no_mangle]
pub unsafe extern "C" fn rivers_render_frame(width: u32, height: u32) -> u32 {
    VIEW.as_mut().map_or(0, |v| v.encode(width, height) as u32)
}

/// Pointer to the encoded `u32` draw-command buffer words.
#[no_mangle]
pub unsafe extern "C" fn rivers_commands_ptr() -> *const u32 {
    VIEW.as_ref()
        .map_or(core::ptr::null(), |v| v.cmds.words().as_ptr())
}

/// Sets the orbit camera yaw (rad), pitch (rad), and distance.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_camera(yaw: f64, pitch: f64, distance: f64) -> u32 {
    if let Some(v) = VIEW.as_mut() {
        v.camera.yaw = yaw;
        v.camera.pitch = pitch;
        v.camera.distance = distance;
        v.camera.clamp();
        1
    } else {
        0
    }
}

/// Orbits the 3D camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub unsafe extern "C" fn rivers_orbit(d_yaw: f64, d_pitch: f64) -> u32 {
    if let Some(v) = VIEW.as_mut() {
        v.camera.orbit(d_yaw, d_pitch);
        1
    } else {
        0
    }
}

/// Zooms the 3D camera by multiplicative `factor`.
#[no_mangle]
pub unsafe extern "C" fn rivers_zoom(factor: f64) -> u32 {
    if let Some(v) = VIEW.as_mut() {
        v.camera.zoom(factor);
        1
    } else {
        0
    }
}

/// Ray-picks screen pixel `(px, py)` inside a `width × height` viewport and
/// breaches the dam (in `dam-break`) or injects a local rain/flood pulse.
///
/// Returns `1` if the terrain was hit and modified, `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn rivers_click_terrain(px: f64, py: f64, width: f64, height: f64) -> u32 {
    VIEW.as_mut()
        .map_or(0, |v| u32::from(v.interact_screen(px, py, width, height)))
}

/// Monotonically increasing mesh/texture revision counter.
#[no_mangle]
pub unsafe extern "C" fn rivers_mesh_version() -> u32 {
    VIEW.as_ref().map_or(0, RiversView::mesh_version)
}

/// Bit-exact 64-bit FNV-1a state fingerprint for native-vs-WASM determinism.
#[no_mangle]
pub unsafe extern "C" fn rivers_fingerprint() -> u64 {
    VIEW.as_ref().map_or(0, RiversView::fingerprint)
}

/// Runs the canonical rivers determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn rivers_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical rivers determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn rivers_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Number of 3D meshes owned by the active river scene.
#[no_mangle]
pub extern "C" fn rivers_mesh_count() -> i32 {
    unsafe { VIEW.as_ref().map_or(0, |v| v.scene.meshes.len() as i32) }
}

/// Number of `f32` elements in mesh `mesh_id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_vertices_len(mesh_id: u32) -> i32 {
    unsafe {
        VIEW.as_ref().map_or(0, |v| {
            v.scene
                .meshes
                .get(mesh_id as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }
}

/// Pointer to mesh `mesh_id`'s interleaved `[px, py, pz, nx, ny, nz]` vertices.
#[no_mangle]
pub extern "C" fn rivers_mesh_vertices_ptr(mesh_id: u32) -> *const f32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.meshes.get(mesh_id as usize))
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    }
}

/// Number of `u32` elements in mesh `mesh_id`'s index buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_indices_len(mesh_id: u32) -> i32 {
    unsafe {
        VIEW.as_ref().map_or(0, |v| {
            v.scene
                .meshes
                .get(mesh_id as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }
}

/// Pointer to mesh `mesh_id`'s triangle index buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_indices_ptr(mesh_id: u32) -> *const u32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.meshes.get(mesh_id as usize))
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    }
}

/// Number of `f32` elements in mesh `mesh_id`'s surface attribute buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_surface_len(mesh_id: u32) -> i32 {
    unsafe {
        VIEW.as_ref().map_or(0, |v| {
            v.scene
                .meshes
                .get(mesh_id as usize)
                .map_or(0, |m| m.surface.len() as i32)
        })
    }
}

/// Pointer to mesh `mesh_id`'s `[u, v, tx, ty, tz, sign]` surface buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_surface_ptr(mesh_id: u32) -> *const f32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.meshes.get(mesh_id as usize))
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    }
}

/// Number of dynamic PBR textures owned by the active river scene.
#[no_mangle]
pub extern "C" fn rivers_texture_count() -> i32 {
    unsafe { VIEW.as_ref().map_or(0, |v| v.scene.textures.len() as i32) }
}

/// Width in pixels of texture `tex_id`.
#[no_mangle]
pub extern "C" fn rivers_texture_width(tex_id: u32) -> u32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.textures.get(tex_id as usize))
            .map_or(0, |t| t.width)
    }
}

/// Height in pixels of texture `tex_id`.
#[no_mangle]
pub extern "C" fn rivers_texture_height(tex_id: u32) -> u32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.textures.get(tex_id as usize))
            .map_or(0, |t| t.height)
    }
}

/// Returns `1` if texture `tex_id` is sRGB, `0` if linear, or `-1` if missing.
#[no_mangle]
pub extern "C" fn rivers_texture_srgb(tex_id: u32) -> i32 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.textures.get(tex_id as usize))
            .map_or(-1, |t| i32::from(t.srgb))
    }
}

/// Pointer to texture `tex_id`'s packed RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn rivers_texture_ptr(tex_id: u32) -> *const u8 {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.textures.get(tex_id as usize))
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    }
}

/// Byte length of texture `tex_id`'s packed RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn rivers_texture_len(tex_id: u32) -> usize {
    unsafe {
        VIEW.as_ref()
            .and_then(|v| v.scene.textures.get(tex_id as usize))
            .map_or(0, |t| t.pixels.len())
    }
}
