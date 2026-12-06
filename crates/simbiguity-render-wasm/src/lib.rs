#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-render-wasm
//!
//! A hand-written bridge from JavaScript to simbiguity's renderer: the 3D
//! scene demos (materials, gallery, imported models, camera, shadows, sun, light in the air).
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
//! - Each demo has a prefix (`mat_`, `gal_`, `mdl_`, `cam_`, `sh_`, `su_`, `air_`):
//!   `*_new` returns a handle (never `0`), `*_encode(h, w, h)` returns the
//!   word count of a draw-command buffer at `*_commands_ptr` (layout:
//!   `simbiguity_render::commands`), which `site/js/webgl2-executor.js`
//!   replays.
//! - Calls that can fail return `i32 < 0` with a message at
//!   `sb_last_error_ptr()/sb_last_error_len()`.

pub mod air;
pub mod air_scene;
pub mod camera;
pub mod camera_scene;
pub mod gallery;
pub mod gallery_scene;
pub mod materials;
pub mod materials_scene;
pub mod models;
pub mod room_heat;
pub mod shadows;
pub mod shadows_scene;
pub mod status;
pub mod sun;
pub mod sun_scene;
pub mod weather;
pub mod weather_scene;

pub use status::{last_error, ERR_HANDLE, ERR_INDEX, OK};

/// Allocates `size` bytes in linear memory for JS to fill (a `.sbmesh`
/// file, say); release them with [`sb_free`] and the same `size`.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn sb_malloc(size: u32) -> *mut u8 {
    let mut vec = std::vec::Vec::with_capacity(size as usize);
    let ptr = vec.as_mut_ptr();
    core::mem::forget(vec);
    ptr
}

/// Releases a buffer from [`sb_malloc`].
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn sb_free(ptr: *mut u8, size: u32) {
    unsafe {
        let _ = std::vec::Vec::from_raw_parts(ptr, 0, size as usize);
    }
}
