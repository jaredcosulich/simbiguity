---
title: "perf -- Caustics in rooms: sunlight focused through the bottle and a water glass onto the table, live from a cached light-space photon map and sharp in photo mode"
mode: ui
createdAt: "2026-12-21T21:23:16Z"
prefix: "perf"
order: 31
source: manual
---

## Summary

Stand by the writing table in the Flagship Period Room at noon. Today the green glass bottle throws a solid black shadow, the same black a block of wood would throw. Real sunlight through glass looks different. The bottle's shadow should be a deep green tint with a bright, wavy streak of focused light inside it. A glass of water should focus the sun into a bright line on the tablecloth about two glass-radii behind it. At golden hour both stretch into long amber streaks that can run off the table edge onto the floor.

This plan makes that happen in two places:

- **While walking.** A light-space **caustic map** shows the focused light. Sunlight on diffuse surfaces does not depend on where the camera is, so the map is rebuilt only when the sun or the glass moves. Walking pays for one extra texture lookup per pixel. On a preset change, WebGPU rebuilds the map by firing about 262 k sun "photons" through the glass. On WebGL2 the same Rust code builds it once in the room worker.
- **In photo mode.** Today neither path tracer can draw sun caustics at all. The sun is a delta light (`LightSource::Sun` stays analytic in `collect_scene_lights`), and the glass blocks the sun's shadow ray in both `direct_analytic_inner` (CPU) and `occluded_scene` (`pathtrace.wgsl`). A camera-side path tracer cannot find a 0.5° sun through a glass lens. Photo mode therefore switches to light tracing: the same photon pass runs at 2048² with jittered photons accumulated over passes, and the sun's shadow ray passes through glass and reads that map. Glass now dims the sun by its true Fresnel and absorption loss instead of blackening it, and sharp, slightly rainbow-edged caustics appear in the still.

A small HUD line reports what is happening, for example `Caustics: live · WebGPU 512² · rebuilt 2.1 ms` or `Caustics: CPU (WebGL2) · 256²`.

## Key Decisions

- **One estimator for live and photo modes: a light-space transmittance-ratio map.** For a directional sun, emit photons on a regular grid across the light-space footprint of every transmissive caster. Each photon crosses the glass along its transmitted branch, carrying the deterministic weight `(1 − F)` at each interface (`fresnel_dielectric_exact` in `brdf.rs`) times Beer–Lambert absorption over the path length inside the glass. It is then splatted bilinearly at the light-space `uv` of the first opaque surface it hits.
  - The map stores `E_through_glass / E_unobstructed` per texel, in RGB.
  - Texels the glass does not cover receive their own straight photon with weight 1, so they read **exactly 1.0**. Outside the map, the lookup returns 1.0.
  - The surface shader multiplies the sun term by this ratio, after the opaque shadow test.
  - Transmissive nodes stop casting opaque sun shadows only when a map is bound (`shadow_pass::casts_shadow`). Without a map, today's behaviour is unchanged.
  - The pattern copies the cloud shadow: `push_cloud_shadow_uniform` → `u_cloudShadow` in `pbr.wgsl` already multiplies `eBack` for `lightKind == 0` by a light-space texture.
- **Deterministic by construction.**
  - Emission is a fixed grid. Photo mode adds jitter from the seeded `Rng`, offset by the pass index.
  - The weighting has no Russian roulette.
  - Accumulation uses fixed-point `u32` atomics, the same `ACCUM_SCALE = 65536` scheme as `site/js/shaders/wgsl/caustics.wgsl`. Integer addition does not depend on order, so GPU dispatch order cannot change a bit.
  - The CPU reference quantizes the same way.
- **View-independent, so cached.** Rust owns a `caustic_revision` (sun direction, caster transforms, material IORs). The map is rebuilt only when it changes. While walking the rebuild count stays 0, which is the speed guard for the live mode. The queued walkable-world plan's moving sun (`perf--one-walkable-world-step-out-of-a-furnished-cottage-onto-the-landscape-under-one-live-sun-with-exterior-portals`) bumps the revision at most once per sun step, and WebGPU absorbs that cost.
- **Exact geometry, not a screen-space trick.** The WebGPU photon pass traces against the packed WGPT triangle BVH that ReSTIR GI already uploads (`uploadTraceScene` in `site/js/wgpu-restir-gi.js`). It copies the traversal from `pathtrace.wgsl` the same way `restir_gi.wgsl` does. Refraction uses interpolated vertex normals (`intersect.rs` already interpolates `tri.n`), so a lathed bottle gives smooth caustic curves, not 20 facet beams.
- **Dispersion.** When a material's Cauchy `dispersion > 0` (the `Bsdf::Dielectric` field), each photon is traced three times at the R/G/B wavelengths of `wavelength_rgb`, so crystal and glass edges pick up colour fringes. If a spectral photo mode plan is queued, photo mode switches to its hero-wavelength sampling; the map format (RGB ratio) does not change.
- **Builds on the queued photo mode.** `perf--photo-mode-in-every-3d-demo-a-still-camera-refines-into-a-webgpu-path-traced-photo-with-a-measured-noise-readout` owns the stillness gate and the noise estimator. This plan only adds the caustic map to the photo trace, as a bound texture plus the change to the sun shadow ray. It works with the flagship's existing manual photo button too, so it does not depend on that plan.
- **Scope of the first milestone:** sun caustics only, in the flagship room, through the bottle and a new water tumbler. Follow-ups:
  - caustics from the lamp and sphere lights (needs a point-light cube or paraboloid map);
  - caustic light feeding ReSTIR GI bounces;
  - glazing the sash window, which `layout.rs` builds with `glazed: false`. Flat panes give a uniform 0.92 ratio and old crown glass would give rippled floor caustics, but this changes the portal light and needs its own FLIP check;
  - adoption in the house and the queued real-rooms demos (`perf--real-rooms-everywhere-the-box-room-demos-get-furnished-finished-rooms-from-the-prop-kit`).
