---
title: "perf -- Guided realism tours: a 'Take the tour' camera path in five 3D demos that doubles as the fixed route for frame-time, picture and realism checks"
mode: ui
createdAt: "2026-12-21T21:21:15Z"
prefix: "perf"
order: 32
source: manual
dependsOn: ["perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner"]
---

## Summary

Five 3D demos get a **"Take the tour"** button: Flagship Period Room, House, Walk, Forest and Caustics. Press it and the camera glides along a hand-picked path: through the doorway, past the curtain, round the table, then a slow orbit of the stand or pool. It pauses briefly at named viewpoints ("window light", "red wall bleed"), so a learner sees the parts of the scene that show off the physics. Any drag, key press or click hands the camera straight back.

Each tour is also the fixed route our tests follow. The 2026-12-21 survey measured all five demos at a steady 59.9 fps while **idle** (p95 16.7–16.8 ms), but a still camera hides the cost of moving. The flagship room took 155 ms per frame for ReSTIR GI with a 133 ms worst frame even at rest, and its walk runner currently moves it with random-ish key holds (`performScriptedWalk` in `scripts/browser-bench/walk.js`). A tour is the same path, frame for frame, on every run. So frame time, black/frozen/blurry/speckle picture metrics and realism captures are all measured along one repeatable route, and pictures from two builds can be compared at exactly the same viewpoints.

## Key Decisions

- **Tour keys live in their own `site/demos/<slug>/tour.toml`, not in `demo.toml`.** `parse_demo_toml` (`repo-rules/src/readme_demos_parse.rs`) only accepts `key = value` lines and rejects table headers. Tours need `[[key]]` and `[[stop]]` arrays of tables, the same shape `parse_timing_inventory` (`repo-rules/src/timing_inventory.rs`) already reads by hand. A tour file holds:
  - `kind = "walk" | "orbit"`;
  - a `hash` that pins the demo's state (for example `#preset=noon`);
  - keys at times in seconds, with a pose: walk is `x y z yaw_deg pitch_deg`; orbit is `yaw_deg pitch_deg distance target_y`;
  - named stops with a hold length in frames.
- **Rust computes the path and JS only replays it.** A new `simbiguity_anim::CameraTour` samples the path. `cargo xtask tours` bakes it at a fixed 60 Hz into `site/demos/<slug>/tour.json`: one pose per frame plus stop frame ranges. The JS player indexes that array the way the executors replay a command buffer. This needs:
  - no new wasm module or fetch;
  - no spline maths in JS;
  - no new bridge export for the four demos that already take absolute poses (`walk_set_pose`, `house_set_pose`, `plants_forest_set_camera`, `optics_caustics_set_camera`).

  The baked file is the contract every runner shares. A freshness test fails when `tour.toml` changes without a re-bake, as the `headers` and `exports` checks do for bridges.
- **The path is a centripetal Catmull-Rom spline (α = 0.5), re-timed by arc length.**
  - Centripetal parameterisation never forms cusps or loops on unevenly spaced keys (Yuksel et al., 2011).
  - Arc-length re-timing gives a constant walking speed between stops, so frame cost reflects the scene and not the camera speeding up.
  - Yaw is unwrapped before fitting, so 350° → 10° turns +20°, not −340°.
  - Pitch is clamped to the camera's own limits: `FirstPersonCamera::max_pitch` and `OrbitCamera::min_pitch`/`max_pitch` in `crates/simbiguity-render/src/camera.rs`.
  - `simbiguity-anim` already has keyframe tracks, easing curves and `Lerp` (`crates/simbiguity-anim/src/track.rs`, `crates/simbiguity-anim/src/easing.rs`, `crates/simbiguity-anim/src/lerp.rs`), but a track is piecewise-eased, not C¹-smooth. That is fine for UI tweens but gives a visible velocity jolt at every key on a camera.
- **There are two clocks over one pose stream:**
  - **Time clock**, used by the "Take the tour" button: frame index = `round(elapsed_s × 60)`, with `elapsed` advanced by the real frame delta clamped to `MAX_FRAME` (0.1 s, `site/js/demo-clock.js`). A slow machine skips poses and still finishes in the tour's real duration.
  - **Frame clock**, used by tests (`?tour=<name>&tourClock=frame`): exactly one pose per rendered frame. Pose `k` is identical on every machine and every run, whatever the fps. rAF intervals then measure what each pose costs, not where the camera happened to be.

  Stops hold the pose for `hold` frames under both clocks, so TAA history and exposure settle. The player then sets a new `data-tour-stop="<name>"` attribute on `<body>` for the harness to capture.
