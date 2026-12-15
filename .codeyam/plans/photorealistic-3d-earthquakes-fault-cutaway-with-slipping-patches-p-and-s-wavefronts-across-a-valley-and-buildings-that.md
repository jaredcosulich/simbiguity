---
title: "Photorealistic 3D earthquakes: fault cutaway with slipping patches, P and S wavefronts across a valley, and buildings that resonate by height"
mode: ui
createdAt: "2026-12-15T13:54:14Z"
source: manual
---

## Summary

`site/demos/quakes/` teaches stick-slip spring blocks, the Olami–Feder–Christensen (OFC) fault, S−P epicentre triangulation and Joyner–Boore ground shaking, all as flat Canvas2D panels (`render-block.js`, `render-ofc.js`, `render-triangulate.js`, `render-waves.js`). The engine (`simbiguity-quakes`) already computes the ingredients of a 3D picture:
- A 2D fault-plane stress field and per-cell rupture counts (`OfcState::stress`, `OfcState::last_rupture_counts`).
- A catalogue of `QuakeEvent`s with hypocentres in km and magnitudes.
- Analytic P/S arrival times and a full 3D ground-velocity vector at any point and time (`Fault::shaking_at` → `GroundMotion { velocity_m_s, p_envelope_m_s, s_envelope_m_s, pgv_m_s }`).

This plan turns the demo into a photoreal 3D landscape with a **cutaway crust block**. A sun-lit valley town sits on top. The cut face shows layered strata down to the hypocentre, and the vertical fault plane glows with OFC stress (cool to hot) and flashes where patches slip. On each rupture, **P and S wavefronts** spread out as expanding hemispherical shells through the block and as rings across the terrain, with the terrain heaving visibly (exaggerated) as each front passes. In the town, **buildings of 2, 6 and 20 storeys sway**. Each one is a damped single-degree-of-freedom (SDOF) oscillator with natural period T ≈ 0.1·N s, so the mid-rise row, tuned near the S-wave's 1.6 Hz carrier, rocks hardest. That resonance-by-height lesson, the one Mexico City taught in 1985, is the new science in this plan.

## Key Decisions

- **The building response is physics, so it goes in the engine, not the bridge.** `simbiguity-quakes` gives ground velocity but no structural response, so the "shaking by height" needs a model. A Newmark-β SDOF oscillator with mass, stiffness and damping, driven by base acceleration, is a physical model with textbook answers (period `T = 2π√(m/k)`, resonant amplification `1/(2ζ)`, response spectra). Putting it in the bridge would hide untested physics in a presentation crate, against "Simulation crates never depend on rendering… rendering consumes simulation output".
  - **Decision:** add a new, purely additive module `crates/simbiguity-quakes/src/structures.rs` (new): `Building` / `SdofOscillator` / `BuildingRow`, plus a `response_spectrum` helper. It is `#![no_std]` + `alloc`, deterministic and fixed-step, implements `Simulation` + `Snapshot` from `simbiguity-core`, and has its own error variants in `QuakesError`.
  - Existing engine physics (`block.rs`, `burridge_knopoff.rs`, `ofc.rs`, `waves.rs`, `magnitude.rs`) is **not changed**. The new module only reads `Fault::shaking_at`.
  - Alternative considered: putting SDOF in `simbiguity-physics`. Rejected: engines may not depend on each other, and the base-excitation input lives in `simbiguity-quakes`.
- **Building model (Chopra, *Dynamics of Structures*).**
  - Equation of motion: `m·ü + c·u̇ + k·u = −m·a_g(t)`. Natural period from the approximate code rule `T_n ≈ 0.1·N` s (N storeys), ζ = 5%, and `k = 4π²m/T_n²`.
  - Integrator: Newmark average-acceleration (γ = ½, β = ¼). It is unconditionally stable and conserves energy for the undamped case.
  - Base acceleration: `a_g` is the backward difference of the engine's horizontal `GroundMotion::velocity_m_s` at the building's footprint, sampled at the fixed step.
  - Readouts: roof drift `u` and drift ratio `u / (3 m · N)`.
  - The bridge only maps `u` to a shear-sway deformation of the building mesh (linear in height, the first-mode shape) and never computes dynamics itself.