- **Known approximation, measured rather than hidden.** A photon that bends into a region the straight sun ray cannot reach is lost, because the opaque shadow test runs first. Test 4 compares against a brute-force world-space light tracer and records the error.

## Implementation

### 1. Caustic photon tracer and light-space map (CPU reference)

**New file**: `crates/simbiguity-render/src/trace/caustic_map.rs`
**File**: `crates/simbiguity-render/src/trace/mod.rs`

Add three items:

- **`CausticFrame::fit(scene, sun_dir, texels)`.** It builds an orthonormal light basis. It projects the world AABBs of nodes where `material.is_transmissive()` onto the light plane and pads them by `caster_height × tan(45°)` so light focused outside the shadow is still caught. It returns the `uv` transform plus a `revision: u64` hash.
- **`CausticMap::trace_cpu(&TraceScene, &CausticFrame, photons_per_texel, seed)`.** Each photon walks the glass by nearest-hit `intersect` calls (at most 8 interfaces, with total internal reflection followed). It applies `(1 − F)` and Beer–Lambert using the `Bsdf::Dielectric` attenuation, then accumulates into `u32` fixed point.
- **`ratio_at(world_pos) -> [f32; 3]`.**

All items get teaching doc comments. Tests with hand-computed answers:

- A smooth n = 1.5 pane at normal incidence transmits (1 − 0.04)² = 0.9216.
- A water cylinder (n = 1.333) focuses paraxial photons at f = nR / (2(n − 1)) = 2.0 R from its axis.
- Texels with no glass read exactly 1.0.
- Power balances: Σ(ratio − 1)·area = −(reflected + absorbed).
- Two runs are bit-identical.

### 2. Live surfaces read the map (both executors)

**File**: `crates/simbiguity-render/src/commands.rs`
**File**: `crates/simbiguity-render/src/pipeline.rs`
**File**: `crates/simbiguity-render/src/frame.rs`
**File**: `crates/simbiguity-render/src/shadow_pass.rs`
**File**: `site/js/shaders/wgsl/pbr.wgsl`
**File**: `site/js/shaders/pbr.frag`

- Add `Uniform::CausticMap` (light-basis origin and scale, plus an active flag) and `CAUSTIC_MAP_TARGET`, mirroring `Uniform::CloudShadow` / `CLOUD_SHADOW_TARGET`.
- In `frame.rs`, add `push_caustic_map_uniform` next to `push_cloud_shadow_uniform`. Emit a `Program`-less caustic pass op only when `scene.caustics` carries a new revision.
- `casts_shadow` excludes transmissive nodes when a map is active.
- In `pbr.wgsl` and `pbr.frag`, the `lightKind == 0` branch multiplies `eBack` by `textureSampleLevel(caustic)` after the cloud-shadow factor.
- Texture slot: indoor scenes have no clouds and no projector. Pick the slot by a Rust policy with a unit test: the caustic map shares `t_projMap` only when neither clouds nor a projector is active, and otherwise gets a dedicated binding.

### 3. WebGPU photon pass, plus a WebGL2 CPU fallback

**New file**: `site/js/shaders/wgsl/caustic_photons.wgsl`
**New file**: `site/js/wgpu-caustic-map.js`
**File**: `site/js/wgpu-dispatch.js`
**File**: `site/demos/flagship-room/room-worker.js`

- **`caustic_photons.wgsl`.** It has three entry points: `clear_caustics`, `trace_photons` and `resolve_ratio`.
  - `clear_caustics` and `resolve_ratio` follow `caustics.wgsl`'s clear, splat and resolve structure.
  - `trace_photons` uses `pathtrace.wgsl`'s `intersect_scene` and `fresnel_dielectric_exact` on the WGPT buffers.
  - `resolve_ratio` writes an `rgba16float` ratio texture.
