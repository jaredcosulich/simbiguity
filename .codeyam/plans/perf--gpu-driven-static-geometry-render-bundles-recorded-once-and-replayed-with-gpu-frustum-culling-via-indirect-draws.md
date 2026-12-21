---
title: "perf -- GPU-driven static geometry: render bundles recorded once and replayed, with GPU frustum culling via indirect draws for the flagship room and house"
mode: ui
createdAt: "2026-12-21T21:11:15Z"
prefix: "perf"
order: 26
source: manual
---

## Summary

When you walk around the Flagship Period Room or the House on WebGPU, the browser's main thread still re-sends every wall, chair and book to the GPU each frame, one draw at a time. The room issues about 2,684 draws per frame, 2,420 of them for shadows, and almost all of that geometry never moves. Nothing in `site/js` uses render bundles or indirect draws today. With this plan, the unchanging parts of a frame are recorded once as WebGPU render bundles and replayed with a single call. The GPU decides which of those objects are inside the view (frustum culling with `drawIndexedIndirect`), so the CPU no longer has to rebuild a different draw list every time you turn your head. You will see the same picture, identical by construction and checked with FLIP. Frame pacing is steadier while walking, because the main thread does a small, fixed amount of work per frame instead of an amount that grows with the size of the room. The first milestone covers static draws in the flagship room (main view and shadow views) and the House's rooms. Hi-Z occlusion culling is the follow-up, taken on only after the measurement in this plan shows it is worth doing.

## Key Decisions

- **Rust decides what is static, and the executor only records and replays.** A new pair of opcodes wraps a run of draws in a *static segment* `(segment_id, content_hash)`. Rust hashes the segment's draw-level words with the existing FNV-1a helpers (`fnv_u64` in `crates/simbiguity-render/src/shadow_cache.rs`). If the hash matches the hash sent last frame, Rust emits a one-word `ReplaySegment` instead of the draws. Because the replayed bundle comes from exactly the words that would otherwise be sent, replay cannot change the picture. That is the realism guard, and a FLIP check backs it up.
- **Pass-level uniforms stay live.** View-proj (which carries TAA jitter every frame), lights, eye and exposure are written before `BeginSegment` as a per-program *prelude* (`SetProgram` plus pass-slot uniforms, in the order each program is first used). Inside a segment, `SetProgram` carries no pass uniforms. The bundle binds group 0 at a per-segment pass slot that the executor rewrites from the prelude on every replay. Per-draw words (model matrix, material vec4s, textures, mesh, draw) go into the hash, so any change to them forces a re-record.
- **Per-draw values that change with the frame are an explicit risk.** `Encoder::draw` (`crates/simbiguity-render/src/frame.rs`) pre-multiplies PBR emissive by `exposure(scene.ev100)`, and LOD cross-fade depends on distance to the eye. Either one changes the hash. Step 2 first measures whether the flagship's ev100 settles once auto-exposure converges. If it does not, the exposure factor moves to the existing pass-level `u_exposure` lane (`wgpu-uniforms.js` slot 9). Shader parity (`scripts/shader-parity/wgsl-runner.js`) must stay green.
- **The segment owns its own GPU memory.** Render bundles bake dynamic offsets and buffer identities into the recording. Each segment therefore gets its own draw-uniform buffer, pass-uniform slots, instance buffer and group-0 bind group. The shared frame slabs that `ensureFrameSlabs` grows and re-creates are never referenced. The bundle key is (segment id, hash, pass colour/depth formats and sample count, viewport, group-1 cache generation, pipeline cache generation). The executor keeps a copy of the segment's words, so a key mismatch from a resize, GI target re-creation or a shadow-view swap re-records from those words. It never draws nothing.
- **GPU culling is opt-in per renderer (`gpu_driven`).** A new `FrameBuf` flag defaults to off. Off, Rust emits exactly today's word stream, bit-identical, so the WebGL2 fallback and every other demo are unaffected. The WebGPU page turns it on through a bridge export. On, a segment's draws are each preceded by world-space bounds. Before the pass opens, Rust emits `CullSegment(id, 6 planes)` built with `Frustum::from_view_projection` (`crates/simbiguity-render/src/cull.rs`). A WGSL compute shader writes `instanceCount` 0 or 1 into the segment's indirect-args buffer, and the bundle uses `drawIndexedIndirect`. Rust keeps the planes and the decision, and JS only dispatches. The CPU twin is `planes_intersect_aabb` in `shadow_cache.rs`.
- **Culling is conservative.** The WGSL test uses the same positive-vertex rule with `CULL_EPSILON` as `Plane::keeps_aabb`, so the GPU may keep extra draws but never drops a visible one. A real-GPU readback over a scripted walk must agree with the CPU twin on every draw the CPU keeps.
- **The house uses one segment per portal cell.** Rust keeps doing room-level portal visibility on the CPU (`Visibility::cells`). Each visible cell's static nodes form one segment, and the per-node frustum test moves to the GPU. While you walk inside one room, the segment set stays the same and replays.
- **Follow-ups this plan does not cover:**
  - **(a) Two-phase Hi-Z occlusion culling.** This needs a depth pyramid built from last frame's depth, a second cull dispatch, and a re-test of the objects that newly became visible. Step 6 records how many in-frustum segment draws are fully behind the previous depth buffer. Build Hi-Z only if that fraction is at least 0.25 in the flagship or the House.
  - **(b) Moving dynamic nodes into bundles** with a per-frame transform buffer.
  - **(c) Bringing the indirect path to WebGL2.** WebGL2 has no indirect multi-draw, so it keeps the current path.
