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
//! # simbiguity-render-wasm
//!
//! A hand-written bridge from JavaScript to simbiguity's renderer: the 3D
//! scene demos (materials, gallery, imported models, camera, shadows, sun, light in the air,
//! night vision).
//! Same style as `simbiguity-circuits-wasm`: plain `extern "C"` functions
//! over numbers, opaque `u32` handles, status codes, and shared linear
//! memory for bulk data.
//!
//! This bridge knows nothing about circuits, physics or any other engine.
//! An engine seen in 3D gets its exports from its own bridge (the 3D
//! circuit view's `c3d_*` exports live in `simbiguity-circuits-view-wasm`),
//! so the renderer never depends on what it draws.
//!
//! **The contract.**
//! - Every export starts with the engine name `render_`, then the demo:
//!   (`render_materials_`, `render_gallery_`, `render_model_`,
//!   `render_camera_`, `render_shadows_`, `render_sun_`, `render_air_`,
//!   `render_weather_`, `render_night_`, `render_indirect_`):
//!   `*_new` returns a handle (never `0`), `*_encode(h, w, h)` returns the
//!   word count of a draw-command buffer at `*_commands_ptr` (layout:
//!   `simbiguity_render::commands`), which `site/js/webgl2-executor.js`
//!   replays.
//! - Calls that can fail return `i32 < 0` with a message at
//!   `render_last_error_ptr()/render_last_error_len()`.
//! - `render_abi_version()` reports the API version
//!   ([`status::ABI_VERSION`]) so JavaScript can check it first.

pub mod aging_scene;
pub mod air;
pub mod air_scene;
pub mod camera;
pub mod camera_scene;
mod camera_view;
mod determinism;
pub mod flagship;
mod flagship_assets;
mod flagship_controls;
pub mod flagship_scene;
pub mod gallery;
pub mod gallery_scene;
pub mod glass_scenes;
pub mod indirect;
pub mod indirect_gi;
pub mod indirect_scene;
pub mod indirect_sofa;
pub mod landscape;
pub mod landscape_fields;
mod landscape_moisture;
mod landscape_presets;
mod landscape_rocks;
mod landscape_rocks_scatter;
pub mod landscape_scene;
pub mod lighting_scenes;
pub mod materials;
mod materials_camera;
pub mod materials_scene;
pub mod metal_scenes;
pub mod models;
mod models_material;
pub mod night;
pub mod night_scene;
pub mod obscura;
pub mod obscura_garden;
pub mod obscura_scene;
pub mod room_heat;
mod room_kit;
pub mod shadows;
pub mod shadows_scene;
pub mod spectroscope;
pub mod sss_scenes;
pub mod status;
pub mod sun;
pub mod sun_room;
pub mod sun_scene;
pub mod sun_sky_dome;
pub mod surface_weather_scenes;
pub mod weather;
pub mod weather_coupling;
mod weather_garden;
mod weather_room_build;
pub mod weather_scene;
mod weather_sky;
mod weather_sky_ibl;
mod weather_surface;
mod weather_view;
mod wet_street_scene;
pub mod world;
mod world_cottage;
mod world_cottage_ext;
mod world_exports;
pub mod world_pad;
pub mod world_scene;
pub mod world_stream;

pub use flagship::{
    render_flagship_mesh_wear_len, render_flagship_mesh_wear_ptr, render_flagship_photo_begin,
    render_flagship_photo_pixels_len, render_flagship_photo_pixels_ptr,
    render_flagship_photo_progress, render_flagship_photo_step, render_flagship_photo_still,
    render_flagship_set_lived_in, render_flagship_set_texture_budget,
    render_flagship_texture_needs_len, render_flagship_texture_needs_ptr,
    render_flagship_trace_camera, render_flagship_trace_camera_ptr,
    render_flagship_trace_scene_pack, render_flagship_trace_scene_pack_len,
    render_flagship_trace_scene_pack_ptr, render_flagship_trace_scene_refit,
};
pub use materials::{
    render_glass_min_deviation_deg, render_materials_measured_deviation_deg,
    render_materials_photo_still, render_materials_set_glass, render_materials_set_metal_film,
    render_materials_set_photo_readback, render_materials_set_probe_wavelength,
    render_materials_trace_camera, render_materials_trace_camera_ptr,
    render_materials_trace_scene_pack, render_materials_trace_scene_pack_len,
    render_materials_trace_scene_pack_ptr, render_photo_begin, render_photo_pixels_len,
    render_photo_pixels_ptr, render_photo_progress, render_photo_scene, render_photo_step,
};
pub use status::{last_error, ERR_HANDLE, ERR_INDEX, OK};

/// Allocates `size` bytes in linear memory for JS to fill (a `.sbmesh`
/// file, say); release them with [`render_mem_free`] and the same `size`.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_mem_alloc(size: u32) -> *mut u8 {
    let mut vec = std::vec::Vec::with_capacity(size as usize);
    let ptr = vec.as_mut_ptr();
    core::mem::forget(vec);
    ptr
}

