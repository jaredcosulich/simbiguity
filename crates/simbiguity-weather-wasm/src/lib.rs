//! WebAssembly browser bridge for `simbiguity-weather`.
//!
//! Exposes three flat evaluation entry points (`weather_parcel_eval`,
//! `weather_night_eval`, `weather_jar_eval`) that write their outputs into a
//! reusable `f64` buffer read by JavaScript via a `Float64Array` view over
//! linear memory (`site/js/engines/weather.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

pub mod cloud_scene;
mod determinism;
pub mod eval;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::cloud_scene::CloudSceneView;

/// Reusable flat `f64` output buffer read by JS via `weather_out_ptr`.
static mut OUT_F64: Vec<f64> = Vec::new();
/// Last error message bytes read by JS via `weather_last_error_ptr`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn weather_error_str(err: &simbiguity_weather::WeatherError) -> &'static str {
    use simbiguity_weather::WeatherError;
    match err {
        WeatherError::InvalidParameter(_) => "invalid weather parameter",
        WeatherError::EmptyScript => "empty weather script",
        WeatherError::ScriptOutOfOrder(_) => "weather script keyframes out of order",
    }
}

unsafe fn fail(msg: impl Into<String>) -> u32 {
    LAST_ERR = msg.into();
    OUT_F64.clear();
    0
}

/// Browser ABI version spoken by this bridge (`weather_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/weather.js` on load.
#[no_mangle]
pub extern "C" fn weather_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn weather_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn weather_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn weather_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Evaluates a rising surface air parcel through an atmospheric sounding:
/// exact and Espy LCL, LFC, equilibrium level (cloud top), CAPE, CIN, and the
/// full vertical temperature/buoyancy profile.
///
/// Returns `1` on success, `0` on failure (check `weather_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn weather_parcel_eval(
    surface_temp_c: f64,
    surface_dew_point_c: f64,
    env_lapse_k_per_km: f64,
    cap_altitude_m: f64,
    cap_strength_c: f64,
    tropopause_m: f64,
) -> u32 {
    clear_err();
    match eval::eval_parcel(
        surface_temp_c,
        surface_dew_point_c,
        env_lapse_k_per_km,
        cap_altitude_m,
        cap_strength_c,
        tropopause_m,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}

/// Evaluates a nocturnal surface energy-balance night: cooling grass and air,
/// dew or frost accumulation, radiation-fog liquid water content, and
/// horizontal visibility through the night.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn weather_night_eval(
    initial_surface_c: f64,
    initial_air_c: f64,
    dew_point_c: f64,
    net_longwave: f64,
    cloud_cover: f64,
    wind_speed: f64,
    hours: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_night(
        initial_surface_c,
        initial_air_c,
        dew_point_c,
        net_longwave,
        cloud_cover,
        wind_speed,
        hours,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}

/// Evaluates the sealed-jar water cycle: evaporation by Magnus vapour pressure,
/// approach to saturation, and condensation onto a cooler lid.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn weather_jar_eval(
    water_temp_c: f64,
    air_temp_c: f64,
    lid_temp_c: f64,
    initial_rh: f64,
    minutes: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_jar(
        water_temp_c,
        air_temp_c,
        lid_temp_c,
        initial_rh,
        minutes,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(weather_error_str(&e)),
    }
}

unsafe fn scene_ref<'a>(handle: usize) -> Option<&'a CloudSceneView> {
    if handle == 0 {
        LAST_ERR = String::from("null cloud scene handle");
        return None;
    }
    Some(&*(handle as *const CloudSceneView))
}

unsafe fn scene_mut<'a>(handle: usize) -> Option<&'a mut CloudSceneView> {
    if handle == 0 {
        LAST_ERR = String::from("null cloud scene handle");
        return None;
    }
    Some(&mut *(handle as *mut CloudSceneView))
}

/// Allocates a 3D volumetric cloud & valley fog scene and returns its opaque handle (or `0` on error).
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_scene_new() -> usize {
    clear_err();
    match CloudSceneView::new() {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            LAST_ERR = String::from(weather_error_str(&e));
            0
        }
    }
}