- **Related queued plans** (not prerequisites):
  - `perf--flagship-room-never-goes-black-defer-gi-texture-destruction-past-submit-allocate-gi-targets-once-and-redraw-after`: its stable GI targets mean fewer bundle re-records.
  - `perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner`: its walk runner hosts the cull-agreement and FLIP checks.
  - This plan does not reduce the ~155 ms ReSTIR GI GPU cost. That is handled by `perf--ray-traced-gi-cheap-and-clean-enough-to-keep-while-walking-per-pass-timings-cut-the-dominant-pass-remove-fireflies`.

## Implementation

### 1. Segment and cull opcodes in the command format

**File**: `crates/simbiguity-render/src/commands.rs`

Add five `Command` variants after `UploadTexture` (opcode 41):
- `BeginSegment { id, hash }` (42; the hash is split across two words)
- `EndSegment` (43)
- `ReplaySegment { id, hash }` (44)
- `CullSegment { id, planes: [[f32; 4]; 6] }` (45)
- `DrawBounds { min, max }` (46; the world AABB of the next draw)

Add push helpers next to `push_op1`/`push_op3`. Mirror them in `crates/simbiguity-render/src/decode.rs` and in `site/js/command-decode.js` (the `FIXED` payload table and `validateCommandStream`). Add a round-trip test for every new opcode, and extend the existing Rust↔JS opcode parity check.

### 2. Static segments in the Rust encoder

**New file**: `crates/simbiguity-render/src/static_segments.rs`

- `StaticSegments` lives in `FrameBuf` (`crates/simbiguity-render/src/frame.rs`) with `gpu_driven: bool`. It stores one `(id → last hash)` entry per segment and has `invalidate()`, which is also called from `FrameBuf::invalidate_shadows` and on resize.
- `begin` / `end` encode the segment into a scratch `CommandBuffer`, hash its draw-level words, and then copy either the words (wrapped in Begin/End) or a single `ReplaySegment` into `out`.
- Wire it into `encode_inner`'s opaque loop (`for &i in &buf.opaque { enc.draw(NodeId(i)) }`). Static nodes (`!scene.is_dynamic_node`) go in segment 0, and dynamic nodes are drawn after it as today. In the shadow encoder, wire it into `draw_shadow_view_culled` (`shadow_cache.rs`): with `gpu_driven` on, each shadow view's static casters form one segment that is GPU-culled with the view's `extract_shadow_planes` instead of CPU-culled. Then a walking cascade replays instead of re-encoding.
- Give the encoder's `use_program` (in `crates/simbiguity-render/src/frame.rs`) a prelude mode as described in Key Decisions.
- Measure ev100 settling here, and move emissive exposure to the pass level if it is needed.

### 3. Bridge switches for the flagship and the House

**File**: `crates/simbiguity-render-wasm/src/flagship_controls.rs`

