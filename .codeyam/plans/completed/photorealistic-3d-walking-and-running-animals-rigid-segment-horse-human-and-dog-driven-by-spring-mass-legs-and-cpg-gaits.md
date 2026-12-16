---
title: "Photorealistic 3D walking and running animals: rigid-segment horse, human and dog driven by spring-mass legs and CPG gaits"
mode: ui
createdAt: "2026-12-15T13:54:14Z"
source: manual
---

## Summary

`site/demos/gaits/` runs the `simbiguity-locomotion` engine (spring-loaded inverted-pendulum legs, a coupled central pattern generator, Froude-number gait switching and two-link leg IK) but draws the horse, human and dog as Canvas2D side-view stick silhouettes (`site/demos/gaits/scene-view.js`, `canvas-utils.js`). The engine already outputs a full 3D pose every step:
- `AnimalState::orientation` (a `Quat` combining heading and terrain pitch) and the centre-of-mass `position`.
- Per-leg `LegAngles { hip_position, knee_position, foot_position }` in world space.
- Per-foot `FootContact { in_contact, phase, spring_compression, ground_height }`.

This plan rebuilds the horse, human and dog panels as a photoreal 3D paddock:
- **Animals**: rigid-segment bodies (torso, neck, head, two-link legs with hooves or paws), each leg segment placed exactly on the engine's hip→knee→foot joints. Coats are sheen-PBR materials.
- **Ground**: a sunlit grassy track with real sun shadows and contact shadows.
- **Dust**: puffs kick up at every touchdown.
- **Camera**: a critically damped chase camera that follows the animal.

A single **speed slider** sweeps a horse from walk through trot and canter to a transverse gallop, and the HUD marks the Froude number crossing 0.5. The Hildebrand footfall diagram stays as a 2D strip beneath the 3D view, its bars lighting up in step with the hooves you see land. The engine's physics is unchanged: the bridge reads `Animal` output, and rendering never feeds back.

## Key Decisions

- **No change to `simbiguity-locomotion` physics.** The 3D view reads `Animal::state()` (`AnimalState`), `foot_contacts()`, `leg_angles()`, `gait()`, `froude_number()`, `duty_factor()`, `cpg()` and `body_plan()` (`BodyPlan::{upper_leg_m, lower_leg_m, torso_length_m, hip_half_width_m, leg_length_m}`).
  - The terrain the animal walks on and the terrain drawn are **one function**. The bridge passes the same `y(x, z)` closure to `Animal::step(dt, ground_at)` and to the terrain mesh builder, so a planted foot can never float above or sink into the drawn ground.
  - Today's 1D `ground_fn(terrain_kind, x)` (flat / bumpy) keeps its values along the track centreline. A lateral term `0.02·sin(0.9 z)` is added that is zero at `z = 0` and below 1 cm across the hip width, so existing 2D presets reproduce bit-identically when that term is off.
- **`simbiguity-anim` is relevant, for presentation only.**
  - **Chase camera**: three `Spring::critical(…, ω ≈ 4 rad/s)` followers (target x, y, z) keep the camera locked on the moving animal without overshoot or jitter on bumpy ground.
  - **Dust puffs**: each puff's radius and opacity follow `Tween` with `Ease::CubicOut` over ~0.6 s.
  - **Arm swing**: the human's arms swing in counter-phase to the legs from the CPG phase, as `scene-view.js` does today, using `Track` keyframes per cycle.
  - What anim cannot do: it has no skeleton or skinning, and neither does `simbiguity-render` (no skinning support in `crates/simbiguity-render/src`).
- **Rigid segments, not skinning.** Each limb is two capsules (`Mesh::capsule`), oriented hip→knee and knee→foot from the engine's joint positions, with a joint sphere to hide seams and a hoof/paw/shoe mesh at the foot. The torso, neck and head are scaled rounded capsules attached to `orientation`. This is a deliberate choice:
  - Skinned meshes would need a new vertex-skinning program in the renderer and JS executor, which is a much larger project.
  - Segments make the engine's two-link IK legible: learners see the knee angle the solver chose.
  - Skinning is recorded as a possible follow-up, not a goal.