/// Releases a 3D cloud scene allocated by [`weather_clouds_scene_new`].
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_scene_free(handle: usize) {
    if handle != 0 {
        let _ = Box::from_raw(handle as *mut CloudSceneView);
    }
}

/// Updates the 3D scene's volumetric `CloudLayer` from rising-parcel thermodynamics.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_set_parcel(
    handle: usize,
    surface_temp_c: f64,
    surface_dew_point_c: f64,
    env_lapse_k_per_km: f64,
    cap_altitude_m: f64,
    cap_strength_c: f64,
    tropopause_m: f64,
) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    match view.set_parcel(
        surface_temp_c,
        surface_dew_point_c,
        env_lapse_k_per_km,
        cap_altitude_m,
        cap_strength_c,
        tropopause_m,
    ) {
        Ok(()) => 0,
        Err(e) => {
            LAST_ERR = String::from(weather_error_str(&e));
            -1
        }
    }
}

/// Updates the 3D scene's valley radiation fog (`Medium::fog`) and dawn sky from nocturnal cooling outputs.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_set_night(
    handle: usize,
    air_temp_c: f64,
    surface_temp_c: f64,
    dew_point_c: f64,
    fog_lwc_g_per_m3: f64,
    cloud_cover: f64,
    inspect_hour: f64,
) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    view.set_night(
        air_temp_c,
        surface_temp_c,
        dew_point_c,
        fog_lwc_g_per_m3,
        cloud_cover,
        inspect_hour,
    );
    0
}

/// Advances cloud wind drift by `dt_s` seconds.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_tick(handle: usize, dt_s: f64) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    view.tick(dt_s);
    0
}

/// Orbits the 3D scene camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the 3D scene camera by multiplicative `factor`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_zoom(handle: usize, factor: f64) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Encodes one WebGL2 draw-command buffer frame for viewport `width × height` and returns word count (or `-1`).
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_render_frame(
    handle: usize,
    width: u32,
    height: u32,
) -> i32 {
    clear_err();
    let Some(view) = scene_mut(handle) else {
        return -1;
    };
    view.render_frame(width, height) as i32
}

/// Pointer to the encoded WebGL2 command buffer words from the most recent `weather_clouds_render_frame`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_commands_ptr(handle: usize) -> *const u32 {
    scene_ref(handle).map_or(core::ptr::null(), CloudSceneView::commands_ptr)
}

/// Number of static meshes in the 3D cloud scene.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_count(handle: usize) -> i32 {
    scene_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_vertices_len(handle: usize, id: u32) -> usize {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`[u, v, tx, ty, tz, sign]`).
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_surface_len(handle: usize, id: u32) -> usize {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_mesh_indices_len(handle: usize, id: u32) -> usize {
    scene_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the 3D cloud scene.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_count(handle: usize) -> i32 {
    scene_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_width(handle: usize, id: u32) -> u32 {
    scene_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_height(handle: usize, id: u32) -> u32 {
    scene_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_srgb(handle: usize, id: u32) -> i32 {
    scene_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel data of texture `id`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    scene_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel data of texture `id`.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_texture_pixels_len(handle: usize, id: u32) -> usize {
    scene_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Edge length (voxels per axis) of the 3D Perlin–Worley cloud noise volume.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_volume_size(handle: usize) -> u32 {
    scene_ref(handle).map_or(0, |v| v.cloud_volume.size)
}

/// Pointer to the R8 3D Perlin–Worley cloud noise volume data.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_volume_ptr(handle: usize) -> *const u8 {
    scene_ref(handle).map_or(core::ptr::null(), |v| v.cloud_volume.data.as_ptr())
}

/// Byte length of the 3D Perlin–Worley cloud noise volume data.
#[no_mangle]
pub unsafe extern "C" fn weather_clouds_volume_len(handle: usize) -> usize {
    scene_ref(handle).map_or(0, |v| v.cloud_volume.data.len())
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn weather_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn weather_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of 3D cloud scene `handle`'s
/// current atmospheric and camera state, or `0` for an invalid handle.
#[no_mangle]
pub unsafe extern "C" fn weather_fingerprint(handle: usize) -> u64 {
    let Some(view) = scene_ref(handle) else {
        return 0;
    };
    determinism::fingerprint_cloud_scene(view)
}