- **Extend `simbiguity-quakes-wasm` instead of creating a new bridge.** It only serves the quakes demo and is not in the v0.2.0 baseline (`site/pkg-baseline.txt`), so no per-file 10% cap applies. Add `simbiguity-render` (`default-features = false, features = ["std", "outdoor"]`) and `simbiguity-colour`, matching `crates/simbiguity-lava-wasm/Cargo.toml`. The existing thread-local `BridgeState` and `quakes_*` 2D exports stay. 3D adds a `QuakesView3d` inside the state.
- **Wavefronts come from engine kinematics, not new physics.**
  - Shell radii are `Vp·(t − t₀)` and `Vs·(t − t₀)` from `WaveModel` (`vp_km_s = 6.0`, `vs_km_s = 3.5`). They are drawn as thin translucent emissive shells inside the cutaway and as rings where they meet the surface (`r_surface = √(R² − depth²)`), so the S−P lag is visible in space.
  - Terrain heave: each terrain vertex is displaced by the engine's `shaking_at(...).velocity_m_s` times a fixed **visual gain** (documented as "ground velocity, exaggerated ×N"), not by integrated displacement. The legend says so honestly. Time runs in slow motion (0.05×–1×) so a 6 km/s front is watchable.
- **The fault cutaway is a teaching overlay inside a realistic scene.** The crust block's cut faces carry procedural strata (sandstone, shale and granite albedo/roughness from the material catalogue `catalog_material`). The fault plane carries an R16F stress texture from `OfcState::stress` and an emissive rupture mask from `last_rupture_counts` that decays over ~1 s of display time. The surface is `Look::realistic()` with `SkyIbl`, sun `Shadow`, dust kicked up by the S-wave (`Motes` inside a `DensityVolume` over the town while `s_envelope_m_s` is high), and `ScreenGi`.
- **Same scenes, now 3D.** **Block** (a crust block dragged by a plate-driver spring along a 3D fault, with stick-slip jerks), **OFC** (fault-plane cutaway, Gutenberg–Richter chart stays 2D), **Triangulate** (three seismograph huts on the terrain with S−P circles drawn on the ground; seismograms stay 2D), **Waves + Town** (new default: buildings swaying). The 2D charts in `render-ofc.js` and `render-triangulate.js` are kept as HUD panels.

## Implementation

### 1. Engine: SDOF building response (additive)

**New file**: `crates/simbiguity-quakes/src/structures.rs` (new)

Contents:
- `SdofOscillator { period_s, damping_ratio, u, v, a }` with `new`, `stiffness_per_mass`, `step_newmark(dt, a_g)` and `energy_per_mass`.
- `Building { storeys, position_km, osc }` with `natural_period_s = 0.1·storeys`, `roof_drift_m` and `drift_ratio`.
- `BuildingRow`: implements `Simulation`/`Snapshot`, holds `Vec<Building>`, and its `step(dt, &Fault)` samples `shaking_at` at each footprint and differentiates the velocity.
- `response_spectrum(periods, damping, ground_accel_series, dt) -> Vec<f64>`, returning peak pseudo-acceleration.

Every `#[test]` gets a `///` learner description, with worked examples (see Acceptance Values).

**File**: `crates/simbiguity-quakes/src/lib.rs`

Add `pub mod structures;` and re-export `Building`, `BuildingRow`, `SdofOscillator` and `response_spectrum`, with module docs explaining resonance.

**File**: `crates/simbiguity-quakes/src/error.rs`

Add `InvalidStoreys` and `InvalidDamping` variants.

**File**: `crates/simbiguity-quakes/tests/acceptance.rs`

Add `building_row_100_step` (ratio regression guard via `measure_interleaved_ratio` / `check_ratio_budget` against a reference loop) and register it in `crates/simbiguity-quakes/timing-inventory.toml`.

Also: `api/simbiguity-quakes.txt` via `xtask public-api`, and new capability `crates/simbiguity-quakes/capabilities/building-resonance-sdof-newmark-response-spectrum.toml` (new).

### 2. Bridge: 3D scene

**File**: `crates/simbiguity-quakes-wasm/Cargo.toml`

Add `simbiguity-render` and `simbiguity-colour`.

**New file**: `crates/simbiguity-quakes-wasm/src/scene3d.rs` (new)

`QuakesView3d` has these parts:
- `build_block()`: crust block with strata cut faces, a fault-plane quad with stress and rupture textures, a valley terrain mesh (procedural `FnHeightfield` hills, 40 × 40 km scaled 1:1000 into the view), and a town of `Node` buildings (3 m per storey, concrete/brick/glass catalogue materials).
- `sync_fault(&OfcState)`: updates the stress and rupture textures.
- `sync_waves(&[QuakeEvent], t, &WaveModel)`: P/S shell and ring meshes, plus terrain heave from `shaking_at`.
- `sync_buildings(&BuildingRow)`: shear-sway vertex deformation per building, proportional to `roof_drift_m × visual gain`.
- `encode(w, h)`.

**File**: `crates/simbiguity-quakes-wasm/src/state.rs` and `crates/simbiguity-quakes-wasm/src/scenes.rs`

