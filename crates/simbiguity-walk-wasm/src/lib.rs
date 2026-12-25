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

mod determinism;
pub mod props;
pub mod status;
pub mod view;
mod view_scene;
pub mod walk;
mod walk_acoustic;
pub mod walk_level;

/// Bit-exact 64-bit FNV-1a fingerprint of the walk view behind handle `h`, or
/// `0` if `h` is not a live handle.
#[no_mangle]
pub extern "C" fn walk_fingerprint(h: u32) -> u64 {
    walk::fingerprint_handle(h)
}

/// Runs a fixed seeded walk room simulation for `steps` fixed 60 Hz steps,
/// encodes a `64 × 64` frame, and returns its canonical 64-bit FNV-1a
/// fingerprint.
#[no_mangle]
pub extern "C" fn walk_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Verifies deterministic repeatability of the walk probe at `steps + k` steps
/// and returns its canonical 64-bit FNV-1a fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn walk_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
