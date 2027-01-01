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
//! # simbiguity-house-wasm
//!
//! A hand-written bridge from JavaScript to a walkable house, in the same
//! style as `simbiguity-render-wasm`: plain `extern "C"` functions over
//! numbers, opaque `u32` handles, status codes, and shared linear memory
//! for bulk data.
//!
//! It is its own bridge (not part of `simbiguity-render-wasm`) so the house
//! can grow, with furniture, physics and sound, without weighing down every
//! other 3D demo's download.
//!
//! **The contract.**
//! - `house_new` builds the ten-room test house and returns its handle
//!   (never `0`).
//! - Meshes are static: read them once with `house_mesh_*` and upload them.
//! - Each frame: `house_walk` / `house_look` move the player, then
//!   `house_encode(w, h)` culls and returns the word count of a
//!   draw-command buffer at `house_commands_ptr` (layout:
//!   `simbiguity_render::commands`). `site/js/webgl2-executor.js` replays it.
//! - Calls that can fail return `i32 < 0` with a message at
//!   `house_last_error_ptr()/house_last_error_len()`.

mod determinism;
mod exposure_res;
mod furnishing;
pub mod house;
mod house_acoustic;
mod house_air;
mod house_probes;
pub mod house_scene;
pub mod house_trace;
mod house_wear;
pub mod status;

pub use house_acoustic::{house_acoustic_layout_len, house_acoustic_layout_ptr};
pub use house_probes::{house_bake_probes, house_new_with_seed_lazy};
pub use house_trace::{
    house_photo_max_spp, house_photo_noise_estimate, house_photo_noise_target, house_photo_still,
    house_trace_camera, house_trace_camera_ptr, house_trace_scene_pack, house_trace_scene_pack_len,
    house_trace_scene_pack_ptr, house_trace_scene_refit,
};

/// Bit-exact 64-bit FNV-1a fingerprint of the house view behind handle `h`, or
/// `0` if `h` is not a live handle.
#[no_mangle]
pub extern "C" fn house_fingerprint(h: u32) -> u64 {
    determinism::fingerprint_handle(h)
}

/// Runs a fixed seeded house walk for `steps` steps, encodes a portal-culled
/// `64 × 64` frame, and returns its canonical 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn house_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the house probe at `steps + k`
/// steps and returns its canonical 64-bit FNV-1a fingerprint (or `0` on
/// mismatch).
#[no_mangle]
pub extern "C" fn house_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}