- **Footfall dust is presentation, driven by engine events.** A puff spawns on every `in_contact` false→true transition. Its size scales with the touchdown's vertical foot speed (the difference of engine `foot_position.y` over the fixed step) and with gait (more in gallop). Puffs are rendered as instanced soft spheres (`Instances`, additive) plus a short-lived `DensityVolume` near the hooves at gallop. There is no particle physics and no feedback into the engine. They use a seeded `Rng` stream so replays are identical.
- **Grounding the animals visually.** The sun is a `Shadow`-casting directional light. `Look::realistic()` enables `contact_shadows`, so hooves read as planted. A `GrassLayer` covers the paddock beyond the track, and the track itself is packed dirt. `SkyIbl` provides sky fill and `ScreenGi` the bounce. Coats use `Material::with_sheen` (bay horse, tan dog) and the human gets clothing-like fabric sheen.
- **Extend `simbiguity-locomotion-wasm`, and replace its `static mut` live state with a handle.** The bridge serves only the gaits demo and is not in the v0.2.0 baseline, so there is no per-file 10% cap. Add `simbiguity-render` (`features = ["std", "outdoor"]`), `simbiguity-anim` and `simbiguity-colour`. The new 3D view uses the handle-table pattern of `crates/simbiguity-lava-wasm/src/lib.rs` rather than adding to `static mut LIVE_ANIMAL`. The 2D eval, diagram, swim and fly exports stay unchanged.
- **Scope.** The horse, human and dog panels go 3D. Diagrams (Hildebrand side by side), swim (fish Strouhal) and fly (Pennycuick) panels stay 2D in this plan.

## Implementation

### 1. Bridge: 3D paddock scene

**File**: `crates/simbiguity-locomotion-wasm/Cargo.toml`

Add `simbiguity-render`, `simbiguity-anim` and `simbiguity-colour`.

**New file**: `crates/simbiguity-locomotion-wasm/src/paddock.rs` (new)

`PaddockView` has these parts:
- State: owns an `Animal` and a `Scene`.
- Ground: the shared ground closure `ground_at(terrain_kind, lateral_on)(x, z)`, plus `build_terrain()` (a strip mesh along x, generated from the same closure and re-centred as the animal advances, with a floating origin for long runs).
- `build_body(&BodyPlan)`: segment meshes sized from `upper_leg_m`, `lower_leg_m`, `torso_length_m` and `hip_half_width_m`.
- `pose()`: per-segment `Node` transforms from `LegAngles` and `AnimalState::orientation`.
- Effects: `spawn_dust()` / `step_dust()` (touchdown detection and `Tween` puffs).
- Camera: `chase_camera()` (`Spring`s feeding an `OrbitCamera` target, so the user can still orbit around the moving animal).
- `advance(seconds)` at a fixed 1/240 s step, and `encode(w, h)`.

**New file**: `crates/simbiguity-locomotion-wasm/src/body_meshes.rs` (new)

Per-species segment meshes and materials (horse, human, dog, cat) built from `Mesh::capsule`, `Mesh::sphere` and `Mesh::rounded_cuboid`, with sheen coats and dark keratin hooves.

**New file**: `crates/simbiguity-locomotion-wasm/src/paddock_abi.rs` (new)

Handle-based `locomotion_paddock_*` exports:
- Lifecycle: `new(species, terrain_kind, seed)`, `free`.
- Stepping and controls: `advance(seconds)`, `set_speed(m_s)`, `set_gait_override(code)`, `set_terrain(kind)`.
- Camera: `orbit`, `zoom`, `set_follow(on)`.
- Frame: `encode(w, h)`, `commands_ptr`/`_len`.
- Readouts: Froude, gait, duty factor, stride frequency, per-leg contact and phase, plus a footfall row for the 2D strip.
- `fingerprint`.

Regenerate `site/js/engines/locomotion.exports.js` (`cargo run -p xtask -- exports`) and update `api/simbiguity-locomotion-wasm.txt`.

### 2. Browser viewport

**File**: `site/demos/gaits/demo.js`

