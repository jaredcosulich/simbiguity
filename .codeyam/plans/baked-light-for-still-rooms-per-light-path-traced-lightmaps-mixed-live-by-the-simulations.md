---
title: "Baked light for still rooms: per-light path-traced lightmaps mixed live by the simulations"
mode: ui
createdAt: "2026-12-11T22:55:35Z"
source: manual
---

## Summary

simbiguity's live indirect light can't reach film quality in a furnished room. The irradiance probes trace rays against `GiScene`, whose surfaces are `GiBox` axis-aligned boxes of one diffuse colour each (`crates/simbiguity-render/src/probes/gi_scene.rs`). The probes are also low resolution and refreshed a few at a time. A lathed bedpost, a chest of drawers or a draped cloth bounces light like a box, contact shadows and colour bleeding are smeared, and fine indirect detail is lost. The flagship room reaches FLIP 0.10 against its path-traced reference, and simbiguity's walkable house demo only 0.56.

Film and TV get their look from path-traced light. The first room of the House of Ambiguity is almost entirely static geometry lit by a handful of physical sources: moonlight through a window, a circuit-driven tungsten lamp, a candle and a faint glow from the landing. Light transport is linear: the light at a surface is the sum of each source's contribution, scaled by that source's intensity. So the room can be path-traced offline once per light source, at full geometric detail. At runtime the saved results are mixed with whatever intensity and colour the simulations give each light at that moment. That gives path-traced indirect light at real-time cost, and it stays physically honest, because the simulations still decide how bright each light is.

This plan adds that capability to simbiguity as a reusable building block for any room.

## Key Decisions

- **Per-light bakes, mixed live.** One set of lightmaps per light (or per light group) rather than one combined bake, so the simulation still drives brightness and colour. Linearity is tested, not assumed.
- **Bake from `TraceScene`, not `GiScene`.** The bake uses the full-geometry path tracer (`trace/`), so real prop shapes, materials and spectra shape the bounce light. That's the whole point.
- **Diffuse and glossy.** Diffuse indirect goes in lightmaps. Glossy and specular indirect goes in baked reflection probes per light, parallax-corrected to the room. Direct light from each source stays live and shadow-mapped, so moving shadows still work.
- **Movable objects** (the walnut box, a door, the poker) sample a baked irradiance volume from the same bakes, so they sit in the same light as the room.
- **Baking runs offline** (an `xtask bake` command), and the results ship as a compact asset, so first load costs no path tracing. It is deterministic and seeded, so the same scene gives the same bake bit for bit.
- **The existing live probes stay** for scenes without a bake.

## Implementation

### 1. Lightmap UVs

**File**: `crates/simbiguity-geometry/src/` (a new module for lightmap unwrapping)

Give meshes a second, non-overlapping UV set packed into an atlas with padding, generated deterministically. Props from `simbiguity-props` and room shells get it automatically. Test the atlas has no overlapping charts, no texel shared by two surfaces, and a texel density within a set ratio across the room.

### 2. The baker

**New file**: `crates/simbiguity-render/src/bake.rs` (and `xtask` wiring)

For each light, path-trace irradiance into each lightmap texel from the full `TraceScene` with that light alone, at enough samples to converge, with seeded, deterministic sampling. Also bake per-light reflection probes and an irradiance volume for movable objects. Save in a compact, versioned format, with half-float or shared-exponent texels and a size budget per room. Denoising is allowed only if it's measured not to bias the result against a higher-sample bake.

### 3. Runtime mixing

**File**: `crates/simbiguity-render/src/frame.rs`, `site/js/shaders/pbr.frag` (and the command stream as needed)

Add commands to upload bakes and set each baked light's current intensity and colour. The PBR shader sums the per-light lightmaps and reflection probes, weighted by those values, in place of the probe irradiance for baked surfaces. Mirror the shader math in Rust, as the shader-parity work requires.

### 4. Prove it on the flagship room

Bake the flagship room's lights and compare it against its path-traced reference.

## Reused existing code

- `PhotoRenderer` and `TraceScene` in `crates/simbiguity-render/src/trace/` (the path tracer to bake with)
- `ProbeGrid` and the octahedral encoding in `crates/simbiguity-render/src/probes/` (layout for baked irradiance volumes and reflection probes)
- `flip` / `render_reference_with_seed` in `xtask/src/realism.rs` and `xtask/src/realism_render.rs` (scoring, until the public-FLIP plan moves them)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `bakes_add_linearly` | 0 | ≤ 0.01 FLIP | required | sum of per-light bakes vs a single bake with all lights at the same intensities |
| `bake_is_deterministic` | 0 | exact | required | byte difference between two bakes of the same scene and seed |
| `lightmap_charts_overlap` | 0 | exact | required | overlapping texels in the atlas |
| `flagship_room_baked_flip_vs_reference` | ≤ 0.05 | — | target | from 0.10 with live probes |
| `relight_matches_rebake` | ≤ 0.02 | — | target | lamp dimmed to 30% by mixing vs a fresh bake at 30% |
| `baked_frame_time_p99` | ≤ 16.7 ms | — | target | flagship room at 1440p, serial `realtime_budget` group |
| `flagship_bake_size` | ≤ 24 MB | — | advisory | compressed bake asset for the flagship room |

## Scenarios to Demonstrate

- The flagship room at night with only the table lamp, baked: soft bounce light off the wallpaper onto the ceiling, contact shadows under the furniture
- The same room with the lamp dimmed by a slider, relit live from the bakes
- A movable object carried across the room, lit consistently by the baked volume
- Side by side: live probes against bakes against the path-traced reference