- Add `render_flagship_set_gpu_driven(handle, enabled) -> i32` and `render_flagship_invalidate_segments(handle) -> i32`. These set the flag on `FlagshipView::buf`.
- In `crates/simbiguity-house-wasm/src/house.rs`, add `house_set_gpu_driven` / `house_invalidate_segments`. When the flag is on, the encode builds one segment per visible cell. It uses the cell-level `Visibility::cells` from `update_visibility`, and per-node frustum culling moves to the GPU. Off, it keeps today's `encode_frame_culled` path.
- Regenerate the exports and headers with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.
- The pages (`site/demos/flagship-room/room-worker.js` and the house demo) call `set_gpu_driven(1)` only when `WebGPUExecutor` is active. They call `invalidate_segments` whenever `wgpu-lifecycle.js` re-creates the device or executor.

### 4. Render-bundle record and replay in the WebGPU executor

**New file**: `site/js/wgpu-bundles.js`

- `beginSegment` switches `recordWgpuDrawStream` (`site/js/wgpu-draw.js`) to record into a `GPURenderBundleEncoder` whose formats match `frame.passSpec`. It allocates the segment's own uniform, instance and indirect buffers and its own group-0 bind group, and keeps a copy of the segment's word range.
- `endSegment` finishes the bundle and executes it this frame.
- `replaySegment` refreshes the segment's pass slots from the executor's per-program pass-uniform views (`uniformPassViews`, read in `site/js/wgpu-draw.js`) with one `queue.writeBuffer`, re-records if the key changed, and calls `pass.executeBundles([bundle])`.
- Wire opcodes 42–46 into `dispatchWgpuWord` (`site/js/wgpu-dispatch.js`) and count them in `scanWgpuFrameStream`.
- After `executeBundles`, reset the redundant-state trackers in `frame`: `lastPipeline`, `lastBg1`, `lastGroup0Bg`, `lastVbo*`, `lastIbo` and `lastVp*`. WebGPU clears pass state after bundles run, so stale trackers would make the next draw skip a required `set*` call.
- `invalidateGroup1BindGroupCache` bumps the generation that is part of the bundle key.
- Unknown `(id, hash)` on replay throws `CommandBufferError` in tests. In production it sets a new segment-miss flag on the executor, and the loop calls `*_invalidate_segments` and re-encodes before presenting.
- Also update `site/js/webgl2-word-dispatch.js` so that opcodes 42–46 are a no-op pass-through and replay is rejected. WebGL2 never receives them, because `gpu_driven` is off there.

### 5. GPU frustum culling with indirect draws

**New file**: `site/js/shaders/wgsl/cull.wgsl` (dispatched by the new `site/js/wgpu-cull.js`)

- One invocation per segment draw. It reads `{min, max, indexCount, firstIndex}` from the segment's bounds storage buffer, which is written once at record time from the `DrawBounds` words. It tests the AABB's positive vertex against the 6 planes from `CullSegment`, using the same rule and epsilon as `Plane::keeps_aabb`. It writes `[indexCount, keep ? 1 : 0, firstIndex, 0, 0]` into the indirect-args buffer.
- `CullSegment` is dispatched while no render pass is open; Rust emits it before the segment's target bind. Inside the bundle, every draw in a segment becomes `drawIndexedIndirect(args, i * 20)`.
- Add the shader to the WGSL parity list in `scripts/shader-parity/wgsl-runner.js` so it is at least compiled in CI.

### 6. Measurement and guards

**File**: `site/js/wgpu-perf.test.js`

- Extend `encodeFlagshipLikeFrame` with segments. Use a fake device to count `drawIndexed`/`setBindGroup`/`writeBuffer` calls and bytes on a steady-state replay frame.
- Prove that the recorded bundle call log equals the direct-dispatch call log for the same words, with offsets mapped.
- Add Rust tests in `static_segments.rs`:
  - With `gpu_driven` off, the stream is bit-identical to today's.
  - Changing a model matrix, texture, LOD or emissive re-records the segment.
  - The prelude carries the TAA-jittered view-proj while the segment replays.
- Add one step to `scripts/browser-bench/walk-runner.js` that reads back the indirect args over the scripted flagship walk and compares them with `planes_intersect_aabb`. Use `site/js/wgpu-readback.js`.
- Record the advisory Hi-Z potential: the fraction of kept segment draws whose screen rect is fully behind the previous frame's depth, read back the same way.
- Measure main-thread executor time per frame with `scripts/browser-bench-runner.js --demo flagship-room` and `--demo house`, before and after.

## Reused existing code

