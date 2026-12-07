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
//! # simbiguity-walk-wasm
//!
//! A hand-written bridge from JavaScript to a walkable room, in the same
//! style as the other bridges: plain `extern "C"` functions over numbers,
//! opaque `u32` handles, status codes, and shared linear memory for bulk
//! data.
//!
//! It is its own bridge (not part of `simbiguity-physics-wasm`) so the
//! level, the controller and the first-person drawing do not weigh down
//! the download of every other physics demo.
//!
//! **The contract.**
//! - `walk_new` builds the room and returns its handle (never `0`).
//! - Meshes are static: read them once with `walk_mesh_*` and upload them.
//! - Each frame: `walk_set_input` / `walk_look` steer, `walk_advance(dt)`
//!   runs the fixed 1/60 s steps owed, then `walk_encode(w, h)` returns the
//!   word count of a draw-command buffer at `walk_commands_ptr` (layout:
//!   `simbiguity_render::commands`). `site/js/webgl2-executor.js` replays it.
//! - Calls that can fail return `i32 < 0` with a message at
//!   `walk_last_error_ptr()/walk_last_error_len()`.

pub mod props;
pub mod status;
pub mod view;
pub mod walk;
pub mod walk_level;

#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
