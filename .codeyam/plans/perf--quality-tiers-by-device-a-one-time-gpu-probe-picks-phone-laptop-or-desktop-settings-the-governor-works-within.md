---
title: "perf -- Quality tiers by device: a one-time GPU probe picks Phone, Laptop or Desktop settings the governor works within, plus touch walking controls"
mode: ui
createdAt: "2026-12-21T21:09:21Z"
prefix: "perf"
order: 20
source: manual
---

## Summary

Today every visitor gets the same starting point: the walkable 3D demos boot at full render scale, full ray-traced GI, 2048 px sun cascades and 1024 px scanned textures, whether they are on a phone, a thin laptop or a desktop with a discrete GPU. Weaker machines then spend their first seconds stuttering while the quality governor backs off one frame at a time. Phones get no way to walk at all, because walking is keyboard-only (WASD/arrow keys in `site/demos/flagship-room/controls.js`, `site/demos/walk/controls.js` and `site/demos/house/controls.js`).

After this plan, the first visit to a walkable demo runs a short, fixed GPU probe (target ≤ 250 ms) and picks one of three **quality tiers**: **Phone**, **Laptop** (integrated GPU) or **Desktop** (discrete or high-end GPU). The choice is stored in `localStorage`, so later visits start instantly at the right quality. The tier sets the starting render scale, the GI mode, the shadow-map resolution, the scanned-texture size and the pixel-density cap. The existing quality governor still adapts frame by frame, but only within the tier's range. A small HUD line shows "Tier: Laptop (probe 6.2 ms)". A "Re-check device" button and `?tier=phone|laptop|desktop` let you override the choice.

On touch screens, the walkable demos (Flagship Room, Walk, House) get on-screen controls. Drag a thumb-stick in the bottom-left corner to walk, and drag anywhere else to look around. Desktop users see exactly the picture they see today: the Desktop tier is bit-identical to the current `Look::realistic()` and ladder defaults.

## Key Decisions

- **The decision is made in Rust; JS only measures.** A new `simbiguity_render::device_tier` module turns measured facts into a `DeviceTier`. The facts are the probe's median GPU ms, whether the adapter is software, `maxTextureDimension2D`, whether the pointer is coarse, and the screen's physical pixel count. The module then maps that tier to `TierSettings`. It is a pure function, so tests can feed it hand-picked numbers and check the answer. The JS executors stay thin: they run the probe, read adapter info (already gathered by `isSoftwareExecutor` / `describeRendererBackend` in `site/js/renderer-select.js`) and write to storage.
- **The probe is a fixed workload drawn through the normal draw-command path.** It is a fixed teaching scene at a fixed 512×512 offscreen size, rendered 12 times. We take the median GPU time from `GpuTimer` (`site/js/gpu-timer.js`, using timestamp-query or `EXT_disjoint_timer_query_webgl2`). Where no timer exists, we use the wall time of `onSubmittedWorkDone` / a 1-pixel readback. We use the median, not the mean, so one hitch cannot push a desktop down to Phone.
- **Thresholds are calibrated to the reference machine, not guessed.** The first milestone records the probe on the reference Mac (Chrome, WebGPU on Apple Metal). It also records it under SwiftShader, which the browser bench already forces (memory: "Browser bench needs NODE_PATH"). The constants are then set so that the reference Mac classifies as **Desktop**, because it is the machine on which today's realism is judged and it must keep today's picture. SwiftShader and any `isFallbackAdapter` classify as **Phone**. Each constant is documented next to the measured probe numbers that justify it.
- **Hard signals beat the timer.** A software adapter means Phone. `maxTextureDimension2D < 8192` caps the tier at Phone. A coarse pointer together with fewer than 2.5 M physical pixels caps it at Laptop or lower. This stops a fast-but-tiny screen from being given Desktop render targets.
- **The tier sets a range; the governor moves within it.** `TierSettings` sets `RenderScaleConfig { min_scale, max_scale }` and a **ceiling rung** for the flagship `QualityLadder`, which never promotes above that rung. The ladder still demotes freely below the ceiling. Tier presets:

  | Tier | max / min render scale | GI | Sun cascades | Scanned textures (`maxMip`) | DPR cap |
  |---|---|---|---|---|---|
  | Desktop | 1.0 / 0.5 (today) | ladder ceiling `Full` (today) | 2048 | 1024 | none (today) |
  | Laptop | 0.85 / 0.5 | ceiling `GiScale` (half-axis RT GI) | 2048 | 1024 | 2.0 |
  | Phone | 0.75 / 0.5 | ceiling `ProbeGi` (probe GI; RT GI only on still frames if the adapter supports it) | 1024 | 512 | 1.5 |