- **`wgpu-caustic-map.js`.** `WebGpuCausticEngine.dispatch(encoder, frameParams)` is replay only: Rust decides when to dispatch and with what frame. It is dispatched from `wgpu-dispatch.js` when the caustic op appears, before the main scene pass.
- **WebGL2 fallback.** `room-worker.js` calls a new `render_flagship_caustic_map_cpu` bridge export, which runs `trace_cpu` at 256², and posts the bytes for a texture upload.
- **Bridge work.** Regenerate the exports and headers with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.

### 4. Photo mode: the sun's shadow ray passes through glass and reads the map

**File**: `crates/simbiguity-render/src/trace/integrator.rs`
**File**: `crates/simbiguity-render/src/trace/intersect.rs`
**File**: `site/js/shaders/pathtrace.wgsl`
**File**: `site/js/webgpu-photo.js`

- **`intersect.rs`.** Add `occluded_opaque`, which skips triangles whose material is transmissive.
- **`integrator.rs`.** In `direct_analytic_inner`, the `LightSource::Sun` arm uses `occluded_opaque` and multiplies by `ratio_at(hit_point)` when the `TraceScene` carries a map.
- **`pathtrace.wgsl`.** Mirror that change in its sun NEE.
- **`webgpu-photo.js`.** At photo start, build a 2048² map with 16 jittered photons per texel, accumulated over the first passes and seeded by `pixel_seed_with`, then bind it.
- **Double counting.** None is possible: the sun is a delta light, so camera paths never produce light → glass → diffuse paths. The map adds exactly the missing transport.
- **Validation test.** A brute-force world-space light tracer, used only in tests (photons splatted into a world-space hash grid around the receivers of `glass_of_water_scene`), is the reference for the map-based estimate.

### 5. The flagship gets real caustic casters

**File**: `crates/simbiguity-props/src/clutter.rs`
**File**: `crates/simbiguity-render-wasm/src/flagship_scene/fixtures.rs`

- **`clutter::bottle`.** Make it hollow: an outer profile plus an inner profile 3 mm in, as `hollow_bottle_mesh` in `glass_scenes.rs` does. Raise its lathe segments from 20 to 48. Today it is a solid 20-segment lathe.
- **New `clutter::tumbler(seed, fill)`.** A 2 mm-walled "glass" tumbler, 0.035 m in radius and 0.10 m tall, with a separate closed "water" volume 0.3 mm inside the wall. This is the standard air-gap approximation, because both tracers track one medium at a time.
- **Placement.** In `place_desk_and_wall_clutter`, put the tumbler at `[1.22, TABLE_HEIGHT, 0.40]`. At noon the sun (`apply_noon`, direction (0.74, 0.56, −0.37)) reaches the table through the east window there. The bottle's 0.29 m height already casts a shadow about 0.43 m long.
- **HUD.** Show a `r-caustics` HUD line built from a Rust status string.

### 6. Real-GPU measurement and realism guard

**File**: `site/demos/flagship-room/session.test.js`
**File**: `docs/webgpu-report.md`

- **Browser checks** (headless Chrome, WebGPU on Metal):
  - the caustic map rebuild count stays 0 across a 120-frame walk;
  - the rebuild time on a preset switch is measured from GPU timestamps;
  - the GPU map matches the CPU map;
  - the shadow centroid of the noon bottle is greener than red.
- **Realism guard.** `flagship_realism_flip_unchanged` keeps the room-wide FLIP within the board tolerance (`perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them`). After the caustics land, the reference image is re-rendered once with the new photo mode, and the live view must match it.
- **Report.** Add a "Caustics" row to `docs/webgpu-report.md` with the measured numbers. The queued `perf--real-gpu-checks-on-every-pull-request-health-sweep-and-flagship-walk-on-the-macos-runner-with-a-before-after` will then run it on every PR.

## Reused existing code

