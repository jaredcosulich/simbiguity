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

mod furnishing;
pub mod house;
pub mod house_scene;
pub mod status;
