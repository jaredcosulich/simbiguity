---
title: "Give each engine its own browser bridge: move circuit exports out of render-wasm"
mode: backend
createdAt: "2026-12-06T13:28:05Z"
source: manual
---

## Summary

The crate graph has drifted from the layering in CLAUDE.md. `simbiguity-render-wasm`, which should be a generic browser bridge for the renderer, holds the circuit sandbox and circuit-puzzle exports, so it depends on four circuits crates. Two other dependencies are declared but never used: `simbiguity-circuits-puzzle` on `simbiguity-circuits-view`, and `simbiguity-physics-wasm` on `simbiguity-render-wasm`. This plan moves the circuit code to the circuits side and removes the dead edges, so each bridge serves one engine and the renderer stays engine-agnostic. Nothing a user sees changes; the demos keep working with the same exports.

## Key Decisions

- **Circuit sandbox and puzzle exports move to `simbiguity-circuits-wasm`.** That bridge already owns the circuits engine's browser interface. If keeping puzzle exports there makes it too broad, a `simbiguity-circuits-puzzle-wasm` bridge is the alternative; decide at build time by export count, and record why.
- **`simbiguity-render-wasm` keeps only renderer concerns** (frame building, command buffers, status). Afterwards it depends on `simbiguity-render` and `simbiguity-core` only.
- **Remove the unsafe `transmute` while moving the code.** `crates/simbiguity-render-wasm/src/sandbox.rs` converts a `usize` into a `ComponentId` with `core::mem::transmute`. Replace it with a safe constructor or index lookup on the circuits side.
- **Export names stay the same** so `site/js/` and the demos change only which `.wasm` module they load, not how they call it. Golden hashes and JS tests prove nothing else moved.

## Investigation

- `crates/simbiguity-render-wasm/Cargo.toml` depends on `simbiguity-circuits`, `simbiguity-circuits-view`, `simbiguity-circuits-puzzle` and `simbiguity-puzzle`. They are used by `crates/simbiguity-render-wasm/src/sandbox.rs`, `crates/simbiguity-render-wasm/src/puzzle.rs`, `crates/simbiguity-render-wasm/src/readouts.rs` and `crates/simbiguity-render-wasm/src/slot.rs`.
- `crates/simbiguity-circuits-puzzle/Cargo.toml` lists `simbiguity-circuits-view`, but no source file in that crate uses it.
- `crates/simbiguity-physics-wasm/Cargo.toml` lists `simbiguity-render-wasm`, but no source file in that crate uses it.
- JS callers of the render bridge: `site/js/simbiguity-render.js`, and the `circuit-puzzles`, `sandbox`, `circuit-3d`, `circuit-3d-parallel` and `analogies` demos.

## Implementation

### 1. Drop the unused dependencies

**File**: `crates/simbiguity-circuits-puzzle/Cargo.toml`

**File**: `crates/simbiguity-physics-wasm/Cargo.toml`

Remove the unused entries and confirm the workspace still builds.

### 2. Move circuit sandbox and puzzle exports

**File**: `crates/simbiguity-render-wasm/src/sandbox.rs`

**File**: `crates/simbiguity-render-wasm/src/puzzle.rs`

Move these, plus the circuit parts of `readouts.rs` and `slot.rs`, into `crates/simbiguity-circuits-wasm/src/`, with their native unit tests. Replace the `transmute` with a safe conversion.

### 3. Point the JS at the right module

**File**: `site/js/simbiguity-render.js`

Load circuit sandbox and puzzle exports from the circuits bridge module, keeping the same function names. Update the demo modules that call them.

### 4. Trim the render bridge's manifest

**File**: `crates/simbiguity-render-wasm/Cargo.toml`

After the move, it depends only on renderer-side crates.

## Reused existing code

- The existing bridge pattern in `crates/simbiguity-circuits-wasm/src/lib.rs` (`extern "C"` exports, `crates/simbiguity-circuits-wasm/src/slot.rs`, `crates/simbiguity-circuits-wasm/src/alloc.rs`)
- Golden hash checks in `crates/simbiguity-circuits-wasm/src/golden.rs`, to prove nothing behavioural changed
- The JS tests under `site/demos/sandbox/` and `site/demos/circuit-puzzles/`

## Tests

- All existing Rust and JS tests pass unchanged, and the circuits golden hashes are identical.
- `simbiguity-render-wasm` has no dependency on any circuits or puzzle crate (enforced afterwards by the architecture plan's layering test).
- No `transmute` remains in the moved code.

## Scenarios to Demonstrate

- The sandbox, circuit puzzles, 3D circuit and analogies demos all work as before
- A shared puzzle link made before the move still opens the same board after it