- **Storage is versioned and tied to the adapter.** The key is `simbiguity.deviceTier.v1`, and the value is `{tier, probeMs, adapterKey}`. `adapterKey` is the `describeRendererBackend(exec).detail` string. When a different GPU, browser or backend appears, the probe re-runs. We store nothing else and nothing that identifies the user.
- **Testing is deterministic by construction.** `?tier=<name>` skips both the probe and storage. `#tierProbeMs=<ms>` injects a probe result that still goes through the Rust classifier, so a capture can show exactly what a 20 ms probe produces. Storage, `navigator.gpu` and the timer are injectable, following the `options.gpu` / `options.search` pattern that `pickExecutor` already uses. Scenarios and Node tests therefore never depend on the real GPU.
- **Speed guard and realism guard.** Speed: the probe is a one-time cost bounded at ≤ 250 ms (target), and 0 ms on later visits. Realism: Desktop `TierSettings` must equal today's defaults bit-for-bit (a required unit test). Laptop keeps RT GI and 2048 cascades. Phone is the only tier that loses RT GI while walking, which matches what the governor already falls back to under load.
- **Scope of this first milestone.** It covers the three walkable demos (flagship-room, walk, house). Follow-ups are named but not built here: applying tiers to the other 75 demos through `Look::for_tier`, a tier-aware asset manifest that skips downloading 1024 px mips on Phone, and haptic or gyro look on phones.
- **This builds on queued plans and does not duplicate them.** `perf--walking-stays-sharp-the-quality-governor-judges-walking-by-walking-frames-steps-one-rung-at-a-time-and-climbs-back` reorders and re-tunes the ladder's rungs. This plan only adds a ceiling, which is orthogonal to that work, so there is no hard dependency. If that plan lands first, the ceiling simply clamps its new `promote` path.

## Implementation

### 1. Device tier classifier and tier presets in the renderer

**New file**: `crates/simbiguity-render/src/device_tier.rs`

- `pub enum DeviceTier { Phone = 0, Laptop = 1, Desktop = 2 }` with `code()` / `from_code()`.
- `pub struct TierProbe { probe_ms: f64, software: bool, max_texture_dim: u32, coarse_pointer: bool, physical_pixels: u32 }`.
- `pub fn classify(p: &TierProbe) -> DeviceTier`. It applies the hard signals first, then the `PROBE_DESKTOP_MAX_MS` / `PROBE_LAPTOP_MAX_MS` thresholds. Non-finite or ≤ 0 `probe_ms` gives `Laptop`, a safe middle.
- `pub struct TierSettings { max_scale, min_scale, shadow_cascade_size, max_texture_mip, dpr_cap, ladder_ceiling_code }` and `pub fn settings(tier) -> TierSettings`.
- Register it in `crates/simbiguity-render/src/lib.rs`. Doc comments explain why a probe beats user-agent sniffing.

Tests (each with a `///` description): `desktop_tier_matches_todays_defaults`, `software_adapter_is_always_phone`, `small_texture_limit_caps_at_phone`, `coarse_small_screen_caps_at_laptop`, `probe_thresholds_split_three_tiers`, `bad_probe_falls_back_to_laptop`.

### 2. Apply a tier to the shared Look

**File**: `crates/simbiguity-render/src/look.rs`

Add `Look::for_tier(self, tier: DeviceTier) -> Look`. It rebuilds `governor` with `RenderScaleGovernor::new(RenderScaleConfig { max_scale, min_scale, ..Default })`, so the scale starts at the tier's `max_scale`. `shadow_budget`, `flags` and `post` stay unchanged. Desktop returns `self` unchanged.

Tests: `look_for_desktop_tier_is_realistic`, `look_for_phone_tier_starts_at_three_quarter_scale`.

### 3. Quality-ladder ceiling and flagship bridge exports

**File**: `crates/simbiguity-render-wasm/src/flagship/governor.rs`