- **The tour hands the camera back on any input.** A `pointerdown`, `keydown` or `wheel` ends it and leaves the camera where the tour stopped. The URL hash is not rewritten mid-tour, so links stay stable.
- **The flagship room is the only demo that needs a new export.** It only has delta controls: `render_flagship_look` and `render_flagship_step` in `crates/simbiguity-render-wasm/src/flagship_controls.rs`. `render_flagship_set_pose` places the character controller and camera, and tells the quality governor the camera is moving. Today `FlagshipView::step` decides `still_mode` from `forward`/`strafe` input only, so a tour would otherwise run at full ray-traced quality as if still.
- **Picture checks depend on the scorecard plan** (`perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner`). Its new picture-metrics module scores the frames captured at stops. The health-sweep plan's per-demo `interaction` gains a new tour kind, used where a demo has a tour. The realism-board plan's per-demo "capture pose" becomes a named tour stop. Both are named here as follow-ups, not prerequisites.
- **Speed and realism guards:**
  - Tour data downloads only when the button is pressed or `?tour=` is present (0 extra bytes on a normal load). Each baked file stays under 64 KB.
  - The flagship tour's first stop reproduces the curated `#preset=noon` realism capture (`demo_capture_spec` in `xtask/src/realism_builders.rs`), so FLIP at that stop must stay within the existing floor.
- **Follow-ups:**
  - tours for the remaining ~40 3D demos;
  - deterministic simulation time during frame-clock tours (curtain cloth and caustic ripples still advance by real time, so pictures are compared by metric tolerance, not bit-identically, while **poses** are bit-identical);
  - a narrated caption per stop.

## Implementation

### 1. Centripetal Catmull-Rom spline and `CameraTour`

**New file**: `crates/simbiguity-anim/src/spline.rs`

Add `CatmullRom::centripetal(points: &[[f64; N]])` with:

- `sample(u)`, which treats the first and last points as their own phantom neighbours;
- an arc-length table, `ArcLength::build(&spline, samples_per_segment)`, with `u_at_distance(s)` by bisection.

Everything is `no_std` and uses no libm beyond `simbiguity_math`.

**New file**: `crates/simbiguity-anim/src/tour.rs`

Add:

- `TourKind::{Walk, Orbit}`, `TourKey { t, pose: [f64; 5] }` and `TourStop { name, at_key, hold_frames }`;
- `CameraTour::new(kind, keys, stops) -> Result<CameraTour, TourError>`, which unwraps yaw, validates monotonic times and finite values, and clamps pitch;
- `CameraTour::bake(hz) -> BakedTour { poses: Vec<[f64; 5]>, stops: Vec<(name, first_frame, last_frame)> }`.

Export both from `crates/simbiguity-anim/src/lib.rs`. Tests use a hand-computed square path: 4 m sides walked at 1 m/s should reach each corner at 4 s, 8 s and 12 s.

### 2. `tour.toml` parser and `cargo xtask tours` baker

**New file**: `xtask/src/tours.rs`

Parse `[[key]]` and `[[stop]]` tables in the style of `parse_timing_inventory`. Build a `CameraTour` and write `site/demos/<slug>/tour.json` (poses rounded to 1e-6, stops, `kind`, `hash`, `hz = 60`). Add a `tours_are_fresh` test that re-bakes every `tour.toml` in memory and compares bytes.

**File**: `xtask/src/main.rs`

Add a `Some("tours")` arm next to `exports` and `headers`.