`ActiveScene::Waves` gains a `BuildingRow` and the 3D view state, and stepping advances the row in lockstep with `Fault`. Add a new `Town` preset code (2-, 6- and 20-storey rows at 8, 15 and 25 km epicentral distance).

**File**: `crates/simbiguity-quakes-wasm/src/lib.rs`

New exports:
- Frame and camera: `quakes_encode(w, h)`, `quakes_commands_ptr`/`_len`, `quakes_orbit`, `quakes_zoom`.
- Picking: `quakes_pick(ndc_x, ndc_y)` returns the surface km used by the existing `quakes_trigger_quake` and `quakes_set_station`.
- Controls: `quakes_set_time_scale`, `quakes_set_visual_gain`.
- Readouts: `quakes_buildings_ptr`/`_len` (`[storeys, T_n, roof_drift_m, drift_ratio, peak_drift_ratio]` per building).
- Mesh and texture upload accessors as in `crates/simbiguity-lava-wasm/src/lib.rs`.

Regenerate `site/js/engines/quakes.exports.js`, update `api/simbiguity-quakes-wasm.txt`, and extend `crates/simbiguity-quakes-wasm/tests/bridge.rs`.

### 3. Browser viewport

**File**: `site/demos/quakes/demo.js`

`WebGL2Executor.create(gl)` and `bindOrbitZoom`, with click-to-trigger (magnitude slider) and click-to-move-station tools via `quakes_pick`. Add a slow-motion slider and a visual-gain slider labelled "exaggeration". The HUD shows each building's period and peak drift ratio next to the S-wave period (1/1.6 Hz = 0.625 s).

**New file**: `site/js/quakes-bridge.js` (new) and `site/js/quakes-bridge.test.js` (new)

A thin copy layer, modelled on `site/js/lava-bridge.js`.

**File**: `site/demos/quakes/render.js`

Keep the 2D chart renderers (`render-ofc.js` Gutenberg–Richter, `render-triangulate.js` seismograms) as HUD canvases. Retire `render-waves.js` and `render-block.js`'s scene painting, and update `site/demos/quakes/render.test.js`.

**File**: `site/demos/quakes/demo.toml` and `site/demos/quakes/index.html`

Update the blurb, `crates` (add `simbiguity-render`) and `thumb.png`.

### 4. Budgets, realism, timing

**File**: `site/pkg-budget/simbiguity_quakes_wasm.txt`

Raise from 68500 to the measured size (expected ≤ 250000) with a `# reason:` line for the render link. Check the total scalar cap (~7.89 MB used of the 8.36 MB v0.2.0 total cap, shared with the other queued photoreal plans) and add an `approve total_scalar` line with a reason if needed.

**New file**: `crates/simbiguity-quakes-wasm/timing-inventory.toml` (new)

Register `quakes_town_frame_pacing` (`#[ignore = "realtime_budget"]`, `FramePacingStats`, raw p99/max ≤ 16.7 ms at 2560 × 1440 during an M6.5 S-wave crossing: terrain heave from 128 × 128 `shaking_at` samples, 30 buildings, step + encode).

**File**: `xtask/src/realism_demos.rs` and `site/realism-floor.txt`

Add a `quakes` canonical demo (Town preset, before rupture, low sun), add `simbiguity-quakes-wasm` to `xtask/Cargo.toml`, and set floors `flip`, `clipped`, `crushed`, `lights_without_shadow 0` and `floating_objects 0`. Buildings are `Node`s and terrain is a mesh, so the path-traced reference covers this scene. Start the FLIP floor at the first measured value and ratchet it.

**New file**: `changelog.d/quakes-3d-town-and-building-resonance.md` (new).

## Reused existing code