Add a `ceiling: QualityRung` field (default `Full`) and `QualityLadder::with_ceiling(rung)`. Every promotion path (`step_still`, `step_moving_calm`, `sync_render_scale`) clamps to `max(rung.promote(), ceiling)`. Demotion is unaffected. `QualityState` gains `ceiling`, and `shadow_resolution` uses `min(rung, ceiling-implied)`.

**File**: `crates/simbiguity-render-wasm/src/flagship_controls.rs`

Add two exports, using only `u32`/`f64`/`i32` as allowed by `repo-rules/src/bridge_headers.rs`:

- `render_flagship_set_tier(handle: u32, tier: u32) -> i32`, which applies `Look::for_tier` and the ladder ceiling and refreshes readouts.
- `render_tier_classify(probe_ms: f64, software: u32, max_texture_dim: u32, coarse: u32, physical_pixels: u32) -> u32`. It has no handle, so walk/house can call it too.

Regenerate the export lists and headers with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.

Tests: `ladder_never_promotes_above_ceiling`, `ladder_still_demotes_below_ceiling`, `set_tier_desktop_is_noop`, `tier_classify_bridge_matches_rust`.

### 4. Probe, storage and override module in JS

**New file**: `site/js/device-tier.js`

`resolveDeviceTier({ exec, wasm, storage = globalThis.localStorage, search, hash, runProbe, now })` resolves in this order:

1. `?tier=`
2. `#tierProbeMs=` (sent to `render_tier_classify`)
3. A stored record whose `adapterKey` matches
4. `runProbe(exec)` (12 frames of a fixed draw buffer at 512², median of `GpuTimer` samples)

It returns `{ tier, probeMs, source: "override" | "injected" | "stored" | "probed" }`. It also writes `doc.body.dataset.deviceTier` and `#r-tier`. The function reads `maxTextureDimension2D` from `adapter.limits` (WebGPU) or `MAX_TEXTURE_SIZE` (WebGL2), and `coarse_pointer` from `matchMedia("(pointer: coarse)")`.

`surfaceOptionsFromHash` in `site/js/texture-assets.js` gains an optional `defaultMaxMip` argument. An explicit `#maxMip=` still wins over it.

Tests go in `site/js/device-tier.test.js`. They use fake storage and a fake probe, following the injection style of `site/js/renderer-select.test.js`.

### 5. Wire tiers into the three walkable demos

**File**: `site/demos/flagship-room/session.js`

After `pickExecutor`, await `resolveDeviceTier`, then:

- call `view.setTier(tier)` (added in `site/js/flagship-bridge.js`);
- clamp `effectiveDpr` (`site/demos/flagship-room/baked.js`) to the tier's `dpr_cap`;
- pass `maxMip` into the texture stream;
- add a "Re-check device" button that clears the key and reloads.

Walk (`site/demos/walk/demo.js`, which sizes the canvas from `window.devicePixelRatio * pacer.scale`) and House (`site/demos/house/demo.js`) get the same DPR cap and render-scale start, through their existing governor calls.

### 6. Touch walking controls

**New file**: `site/js/touch-walk.js`

`bindTouchWalk(canvas, { onMove(forward, strafe), onLook(dYaw, dPitch) })` works as follows:

- A first touch inside the bottom-left 35 % × 45 % region becomes a virtual stick with a 56 px radius and a dead zone of 0.15. It outputs analog `forward, strafe ∈ [-1, 1]`.
- Any other touch drags to look, using each demo's existing rad-per-px.
- It is multi-touch aware: one pointer on the stick and one looking at the same time, tracked by `pointerId`. It only handles `pointerType === "touch"`, so mouse drag-look stays exactly as it is.
- The stick is shown when `(pointer: coarse)` matches or the tier is Phone. It is drawn as a CSS overlay `<div>`, not inside the renderer. Its hit target is at least 48 px. `touch-action: none` is already set on these canvases.

The analog vector feeds the existing step calls: `view.step(forward, strafe, dt)` in `flagship-bridge.js`, `frameIntent` in walk's `controls.js`, and House's `bindWalkLookInput`. Touch and keys are summed and then clamped to [-1, 1].

Pure helpers `stickVector(dx, dy, radius, deadZone)` and `regionFor(x, y, w, h)` are unit-tested in `site/js/touch-walk.test.js`.

## Reused existing code