### 3. Absolute pose for the flagship room

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`

Add `FlagshipView::set_pose(eye, yaw, pitch)`. It moves `player` so `player.eye()` equals `eye` and sets `camera`. It sets `still_mode = false` when the pose changed by more than 1e-6 since the last frame, and keeps it there until a call with an unchanged pose. `step(0, 0, dt)` must not flip `still_mode` back while a tour is driving.

**File**: `crates/simbiguity-render-wasm/src/flagship_controls.rs`

Add `render_flagship_set_pose(handle, x, y, z, yaw_rad, pitch_rad)` (C-mappable types only). Rejects non-finite input with `ERR_PARAM`.

**File**: `site/js/flagship-bridge.js`

Add `setPose(...)`, plus a `setPose` case in `site/demos/flagship-room/room-worker.js`. Regenerate headers with `cargo run -p xtask -- headers` and exports with `cargo run -p xtask -- exports`.

### 4. Tour player module and "Take the tour" button

**New file**: `site/js/tour-player.js`

Add `createTourPlayer({ tour, applyPose, clock: "time" | "frame", onStop, onEnd })`, with:

- `tick(realDtSeconds)`, which returns the frame index;
- `cancel()`;
- `bindCancelOnInput(target)`.

It sets new `data-tour-frame` and `data-tour-stop` attributes on `<body>`, and loads `tour.json` lazily with `fetch` only on first play. Node tests (`site/js/tour-player.test.js`) drive both clocks with a fake tour.

**File**: `site/demos/flagship-room/demo.js`

Wire a `#tour` button and the `?tour=` / `tourClock=` query parameters. Each demo maps a pose to its bridge call with a one-line adapter:

- `site/demos/house/session.js` → `view.setPose(x, z, yaw, pitch)`;
- `site/demos/walk/runner.js` → `walk.setPose`;
- `site/demos/forest/demo.js` → `stand.setCamera`;
- `site/demos/caustics/demo.js` → `pool.setCamera`.

### 5. Harness runs tours in frame-clock mode

**New file**: `scripts/browser-bench/tour.js`

Add `measureTour(browser, port, slug, opts)`. It:

- loads `…/demos/<slug>/index.html?tour=main&tourClock=frame<hash>` on `launchRealGpuBrowser` and refuses software adapters (the `isSoftwareAdapterDescription` rule from `scripts/browser-bench/scorecard.js`);
- records rAF intervals per tour segment, split at stops, with the `buildWalkProbeInitScript` probe;
- records the applied pose at every frame (the new `data-tour-frame` attribute) to prove determinism;
- captures the canvas at each tour stop for the scorecard plan's picture-metrics module.

Summaries come from `summarizeSamples` (`scripts/browser-bench/stats.js`).

**File**: `scripts/browser-bench/walk.js`

Under `--tour`, `measureFlagshipWalk` replaces `performScriptedWalk` with the flagship tour. The keyboard walk stays as the default until the scorecard history has one run of both.

**File**: `scripts/realism/capture-demo.js`

Add `--tour-stop <name>`. It opens the demo in frame-clock mode, waits for the new `data-tour-stop` attribute to equal `name`, then runs the existing `readDemoFramesInPage` settle/readback.

### 6. The five tours

**New file**: `site/demos/flagship-room/tour.toml`

Six keys, about 24 s. Stops:

- `noon-entry`, at the curated realism pose;
- `window-light`;
- `curtain-close`, which checks for cloth shimmer;
- `table-detail`, the near-field sharpness test.

Then bake to `site/demos/flagship-room/tour.json`. Matching `tour.toml` + `tour.json` files go in `site/demos/house/`, `site/demos/walk/`, `site/demos/forest/` and `site/demos/caustics/`. Each tour is 15–30 s with 2–4 stops, and each orbit tour sweeps a full 360° of yaw so every side of the scene is measured.

## Reused existing code

- `simbiguity_anim::Lerp`, keyframe tracks and easing (`crates/simbiguity-anim/src/lerp.rs`, `crates/simbiguity-anim/src/track.rs`, `crates/simbiguity-anim/src/easing.rs`). The spline sits beside them, and the easing curves shape the slow-in/slow-out at each stop.
- `FirstPersonCamera` and `OrbitCamera` (`crates/simbiguity-render/src/camera.rs`) for pitch limits and conventions (yaw 0 looks toward −Z, positive yaw turns left).
- Existing absolute pose exports:
  - `walk_set_pose` (`crates/simbiguity-walk-wasm/src/walk.rs`)
  - `house_set_pose` (`crates/simbiguity-house-wasm/src/house.rs`)
  - `plants_forest_set_camera` (`crates/simbiguity-plants-wasm/src/forest_abi_3d.rs`)
  - `optics_caustics_set_camera` (`crates/simbiguity-optics-wasm/src/caustics_abi.rs`)