- `site/js/shaders/wgsl/caustics.wgsl` and `GpuCausticsSim` (`site/js/gpu-caustics-sim.js`): fixed-point `u32` atomic accumulation (`ACCUM_SCALE = 65536`), clear, splat and resolve passes, and per-channel RGB refraction. Today the caustics demo runs a 512² splat on WebGPU at 59.9 fps (p95 16.8 ms, survey 2026-12-21). This plan generalises that heightfield splat to meshes in light space.
- `caustic_channel_with_scratch` / `fresnel_transmittance` in `crates/simbiguity-optics/src/caustics.rs`: the energy-conserving bilinear splat and the ratio convention (`CausticMap::ratio`). They are ported, not depended on, because `simbiguity-render` must not depend on a simulation crate.
- `push_cloud_shadow_uniform` / `encode_cloud_shadow_pass` in `crates/simbiguity-render/src/frame.rs`, and the `u_cloudShadow` sun multiply in `pbr.wgsl`: the template for a light-space texture that scales the sun.
- `TraceScene`, `Bvh` intersection and interpolated normals (`crates/simbiguity-render/src/trace/intersect.rs`), `from_material` (on `Bsdf`) dielectric attenuation and dispersion (`crates/simbiguity-render/src/trace/bsdf.rs`), `fresnel_dielectric_exact` (`crates/simbiguity-render/src/brdf.rs`) and `wavelength_rgb` (`crates/simbiguity-render/src/trace/integrator.rs`).
- The WGPT packed scene and BVH (`crates/simbiguity-render/src/trace/gpu_pack.rs`), already uploaded to the GPU for ReSTIR GI by `uploadExecutorTraceScene` (`site/js/wgpu-restir-gi.js`), and the traversal in `site/js/shaders/pathtrace.wgsl`.
- `PhotoRenderer` / `pixel_seed_with` (`crates/simbiguity-render/src/trace/photo.rs`) and `site/js/webgpu-photo.js` for photo mode.
- `hollow_bottle_mesh` and `glass_of_water_scene` (`crates/simbiguity-render-wasm/src/glass_scenes.rs`): the hollow-glass profile and the validation scene. Its comment "photo mode shows the caustic" only holds today because a large sphere bulb stands in for the light. Test 4 makes it true for the sun.
- Completed plans this builds on: `photorealistic-3d-sunlit-pool-with-dispersive-rgb-spectral-caustics`, `glass-and-water-you-can-see-through-refraction-frosted-glass-absorption-by-thickness-and-dispersion`, `add-webgpu-compute-photo-mode-for-gpu-path-traced-stills` and `reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flat_pane_transmits_fresnel_squared` | 0.9216 | ±1e-4 | required | n = 1.5 smooth pane, normal incidence: (1 − 0.04)², no absorption |
| `uncovered_texels_read_exactly_one` | 1.0 | ±0 | required | texels with no glass in the sun's path are unchanged |
| `caustic_power_balances_transmittance` | 1.0 | ±1e-6 | required | Σ ratio·area over the map ÷ (footprint area − reflected − absorbed) |
| `water_cylinder_focuses_at_two_radii` | 2.0 | ±0.06 | required | peak distance from the axis in units of R, paraxial photons (\|y\| ≤ 0.2 R), n = 1.333 → f = nR / (2(n − 1)) |
| `caustic_map_bit_identical_twice` | 0 | ±0 | required | differing `u32` accumulator words between two runs with the same seed |
| `photo_sun_through_pane_matches_fresnel` | 0.9216 | ±0.002 | required | `direct_analytic_inner` sun term behind a pane ÷ the unobstructed term |
| `photo_caustic_matches_brute_force_light_tracer` | ≤ 0.08 | — | target | FLIP of the map-based photo vs the world-space light-tracer reference on `glass_of_water_scene` with the sun |
| `bottle_shadow_is_green` | ≥ 1.5 | — | target | G / R of the ratio map averaged over the noon bottle shadow |
| `gpu_caustic_map_matches_cpu` | ≤ 0.02 | — | target | mean absolute ratio difference, WebGPU f32 vs CPU f64 at 256² |
| `caustic_map_rebuilds_while_walking` | 0 | ±0 | target | rebuilds during a 120-frame `W` walk at noon |
| `caustic_map_rebuild_ms` | ≤ 3.0 | — | target | 512² WebGPU rebuild on a preset switch, GPU timestamps, reference Mac; `#[ignore = "realtime_budget"]`-style serial browser group |
| `walking_frame_cost_with_caustics` | ≤ 0.5 | — | advisory | added p95 ms per walking frame vs caustics off (one texture sample in the sun branch) |
| `flagship_realism_flip_unchanged` | ≤ 0.05 | — | target | room-wide live vs re-rendered reference; guards that removing the black glass shadows did not shift the rest of the room |

## Scenarios to Demonstrate

- **Flagship room, noon, standing at the writing table.** The bottle's shadow is translucent green with a bright curved streak. The water tumbler throws a bright line about 7 cm behind it. HUD: `Caustics: live · WebGPU 512²`.
- **Flagship room, golden hour.** Long amber caustic streaks stretch across the tablecloth toward the room.
- **Same view, walking with `W`.** The caustics stay fixed to the table and do not shimmer. The rebuild counter does not move.
- **Same view in photo mode.** After refining, the caustic edges are sharp. Crystal and glass show faint colour fringes. Behind the glass, the sun is dimmed (by the measured 0.92 Fresnel loss for clear glass), not blacked out.
- **WebGL2 fallback (`?renderer=webgl2`).** The same caustic pattern appears at 256². HUD: `Caustics: CPU (WebGL2) · 256²`.