- `RenderScaleGovernor` / `RenderScaleConfig` (`crates/simbiguity-render/src/taa/governor.rs`) are reused unchanged. The tier only chooses the config.
- `QualityLadder` / `QualityRung` (`crates/simbiguity-render-wasm/src/flagship/governor.rs`) provide the rung semantics: `REDUCED_SHADOW_CASCADE_SIZE` = 1024 and `CASCADE_MAP_SIZE` = 2048 come from there. This plan only adds the ceiling.
- `Look::realistic` / `Look::teaching` (`crates/simbiguity-render/src/look.rs`): `for_tier` starts from them.
- `isSoftwareExecutor`, `describeRendererBackend` and `pickExecutor` (`site/js/renderer-select.js`) already read WebGPU adapter info and the WebGL `UNMASKED_RENDERER_WEBGL`, and already request `timestamp-query`.
- `GpuTimer` (`site/js/gpu-timer.js`) provides the probe's GPU timings.
- The `maxMip` streaming cap in `streamSbtexBundle` / `surfaceOptionsFromHash` (`site/js/texture-assets.js`) means Phone stops streaming at the 512 tier, with no new asset format.
- `bindPointerLook` / `bindWalkKeys` (`site/demos/flagship-room/controls.js`), `bindWalkLookInput` (`site/demos/house/controls.js`) and `frameIntent` (`site/demos/walk/controls.js`) are the existing input paths the touch stick feeds.
- The deterministic replay pattern of `replayGovernorHash` (`site/demos/flagship-room/quality.js`) is the model for `#tierProbeMs=`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| desktop_tier_matches_todays_defaults | 1 | exact | required | Realism guard: Desktop settings equal today's Look/ladder bit-for-bit (max_scale 1.0, cascades 2048, maxMip 1024, ceiling Full) |
| software_adapter_is_always_phone | 0 | exact | required | Tier code 0 for any probe_ms when software = 1 |
| probe_thresholds_split_three_tiers | 3 | exact | required | Three hand-picked probe values give three distinct tiers |
| ladder_never_promotes_above_ceiling | 2 | exact | required | Ceiling GiScale: 200 calm still frames end at rung code 2 |
| ladder_still_demotes_below_ceiling | 5 | exact | required | Overload under a Laptop ceiling still reaches ProbeGi (code 5) |
| look_for_phone_tier_starts_at_three_quarter_scale | 0.75 | exact | required | Governor scale right after `for_tier(Phone)` |
| reference_mac_probe_classifies_desktop | 2 | exact | target | Measured once on the reference Mac; keeps today's picture there |
| tier_probe_wall_ms | ≤ 250 | +50 | target | First-visit probe cost on the reference Mac (12 frames at 512²) |
| stored_tier_resolve_ms | ≤ 2 | +1 | advisory | Second visit reads localStorage; no probe |
| phone_tier_flagship_walk_fps | ≥ 30 | 5 | advisory | Speed guard on a mid-range phone (manual); SwiftShader capture is only a smoke check |
| touch_stick_full_deflection_forward | 1.0 | 0.01 | required | `stickVector(0, -56, 56, 0.15)` gives forward 1.0, strafe 0 |
| touch_stick_dead_zone_is_still | 0 | exact | required | Deflection below 15 % of the radius gives a (0, 0) move |

## Scenarios to Demonstrate

1. **Flagship Room, Desktop tier (`?tier=desktop`).** The HUD shows "Tier: Desktop (override)" and "Full (RT GI)" at 100 %. The picture is identical to today's capture.
2. **Flagship Room, Laptop tier (`#tierProbeMs=9`).** The HUD shows "Tier: Laptop (probe 9.0 ms)". The render scale starts at 85 %, GI shows the half-scale RT rung, and the governor never climbs above it.
3. **Flagship Room, Phone tier (`?tier=phone`) at a 390×844 coarse-pointer viewport.** The HUD shows "Tier: Phone". GI is probe GI, cascades are 1024, the surfaces readout reports textures capped at 512, and the thumb-stick overlay is visible at the bottom left.
4. **Walk demo on touch.** At a 390×844 viewport with touch emulation, a scripted drag on the stick moves the camera forward. A second-finger drag turns the view, and both work at the same time.
5. **Stored tier on second visit.** With `simbiguity.deviceTier.v1` pre-seeded as Laptop with a matching `adapterKey`, the HUD shows "Tier: Laptop (stored)" and no probe runs. Clicking "Re-check device" clears the key and shows "probed" after the reload.