- `FlagshipView::look_delta`/`step` and `still_mode` (`crates/simbiguity-render-wasm/src/flagship.rs`).
- `launchRealGpuBrowser`, `buildWalkProbeInitScript` and `measureFlagshipWalk` (`scripts/browser-bench/walk.js`); `summarizeSamples` (`scripts/browser-bench/stats.js`); `runFlagshipWalkBench` (`scripts/browser-bench/walk-runner.js`).
- `readDemoFramesInPage` and `buildDemoCaptureUrl` (`scripts/realism/capture-demo.js`); `demo_capture_spec` (`xtask/src/realism_builders.rs`).
- The `[[entry]]` parsing style of `parse_timing_inventory` (`repo-rules/src/timing_inventory.rs`); the `exports`/`headers` subcommand pattern in `xtask/src/main.rs`.
- `MAX_FRAME` (`site/js/demo-clock.js`) for the time clock's frame clamp.
- From queued plans:
  - the picture-metrics module that the scorecard plan adds under `scripts/browser-bench/`, for stop captures;
  - the demo health sweep runner that the health-sweep plan adds, as the follow-up consumer of the tour interaction kind.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `catmull_rom_passes_through_every_key` | 0 | 1e-12 | required | max distance from spline(u_i) to key i |
| `centripetal_spline_has_no_cusp_on_uneven_keys` | 0 | 0 | required | keys spaced 0.1 m then 10 m: no reversal of tangent direction |
| `tour_square_reaches_corners_on_time` | 4 | 0.01 | required | 4 m side at 1 m/s reaches the first corner at t = 4 s (also 8 s and 12 s) |
| `tour_arc_length_speed_is_constant` | ≤ 0.02 | — | required | max relative speed deviation between stops |
| `tour_yaw_takes_short_way_round` | 20 | 1e-9 | required | 350° → 10° turns +20° |
| `tour_bake_is_bit_identical` | 0 | 0 | required | two bakes of the same keys differ in 0 bytes |
| `tours_are_fresh` | 0 | 0 | required | stale `tour.json` files |
| `flagship_set_pose_marks_camera_moving` | 1 | 0 | required | governor sees moving while poses change, still after an unchanged pose |
| `flagship_set_pose_rejects_non_finite` | -1 | 0 | required | `ERR_PARAM` status |
| `tour_player_frame_clock_one_pose_per_frame` | 1 | 0 | required | 100 ticks of any dt advance exactly 100 frames |
| `tour_player_time_clock_finishes_on_time` | 24 | 0.05 | required | seconds of real time for the 24 s flagship tour at 20 fps ticks |
| `tour_player_cancels_on_input` | 1 | 0 | required | pointerdown ends the tour and keeps the last pose |
| `tour_bytes_before_play` | 0 | 0 | required | no tour fetch on a normal demo load |
| `tour_json_bytes_max` | ≤ 65536 | — | target | largest baked tour file |
| `tour_pose_sequence_identical_across_runs` | 0 | 0 | target | real-GPU frame-clock runs: differing pose frames |
| `tour_black_frames` | 0 | 0 | target | across all stops of the five tours |
| `tour_frame_p95_ms` | ≤ 16.7 | — | target | house, walk, forest, caustics along their tours |
| `flagship_tour_frame_p95_ms` | ≤ 33.3 | — | advisory | flagship ReSTIR GI costs ~155 ms idle; governor plans bring it down |
| `flagship_tour_noon_entry_flip` | ≤ 0.05 | — | target | stop `noon-entry` matches the curated `#preset=noon` capture floor |

## Scenarios to Demonstrate

- Flagship Period Room: pressing "Take the tour" glides through the room and pauses at "window light". A drag mid-tour hands the camera back with no jump.
- Caustics: the orbit tour sweeps 360° around the pool at a steady speed and returns to the start pose.
- The walk runner with `--tour` reports per-segment p95 frame times and stop pictures for the flagship room. Two runs list identical pose frames.
- `capture-demo.js --tour-stop window-light` produces the same viewpoint on two builds, ready for a side-by-side comparison.