- `Fault::{ofc, burridge_knopoff, single_block, step, events, shaking_at, wave_model}` from `crates/simbiguity-quakes/src/fault.rs`.
- `OfcFault` and `OfcState::{stress, last_rupture_counts}` from `crates/simbiguity-quakes/src/ofc.rs` and `crates/simbiguity-quakes/src/ofc_types.rs`.
- `WaveModel::CRUSTAL_DEFAULT` (`vp_km_s 6.0`, `vs_km_s 3.5`, `s_freq_hz 1.6`), `GroundMotion`, `arrival_times` and `ground_shaking_at` from `crates/simbiguity-quakes/src/waves.rs`.
- `QuakeEvent` from `crates/simbiguity-quakes/src/magnitude.rs`; `SingleBlock` from `crates/simbiguity-quakes/src/block.rs`.
- Bridge state and scenes: `crates/simbiguity-quakes-wasm/src/state.rs`, `crates/simbiguity-quakes-wasm/src/scenes.rs`, `crates/simbiguity-quakes-wasm/src/lib.rs`.
- `Simulation`, `Snapshot`, `measure_interleaved_ratio`, `check_ratio_budget` and `FramePacingStats` from `crates/simbiguity-core`.
- From `crates/simbiguity-render/src/lib.rs`: `Scene`, `Mesh::{cuboid, cylinder}`, `FnHeightfield`, `catalog_material`, `Shadow`, `SkyIbl`, `ScreenGi`, `Motes`, `DensityVolume`, `Look::realistic`, `OrbitCamera`, `Ray`/`Hit`, `encode_frame`.
- The mesh/texture upload ABI pattern in `crates/simbiguity-lava-wasm/src/lib.rs`.
- `WebGL2Executor` (`site/js/webgl2-executor.js`) and `bindOrbitZoom` (`site/js/orbit-input.js`).
- Existing-implementation survey: `simbiguity-quakes` has no structural response, SDOF oscillator or response spectrum (`grep -i "sdof|resonan|building"` finds nothing). `simbiguity-anim::Spring` is a damped follower in the Presentation layer, and engines may not depend on it. `simbiguity-quakes-wasm` does not link `simbiguity-render`. All quakes views are Canvas2D.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sdof_free_vibration_period_matches_two_pi_root_m_over_k` | 1.0 | ±1e-3 s | required | m = 1 kg, k = 4π² N/m → T = 2π√(m/k) = 1 s, measured from zero crossings |
| `sdof_undamped_newmark_conserves_energy` | 0 | ±1e-9 | required | relative energy drift over 1000 periods, γ = ½, β = ¼, dt = T/50 |
| `sdof_resonant_amplification_is_one_over_two_zeta` | 10.0 | ±0.3 | required | steady-state dynamic amplification at ω = ωₙ with ζ = 0.05 → 1/(2ζ) |
| `building_period_rule_of_thumb` | 0.6 | ±1e-12 s | required | 6 storeys → `T_n = 0.1·N` |
| `mid_rise_sways_most_under_s_wave` | >= 1.5 | — | target | peak drift ratio of the 6-storey building ÷ max(2-storey, 20-storey) at 15 km from an M6 event (S carrier 1.6 Hz ⇒ 0.625 s ≈ T₆) |
| `response_spectrum_peaks_near_s_carrier_period` | 0.625 | ±0.15 s | target | period of peak pseudo-acceleration for the synthetic M6 record at 15 km |
| `building_row_deterministic_snapshot` | 0 | exact | required | bit-exact replay after restoring a `BuildingRow` snapshot |
| `s_ring_reaches_20_km_station_after_p_ring` | 2.381 | ±0.01 s | required | ring arrival times at a station 20 km from a surface source: 20/3.5 − 20/6.0 = 5.714 − 3.333 s (the S−P lag used for triangulation) |
| `fault_texture_matches_ofc_stress` | 0 | ±1/65535 | required | stress texel (normalised by threshold) − `OfcState::stress[i] / threshold` |
| `quakes_3d_command_buffer_non_empty` | >= 100 | — | required | encoded words for the default Town frame |
| `quakes_town_frame_pacing` | <= 16.7 | — | target | ms p99; `#[ignore = "realtime_budget"]`, 2560×1440 during an M6.5 S-wave crossing |
| `building_row_100_step` | <= 1.5 | — | target | ratio; interleaved-ratio regression guard vs reference loop |

## Scenarios to Demonstrate

- **Resonance by height in a valley town**: an M6.0 at 10 km depth. P and S rings sweep across the sunlit valley, and the 2-storey houses jitter while the 20-storey tower sways slowly. The 6-storey row, tuned near the S-wave's 0.625 s period, rocks hardest as dust rises. The HUD lists each building's period and peak drift ratio.
- **Fault cutaway: a stressed plane lets go**: OFC preset viewed through the cut crust block. The fault plane glows with built-up stress, then a patch flashes as it slips, cascading to neighbours. Hemispherical P (fast, faint) and S (slower, stronger) shells expand from the hypocentre through the strata to the surface.
- **Triangulating the epicentre on real terrain**: three seismograph huts on the hills. After a click-triggered quake, S−P circles drawn on the ground meet at the epicentre, with the 2D seismograms beside the 3D view.
- **Stick-slip in 3D**: Block preset. A crust block dragged by a plate-driver spring sticks, loads and lurches along the fault in sawtooth cycles matching `2(Fs−Fd)/(k·v)`.
- **Distance and attenuation**: the same M6.5 seen from a camera near the epicentre and then 40 km away. Shaking arrives later and weaker, following Joyner–Boore attenuation, and the far town barely sways.