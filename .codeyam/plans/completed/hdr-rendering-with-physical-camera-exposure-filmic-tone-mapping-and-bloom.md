---
title: "HDR rendering with physical camera exposure, filmic tone mapping and bloom"
mode: ui
createdAt: "2026-12-05T18:37:23Z"
source: manual
dependsOn: ["physically-based-materials-and-lights-in-real-units"]
---

## Summary

With real light units (previous plan), a room lit by one 60 W bulb and a sunlit window differ in brightness by thousands of times. Showing that needs high dynamic range: render to a floating-point target, expose it like a camera, tone-map it, and let bright sources bloom. This plan adds that pipeline.

It builds on the bloom added in `7b732cb` ("Add bloom effect to 3D circuits"). That work already renders to RGBA16F targets with two attachments (scene colour and an emissive buffer) and blurs the emissive buffer with ping-pong passes (`site/js/shaders/blur.frag`, `site/js/shaders/composite.frag`). But the passes are wired up inside `site/js/webgl2-executor.js`, against the rule that logic stays in Rust; only emissive surfaces bloom; and there is no exposure or tone curve. It is what makes a dark hall with one glowing lamp look like a photograph rather than a diagram.

## Key Decisions

- **Move the existing passes into Rust as commands.** New commands create and bind render targets and draw a full-screen pass. The current JS-side bloom setup becomes a replay of these commands, and the 3D circuit demo keeps its look (its screenshot scenarios are the regression check).
- **Keep RGBA16F targets**, as the existing bloom does (WebGL2 + `EXT_color_buffer_float`). If the extension is missing, report it clearly; quality comes first, so there is no low-precision fallback for now.
- **Physical camera exposure.** EV100 from aperture N, shutter t and ISO S: EV100 = log₂(N²/t · 100/S); exposure = 1 / (1.2 · 2^EV100). The same numbers a photographer uses, so the "camera" in a scene can be taught.
- **Tone mapping: AgX** (or ACES fitted, chosen by a test of hue stability on saturated lights). Implemented in Rust (`tonemap.rs`) and mirrored in GLSL, like the BRDF.
- **Bloom of the whole HDR image, not just emissive surfaces:** a dual-filter downsample/upsample chain (5 levels), energy-preserving and threshold-free (physically, all bright light scatters a little in a lens or eye). It replaces the emissive-only ping-pong blur.

## Implementation

### 1. Targets and passes

**Files**: `crates/simbiguity-render/src/commands.rs`, `crates/simbiguity-render/src/decode.rs`, `crates/simbiguity-render/src/frame.rs`

Add `Command::CreateTarget { id, width, height, format }`, `Command::BindTarget(Option<id>)`, `Command::BindTexture { unit, target }` and `Command::FullscreenPass(Program)`, plus programs `BloomDown`, `BloomUp`, `Tonemap`.

### 2. Exposure and tone mapping in Rust

**New file**: `crates/simbiguity-render/src/tonemap.rs`

`ev100(aperture, shutter, iso)`, `exposure(ev100)`, and the tone curve, with sRGB encoding. Unit-tested against photographic rules of thumb.

### 3. A frame graph

**New file**: `crates/simbiguity-render/src/pipeline.rs`

`HdrPipeline` emits scene → HDR target → bloom chain → tone map → screen as commands, resizing targets on viewport change.

### 4. Executor and shaders

**File**: `site/js/webgl2-executor.js`
**Files**: `site/js/shaders/fullscreen.vert`, `site/js/shaders/composite.frag` (becomes the tone-map pass)
**New files**: `site/js/shaders/bloom_down.frag`, `site/js/shaders/bloom_up.frag` (replacing the emissive-only `site/js/shaders/blur.frag`)

The executor's hard-coded bloom setup is removed; it only replays target and pass commands.

## Reused existing code

- `CommandBuffer` and decoding from `crates/simbiguity-render/src/commands.rs` and `crates/simbiguity-render/src/decode.rs`
- PBR materials and light units from the previous plan
- The RGBA16F render targets, fullscreen triangle and composite shader from `7b732cb` in `site/js/webgl2-executor.js` and `site/js/shaders/`
- `xtask/src/screenshot_tests.rs` for pixel goldens

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ev100_sunny_sixteen` | 14.644 | ±1e-3 | required | f/16, 1/100 s, ISO 100 |
| `tonemap_is_monotonic` | 1 | — | required | 1 = strictly increasing over 0..1e4 |
| `tonemap_black_stays_black` | 0 | ±1e-6 | required | |
| `bloom_preserves_energy` | 1.0 | ±0.02 | target | total light before vs after the chain |
| `hdr_frame_time_1440p` | ≤ 4 ms | — | advisory | reference machine (Apple M2 Pro-class or RTX 3060-class) |

## Scenarios to Demonstrate

- A dark room with one bulb: the bulb blooms, the corners stay dark but readable
- The same room with a sunlit window: exposure set for the room blows the window out, exposure set for the window crushes the room (an honest camera)
- Missing float-target support reported clearly (no degraded path for now)
- The 3D circuit demo looks the same as after `7b732cb` (or better), now driven by Rust commands