/// Releases a buffer from [`render_mem_alloc`].
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_mem_free(ptr: *mut u8, size: u32) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let _ = std::vec::Vec::from_raw_parts(ptr, 0, size as usize);
    }
}

/// Computes the reference-free sample-doubling relative luminance RMS noise
/// estimate from two interleaved linear HDR RGB float buffers (`half_ptr` at
/// `N` spp and `full_ptr` at `2N` spp, each `width * height * 3` `f32`s).
/// Returns a non-negative relative RMS value, or `-1.0` on invalid inputs.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_photo_noise_estimate(
    half_ptr: *const f32,
    full_ptr: *const f32,
    width: u32,
    height: u32,
) -> f64 {
    let aligned = ((half_ptr as usize) | (full_ptr as usize)) & 3 == 0;
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(3));
    let Some(len) = len.filter(|&n| n > 0 && aligned && !half_ptr.is_null() && !full_ptr.is_null())
    else {
        let _ = status::fail_str(ERR_INDEX, "invalid photo noise input");
        return -1.0;
    };
    let half = unsafe { core::slice::from_raw_parts(half_ptr, len) };
    let full = unsafe { core::slice::from_raw_parts(full_ptr, len) };
    match simbiguity_render::trace::doubling_noise_estimate(half, full, width, height) {
        Ok(est) => est,
        Err(_) => {
            let _ = status::fail_str(ERR_INDEX, "invalid photo noise input");
            -1.0
        }
    }
}

/// Target relative luminance RMS noise at which automatic Photo Mode stops
/// refining (`PHOTO_NOISE_TARGET`).
#[no_mangle]
pub extern "C" fn render_photo_noise_target() -> f64 {
    simbiguity_render::trace::PHOTO_NOISE_TARGET
}

/// Hard sample-per-pixel cap for automatic Photo Mode (`PHOTO_MAX_SPP`).
#[no_mangle]
pub extern "C" fn render_photo_max_spp() -> u32 {
    simbiguity_render::trace::PHOTO_MAX_SPP
}

std::thread_local! {
    static PROCEDURAL_BAKE_BUF: std::cell::RefCell<std::vec::Vec<u8>> =
        const { std::cell::RefCell::new(std::vec::Vec::new()) };
}

/// Bakes a packed procedural PBR texture set (`albedo+height`, `Nxy+roughness+AO`,
/// and `detail`) at `size × size` (detail `detail_size × detail_size`) into an
/// internal buffer for off-main-thread Web Worker upgrades. Returns the total
/// byte length, or a negative status code on invalid arguments.
#[no_mangle]
pub extern "C" fn render_bake_procedural(
    recipe_code: u32,
    seed: u32,
    size: u32,
    detail_size: u32,
) -> i32 {
    let Some(recipe) = simbiguity_render::TextureRecipe::from_code(recipe_code) else {
        return status::fail_str(ERR_INDEX, "unknown texture recipe code");
    };
    #[allow(clippy::manual_clamp)]
    let clamped = size.max(16).min(2048);
    let dsz = detail_size.max(16).min(clamped.min(512));
    match recipe.bake(u64::from(seed), clamped) {
        Ok(maps) => {
            let (alb, surf, det) = simbiguity_render::pack_material_maps(&maps, dsz);
            let total = alb.pixels.len() + surf.pixels.len() + det.pixels.len();
            PROCEDURAL_BAKE_BUF.with(|cell| {
                let mut buf = cell.borrow_mut();
                buf.clear();
                buf.reserve(total);
                buf.extend_from_slice(&alb.pixels);
                buf.extend_from_slice(&surf.pixels);
                buf.extend_from_slice(&det.pixels);
            });
            total as i32
        }
        Err(_) => status::fail_str(ERR_INDEX, "procedural texture bake failed"),
    }
}

/// Pointer to the packed byte buffer produced by [`render_bake_procedural`]:
/// `[albedo_rgba, surface_nxy_r_ao, detail_nxy_r_ao]` concatenated in order.
#[no_mangle]
pub extern "C" fn render_bake_procedural_ptr() -> *const u8 {
    PROCEDURAL_BAKE_BUF.with(|cell| cell.borrow().as_ptr())
}

/// Bit-exact 64-bit FNV-1a fingerprint of the render view behind handle `h`,
/// or `0` if `h` is not a live handle.
#[no_mangle]
pub extern "C" fn render_fingerprint(h: u32) -> u64 {
    determinism::fingerprint(h)
}

/// Runs a fixed seeded 3D render scene for `steps` orbit steps, encodes a
/// `64 × 64` command buffer, and returns its canonical 64-bit FNV-1a
/// fingerprint.
#[no_mangle]
pub extern "C" fn render_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the render probe at `steps + k`
/// steps and returns its canonical 64-bit FNV-1a fingerprint (or `0` on
/// mismatch).
#[no_mangle]
pub extern "C" fn render_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}
