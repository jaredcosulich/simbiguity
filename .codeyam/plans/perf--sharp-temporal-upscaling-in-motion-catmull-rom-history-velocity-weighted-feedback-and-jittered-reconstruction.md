---
title: "perf -- Sharp temporal upscaling in motion: Catmull-Rom history, velocity-weighted feedback and jittered reconstruction"
mode: ui
createdAt: "2026-12-21T20:06:41Z"
prefix: "perf"
order: 2
source: manual
---

## Summary

Moving through the Flagship Period Room looks smeared even when the render scale is fine. Temporal anti-aliasing (`crates/simbiguity-render/src/taa.rs`, `site/js/shaders/wgsl/taa.wgsl`) blends heavily with history while the camera moves, and the upscale from a reduced render scale is a plain filtered resize, so detail on panelling, books and wood grain dissolves as you walk. In captures from 2026-12-21, wall and furniture detail was visibly washed out in every walking frame next to the still frame. This plan makes temporal upscaling keep the image sharp in motion, the way modern engines' TAA upscalers do, so a lower render scale while walking costs little visible quality.

## Key Decisions

- **Sample history with a sharp filter.** Use a 5-tap Catmull-Rom history fetch instead of a bilinear one, since bilinear blurs a little more every frame.
- **Clamp the neighbourhood in YCoCg with variance clipping**, and lower the history weight as velocity rises. Moving pixels trust the current frame more; still pixels accumulate.
- **Upscale with jitter-aware reconstruction.** When the render scale is below 1, reconstruct at display resolution from jittered samples using `jitter_scaled`, rather than resizing, and apply the scale-aware sharpening that `sharpen_strength_for_scale` already computes.
- **Do not reintroduce ghosting.** Keep the disocclusion rejection that comes from depth and velocity (`frame/velocity.rs`).
- **Treat realism as a guard.** The converged still image must not change beyond the board's FLIP tolerance, since TAA only affects motion.

## Implementation

### 1. History sampling and clamping

**File**: `site/js/shaders/wgsl/taa.wgsl`

Add a Catmull-Rom history fetch, YCoCg variance clipping and a velocity-weighted feedback factor.

### 2. Reconstruction at reduced render scale

**File**: `crates/simbiguity-render/src/taa.rs`

Expose the render/display ratio and jitter to the shader, and use `sharpen_strength_for_scale` for the post-sharpen.

### 3. WebGL2 parity

**File**: `site/js/webgl2-executor.js`

Bring the WebGL2 TAA program the same changes, so both backends match.

## Reused existing code

- `jitter_scaled`, `jitter_phase_count`, `sharpen_strength_for_scale`, `TaaHistory` and `TaaFrame` in `crates/simbiguity-render/src/taa.rs`
- The velocity buffer from `crates/simbiguity-render/src/frame/velocity.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `taa_catmull_rom_history_preserves_edge` | ≥ 0.9 | — | target | edge contrast kept after 8 reprojections of a moving step edge |
| `taa_feedback_drops_with_velocity` | 0 | 0 | required | history weight is monotonically non-increasing in velocity |
| `flagship_walk_sharpness_ratio` | ≥ 0.8 | — | target | Laplacian variance walking ÷ still, same view, scripted walk |

## Scenarios to Demonstrate

- Walking past the bookcase: book spines stay readable.
- Render scale 75 % while walking looks close to 100 %.
- A fast turn: no ghost trails behind the chair or door frame.