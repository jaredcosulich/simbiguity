---
title: "Finish the realism work: an eye that adapts in every 3D view, every demo on the realistic look, and the flagship room at its accuracy target"
mode: ui
createdAt: "2026-12-10T13:18:27Z"
source: manual
---

## Summary

Finish the realism work the last merge left part-built, so every 3D view meets the bar the flagship room set. The "realistic by default" build added auto-exposure (an eye that adapts to the light), dynamic resolution and a realistic look, but the reviewer found them only partly wired. The house walk demo still starts from a fixed exposure (`site/demos/house/demo.js`), the walk view is only partly migrated, and the circuits, materials and gallery views still use their old looks. The flagship period room's accuracy against its path-traced reference is FLIP 0.20, against a target of 0.10, so `site/realism-floor.txt` allows 0.23. The reference path tracer also runs only inside tests, with no command to make a reference image. This matters most for the House of Ambiguity: its first moment is waking by moonlight (about 0.1 lx) and lighting a lamp (15–20 lx). That only looks real if the eye adapts as a person's does, darkness slowly and light within about a second, in every view the house uses. This plan combines four leftover proposals into one, because they share one goal and one set of files: the editor's two auto-exposure "finish" proposals, "Migrate every 3D demo", and the flagship room's FLIP target.

## Key Decisions

- **Auto-exposure runs every frame in every first-person view.**
  - `Look::step_exposure(scene, eye, dt)` advances the eye from the scene's luminance histogram each frame in the walk, house and flagship views. Starting from a fixed EV is not enough.
  - Brightening follows `LIGHT_TAU_S` (0.4 s). Darkening follows the cone and rod curves already in `eye.rs`, including the stated speed-up after the first minute.
  - The test is the house's own moment: switching a lamp on in a dark room.
- **Every 3D demo uses `Look::realistic()`.** That includes the circuits view, the materials and gallery scenes, and the walk view. Single-effect demos keep their effect toggles as opt-outs, as the original plan said, and all scenario screenshots are recaptured.
- **The flagship room's error is brought down, then the floor is tightened.** The build put the gap down to variance in the reference's indoor multi-bounce light on textured surfaces. So the reference is fixed first, with enough samples or importance sampling to converge, and measured noise-free. Then the live renderer's real differences are fixed. Then `realism-floor.txt` is ratcheted to the measured value, with 0.10 as the goal. A floor is never loosened to pass.
- **A command makes reference images.** `cargo run -p xtask -- reference <demo>` renders a demo's path-traced reference to a file, so anyone can compare a frame by eye as well as by FLIP.

## Implementation

### 1. Auto-exposure in every first-person view

**File**: `crates/simbiguity-walk-wasm/src/view.rs`
**File**: `crates/simbiguity-house-wasm/src/house.rs`
**File**: `site/demos/house/demo.js`
**File**: `crates/simbiguity-render/src/look.rs`

Step exposure each frame with the real frame time, and expose the eye's adaptation luminance and EV as readouts so a page can show them. Confirm per view where it is already wired, and wire it where it isn't.

### 2. Migrate the remaining demos

**File**: `crates/simbiguity-circuits-view/src/look.rs`
**File**: `crates/simbiguity-render-wasm/src/materials_scene.rs`
**File**: `crates/simbiguity-render-wasm/src/gallery_scene.rs`

Switch each to `Look::realistic()`, keeping effect toggles as opt-outs, and recapture their scenarios.

### 3. Flagship room accuracy

**File**: `crates/simbiguity-render/src/pathtrace.rs`
**File**: `xtask/src/realism.rs`
**File**: `site/realism-floor.txt`

Converge the reference, find the live renderer's largest remaining differences (indirect light on textured surfaces first), fix them, and tighten the floor.

### 4. Reference images on demand

**File**: `xtask/src/main.rs`

A `reference` subcommand that writes a demo's path-traced reference image.

## Reused existing code

- `Eye`, `AutoExposure`, `LuminanceHistogram` and `LIGHT_TAU_S` in `crates/simbiguity-render/src/eye.rs`
- `Look::realistic`, `Look::step_exposure` and `Look::step_resolution` in `crates/simbiguity-render/src/look.rs`
- The path tracer in `crates/simbiguity-render/src/pathtrace.rs` and the realism gate in `xtask/src/realism.rs`
- The flagship room in `crates/simbiguity-render-wasm/src/flagship_scene/mod.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lamp_on_in_the_dark_adapts_in_about_a_second` | ≤ 2.0 s | — | required | from 0.1 lx moonlight to within 5% of the lamplit exposure (5 × LIGHT_TAU_S) |
| `lamp_off_dark_adapts_slowly` | ≥ 60 s | — | required | time to within 5% of the moonlit exposure after the lamp goes out |
| `every_3d_demo_uses_the_realistic_look` | 0 | exact | required | count of 3D demos not built on `Look::realistic()` |
| `flagship_reference_has_converged` | ≤ 0.01 | — | target | FLIP between two reference renders with different seeds |
| `flagship_room_flip_vs_reference` | ≤ 0.10 | — | target | built at 0.20; the floor ratchets to whatever is reached |
| `walk_flip_vs_reference` | ≤ 0.15 | — | required | existing floor, must not regress |
| `flagship_room_frame_time` | ≤ 16.7 ms | — | target | reference machine, 1440p |

## Scenarios to Demonstrate

- The flagship room by Moonlight, then a lamp switched on: the view brightening over about a second
- The lamp switched off: the room going black, then shapes slowly returning
- The materials and gallery demos on the realistic look
- The flagship room beside its reference image, with the FLIP map