- `fnv_u64`, `fnv_f64s`, `extract_shadow_planes`, `planes_intersect_aabb`, `caster_world_aabb` and `draw_shadow_view_culled` in `crates/simbiguity-render/src/shadow_cache.rs`: the hashing, the plane extraction, and the CPU culling twin.
- `Frustum::from_view_projection`, `Plane::keeps_aabb` and `CULL_EPSILON` in `crates/simbiguity-render/src/cull.rs`.
- `Scene::is_dynamic_node` / `Node::is_dynamic` (`crates/simbiguity-render/src/scene.rs`), and `CachedMeshBounds` with `refresh_mesh_bounds` (`crates/simbiguity-render/src/frame/mesh_bounds.rs`) for per-draw world bounds.
- `Visibility::cells` and `Level::visibility` (`crates/simbiguity-render/src/portals.rs`) for House segment-per-cell.
- The completed plans `perf--cut-webgpu-per-draw-overhead-per-draw-uniforms-instead-of-a-3-kb-block-cached-bind-groups-and-allocation-free` (split pass/draw uniform slots, `buildGroup1BindGroup` cache, redundant-state elision in `site/js/wgpu-draw.js`) and `perf--cache-static-shadow-maps-and-cull-casters-per-shadow-view-so-moving-around-the-flagship-room-stops-redrawing-2` (the `ShadowCache` fingerprint pattern). This plan builds directly on both.
- `getOrCreatePipeline` (`site/js/wgpu-pipelines.js`), `openPass`/`closePass` (`site/js/wgpu-frame.js`), and the `encodeFlagshipLikeFrame` fake-device harness in `site/js/wgpu-perf.test.js`.
- `scripts/browser-bench/walk-runner.js`, `scripts/browser-bench/scorecard.js` (flagship FLIP against `site/realism-floor.txt`) and `scripts/shader-parity/flip-metric.js`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gpu_driven_off_stream_is_bit_identical` | 0 | 0 | required | word diff for the flagship and House frames with the flag off: WebGL2 and other demos untouched |
| `segment_replay_call_log_matches_direct_dispatch` | 0 | 0 | required | fake-device call-log differences between bundle replay and direct dispatch of the same words |
| `segment_rerecords_when_draw_words_change` | 1 | 0 | required | model, texture, LOD or emissive change forces exactly one re-record |
| `gpu_cull_never_drops_cpu_visible_draw` | 0 | 0 | required | draws kept by `planes_intersect_aabb` but zeroed on the GPU, over the 60-frame flagship walk |
| `flagship_steady_frame_command_words_ratio` | ≤ 0.15 | — | target | command words per steady walking frame, after/before |
| `flagship_steady_frame_encoder_draw_calls` | ≤ 40 | — | target | `drawIndexed` plus `setBindGroup` on the main-thread pass encoder per replay frame, down from about one per draw |
| `house_one_room_walk_replay_fraction` | ≥ 0.9 | — | target | fraction of House frames that replay every segment while walking inside one room |
| `flagship_main_thread_executor_ms_ratio` | ≤ 0.35 | — | advisory | browser bench, main-thread executor ms after/before, on WebGPU |
| `gpu_cull_dispatch_ms` | ≤ 0.2 | — | advisory | GPU timestamp of all cull dispatches per flagship frame: the speed guard on the GPU side |
| `flagship_gpu_driven_flip` | ≤ 0.01 | — | target | FLIP of the default flagship view, flag on against flag off: speed must not cost realism |
| `flagship_hiz_occludable_fraction` | ≥ 0.25 | — | advisory | gate for the Hi-Z follow-up: kept draws fully behind the previous depth buffer |

## Scenarios to Demonstrate

- Flagship Period Room on WebGPU, standing still: the picture matches the flag-off capture (FLIP ≤ 0.01), and the HUD or bench shows the main-thread executor time dropping.
- Flagship room while walking and turning: segments replay with GPU culling, the shadows from the cascades still track the camera, and no geometry pops or goes missing at the screen edges.
- Flagship room while carrying the box and with the curtain breeze on: the dynamic nodes still move and cast shadows, and the static segments keep replaying.
- Resizing the window, or a GI quality-rung change that re-creates targets: bundles re-record once from their stored words and nothing goes black.
- The House while walking inside one room, then through a doorway: the segment set changes only when a new room becomes visible.
- The WebGL2 fallback (`?renderer=webgl2`) renders the flagship and the House exactly as before.