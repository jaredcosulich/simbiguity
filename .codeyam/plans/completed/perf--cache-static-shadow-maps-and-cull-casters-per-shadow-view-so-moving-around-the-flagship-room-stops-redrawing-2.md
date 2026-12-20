---
title: "perf -- Cache static shadow maps and cull casters per shadow view so moving around the flagship room stops redrawing 2,400 shadow draws every frame"
mode: ui
createdAt: "2026-12-18T23:12:25Z"
prefix: "perf"
source: manual
---

## Summary

Moving around the Flagship Period Room (`site/demos/flagship-room/`) is unusably slow, and shadow maps are most of the reason. Measured natively from the room's own command buffer at 1440×900, one frame issues 2,684 draw calls and about 668k triangles. 2,420 of those draws (90%) and about 600k of the triangles are shadow-map rendering. That breaks down as 726 draws at 2048² (3 sun cascades × 242 casters), 242 at 1024², and 1,452 at 512² (point-light cube faces: 6 × 242). Every one of these is redrawn every frame, although the lights and almost all the geometry are static; only the curtain cloth, the carried box and the lamp dimmer change anything. `draw_shadow_view` also draws every caster into every view with no culling, so a cube face draws meshes that sit behind it. This plan caches shadow maps across frames, re-renders a map only when something that affects it changes, and culls casters per shadow view.

## Key Decisions

- **Cache in Rust and express it in the command buffer.** The executors stay thin replayers, as CLAUDE.md requires. `Shadows::encode` simply omits the clear and draws for a map whose inputs are unchanged, and the executor keeps the target's contents, which it already does because targets persist across frames.
- **Use a fingerprint to decide when a map is stale.** A per-map hash of the light (position, direction, intensity, map size and view-proj) plus the transforms of the casters inside that map's frustum, compared with last frame's value. For the room this is a moving curtain node and a carried box. Static rooms re-render nothing after frame one.
- **Split static and dynamic casters within a stale map (second step).** Keep a cached static-only depth copy and, each frame, copy it and draw only the dynamic casters. This is the "redraw only what moves" path. It needs a target-copy command, so it comes after the plain whole-map cache and is optional if the whole-map cache already meets the targets.
- **Per-view frustum culling of casters** using the existing cached mesh bounds (`caster_bounds_cached` / `CachedMeshBounds`). For a cube face this should drop roughly 5/6 of casters.
- **Cascades follow the camera, so they cannot be fully cached while walking.** Stabilise them (texel-snapped, as `ShadowFrame` already partly does) and re-render a cascade only when its snapped view-proj changes. Then standing still and turning the head re-renders nothing.
- **Correctness must not change.** A test compares cached and uncached rendering over a scripted walk and requires identical shadow-map contents (CPU twin) or identical final frames.

## Implementation

### 1. Per-view caster culling

**File**: `crates/simbiguity-render/src/shadow_pass.rs`

`draw_shadow_view` takes the view-proj and skips casters whose world AABB, from the cached mesh bounds, lies fully outside the view frustum. Point-light cube faces use the face frustum, and cascades use their ortho box.

### 2. Shadow-map cache keyed by fingerprint

**File**: `crates/simbiguity-render/src/shadow_pass.rs`

Add a `ShadowCache` that lives in the render buffer (`FrameBuffers`/`buf`) and holds one fingerprint per map slot. `Shadows::encode` skips the target-create, clear and draw commands for unchanged maps, but still binds them for sampling and still pushes their uniforms. Invalidate the cache on resize, on a preset change and whenever the target is re-created.

### 3. Dynamic-node marking

**File**: `crates/simbiguity-render/src/scene.rs`

Use the existing `Node::prev_transform` (it is `Some` for moving nodes), or add an explicit dynamic flag, so the fingerprint can cover only nodes that can move. The curtain mesh changes its vertices through `updateMesh`, so a vertex-update generation counter must feed the fingerprint too.

### 4. Executor contract

**File**: `site/js/wgpu-dispatch.js`

Confirm that a shadow target whose create command is skipped keeps its contents in both executors. Check the WebGPU and WebGL2 `ensureTarget` paths and the per-frame reset in `resetWgpuFrameState`, so a skipped frame cannot see an empty map. Add a JS test for this.

### 5. Optional static and dynamic split

Only if the whole-map cache leaves the walking-with-breeze case over budget: add a copy-target command and a cached static depth layer.

## Reused existing code

- `Shadows::plan_with_bounds` and `caster_bounds_cached` in `crates/simbiguity-render/src/shadow_pass.rs`
- `cube_face_view_projection` in `crates/simbiguity-render/src/shadow.rs`
- The `cached_shadow_planning_matches_uncached_planning` test pattern in `shadow_pass.rs`, a template for the cache-equivalence test

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_static_frame_shadow_draws` | ≤ 30 | — | target | second frame with no motion, at 1440×900 |
| `flagship_walking_frame_shadow_draws` | ≤ 600 | — | target | walking forward with the curtain breeze on |
| `cube_face_culling_drops_casters` | ≤ 0.35 | — | target | fraction of casters drawn per cube face |
| `cached_shadows_match_uncached_over_walk` | 0 | 0 | required | max depth difference between cached and uncached maps over a 60-frame scripted walk |

## Scenarios to Demonstrate

- The room standing still at noon: frame time drops and the shadows look identical.
- Walking through the room with the breeze on: the curtain's shadow still moves correctly.
- Dragging the lamp dimmer: the lamp's cube shadow updates, and the other maps stay cached.
- Carrying the box: its shadow follows it.
- Switching the preset from noon to lamplight: every map is invalidated and rebuilt once.