For the horse, human and dog panels, create `WebGL2Executor.create(gl)` and `bindOrbitZoom` (orbit around the followed animal). Add a speed slider spanning 0 → `max_speed_m_s` with tick marks at the Fr = 0.5 walk→trot/run speed and the canter and gallop thresholds, plus a terrain toggle (flat / bumpy), a slow-motion toggle (0.25×) and a "follow" toggle. The diagrams, swim and fly panels keep their current Canvas2D views.

**New file**: `site/js/gaits-bridge.js` (new) and `site/js/gaits-bridge.test.js` (new)

A thin typed-array/JSON copy layer, modelled on `site/js/lava-bridge.js`.

**File**: `site/demos/gaits/scene-view.js`

Retire the side-view silhouette painter for the 3D panels (keep any pure helpers used by `footfall-view.js`), and update `site/demos/gaits/views.test.js`. `footfall-view.js` stays as a live 2D strip under the 3D canvas.

**File**: `site/demos/gaits/index.html` and `site/demos/gaits/demo.toml`

Add the 3D canvas, update the blurb and `crates` (add `simbiguity-render`, `simbiguity-anim`), and refresh `thumb.png`.

### 3. Budgets, realism, timing, registration

**File**: `site/pkg-budget/simbiguity_locomotion_wasm.txt`

Raise from 71000 to the measured size (expected ≤ 250000; compare `simbiguity_lava_wasm` 188000 and `simbiguity_flocks_wasm` 246000 with `outdoor`) with a `# reason:` line. Check the shared total scalar cap (~7.89 MB of the 8.36 MB v0.2.0 total cap, shared with the other queued photoreal plans) and add an `approve total_scalar` line with a reason if needed.

**New file**: `crates/simbiguity-locomotion-wasm/timing-inventory.toml` (new)

Register `gaits_paddock_frame_pacing`: `#[ignore = "realtime_budget"]`, `FramePacingStats`, raw p99/max ≤ 16.7 ms at 2560 × 1440 for a galloping horse on bumpy ground with dust, 30k grass blades, step + encode.

**File**: `xtask/src/realism_demos.rs` and `site/realism-floor.txt`

Add a `gaits` canonical demo (horse mid-trot, side 3/4 camera, low sun) and add `simbiguity-locomotion-wasm` to `xtask/Cargo.toml`. Floors: `flip` (start at the first measured value; body segments and terrain are `Node`s the path tracer draws, while grass is excluded from the reference), `clipped`, `crushed`, `lights_without_shadow 0` and `floating_objects 0`. The last one is the key check that hooves touch the ground.

**New file**: `changelog.d/gaits-3d-paddock.md` (new). Update `crates/simbiguity-locomotion/capabilities/two-link-leg-inverse-kinematics-over-uneven-terrain.toml` to point at the 3D view.

## Reused existing code

- `Animal` (`horse`, `human`, `dog`, `cat`, `set_target_speed`, `set_gait_override`, `step`, `foot_contacts`, `leg_angles`, `gait`, `froude_number`, `duty_factor`, `cpg`, `body_plan`) from `crates/simbiguity-locomotion/src/animal.rs`.
- `AnimalState`, `FootContact`, `LegAngles` and `LegId` from `crates/simbiguity-locomotion/src/state.rs`.
- `BodyPlan` and `Species` from `crates/simbiguity-locomotion/src/allometry.rs`; `Gait::select_by_froude` and `CentralPatternGenerator::phase_cycle` from `crates/simbiguity-locomotion/src/cpg.rs`.
- `speed_for_froude` and `froude_number` from `crates/simbiguity-locomotion/src/pendulum.rs`.
- `ground_fn`, `decode_species` and `decode_gait_override` from `crates/simbiguity-locomotion-wasm/src/lib.rs`.
- `Spring::critical`, `Tween`, `Ease` and `Track` from `crates/simbiguity-anim/src/` (`spring.rs`, `tween.rs`, `easing.rs`, `track.rs`).
- From `crates/simbiguity-render/src/lib.rs`: `Scene`, `Node`, `Mesh::{capsule, sphere, rounded_cuboid}`, `Material::with_sheen`, `Instances`, `DensityVolume`, `GrassLayer`, `Shadow`, `SkyIbl`, `ScreenGi`, `Look::realistic` (`contact_shadows`), `OrbitCamera`, `encode_frame`.
- The handle-table and upload ABI pattern in `crates/simbiguity-lava-wasm/src/lib.rs`; the `GrassLayer` construction in `crates/simbiguity-wind-wasm/src/scene.rs`.
- `WebGL2Executor` (`site/js/webgl2-executor.js`), `bindOrbitZoom` (`site/js/orbit-input.js`), and `FramePacingStats` (`crates/simbiguity-core/src/timing.rs`).
- Existing-implementation survey: the gaits demo is Canvas2D only (`scene-view.js`, `footfall-view.js`). `simbiguity-locomotion-wasm` does not link `simbiguity-render`. Neither `simbiguity-render` nor `simbiguity-anim` has skeletal skinning. `simbiguity-walk-wasm` is a first-person world walker with no animal bodies.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `paddock_leg_segments_sit_on_engine_joints` | 0 | ±1e-6 m | required | max distance between drawn segment endpoints and engine `hip_position` / `knee_position` / `foot_position` over 5 s of horse gallop |
| `paddock_segment_lengths_match_body_plan` | 0 | ±1e-6 m | required | drawn thigh − `upper_leg_m` and shank − `lower_leg_m` for the horse |
| `paddock_stance_feet_touch_drawn_ground` | <= 0.005 | — | required | metres: absolute gap between foot sole y and drawn terrain y for every foot with `in_contact` on bumpy terrain |
| `horse_walk_trot_speed_at_froude_half` | 2.573 | ±0.005 m/s | required | √(0.5 · 9.81 · 1.35) = √6.622 = 2.573 m/s (slider tick mark) |
| `human_walk_run_speed_at_froude_half` | 2.101 | ±0.005 m/s | required | √(0.5 · 9.81 · 0.90) = √4.4145 = 2.101 m/s |
| `one_dust_puff_per_touchdown` | 0 | exact | required | puffs spawned − count of `in_contact` false→true transitions over 10 s of trot |
| `chase_camera_never_overshoots` | 0 | ±1e-9 m | required | critically damped `Spring` follower overshoot for a 5 m step in target |
| `trot_diagonal_hooves_land_together` | 0 | ±0.05 cycle | target | CPG phase difference of FL and HR at touchdown in trot |
| `paddock_preset_matches_2d_eval` | 0 | exact | required | CoM trajectory hash difference vs `locomotion_eval` for the flat horse trot preset with the lateral term off |
| `paddock_deterministic_replay` | 0 | exact | required | `locomotion_paddock_fingerprint` difference across two runs |
| `gaits_paddock_frame_pacing` | <= 16.7 | — | target | ms p99; `#[ignore = "realtime_budget"]`, 2560×1440 galloping horse + dust + grass |
| `simbiguity_locomotion_wasm_scalar_size_within_budget` | <= 250000 | — | target | bytes; budget file raised with a reason line |

## Scenarios to Demonstrate

- **Walk → trot → canter → gallop with one slider**: a bay horse on a sunlit dirt track, chase camera alongside. Dragging speed from 1.6 to 8.8 m/s, the HUD shows Fr crossing 0.5 as the four-beat walk becomes a diagonal-pair trot, then a three-beat canter, then a transverse gallop with a gathered suspension phase. The footfall strip lights up in time with the hooves.
- **Human walk-to-run at Fr = 0.5**: a person speeding up past 2.1 m/s switches from a stiff-legged vaulting walk to a bouncing spring-mass run with a flight phase. The two-link knee bend is visible at mid-stance.
- **Dog trotting over bumpy hills**: the bumpy terrain preset at low sun. Paws land exactly on the drawn bumps, with contact shadows under each pad, and the body pitches over the rises.
- **Slow-motion gallop with dust**: 0.25× time, a low camera at hoof height. Dust puffs burst at each touchdown and the suspension phase, all four hooves off the ground, is clearly visible against the sky.
- **Pace vs trot**: the same horse with the gait override set to pace. Lateral pairs swing together, and the side-to-side rocking is easy to see from behind.