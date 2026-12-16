---
title: "Photorealistic 3D firefly meadow at night: HDR bioluminescent flashes, bloom, moonlight and mesopic night vision"
mode: ui
createdAt: "2026-12-15T13:54:14Z"
source: manual
---

## Summary

`site/demos/fireflies/` runs the Mirollo–Strogatz / Ermentrout pulse-coupled `Swarm` (`crates/simbiguity-rhythms/src/fireflies/`) and paints it with a Canvas2D pseudo-perspective (`site/demos/fireflies/meadow-view.js`: gradient sky, 42 hashed stars, dots for flies). The physics is already 3D: every firefly has a `Vec3` position 0.4–2.2 m above the grass, a visibility radius and line-of-sight occluders. The view throws that away. This plan rebuilds the demo as a photoreal 3D night meadow in the Smoky Mountains:
- **Meadow**: tens of thousands of instanced, wind-bent grass blades under a treeline, a dry-stone wall (the engine's `LineOccluder`) and a star dome.
- **Moonlight**: from `simbiguity-sky`'s Krisciunas–Schaefer `night_sky`, at its real horizontal illuminance (~0.1–0.3 lux at full moon).
- **Fireflies**: each one is an HDR emissive speck whose brightness is the engine's `flashes()` value, with dual-filter bloom haloes.
- **Firelight**: the brightest flash clusters become small point lights that light the grass tips around them.
- **Night vision**: the renderer's mesopic/scotopic stage (`Post::vision`) drains colour from the moonlit meadow the way a dark-adapted eye does. The firefly's yellow-green (~562 nm) light still reads as coloured.

Users orbit or stand at eye level in the field and watch random dusk flicker lock into unison. Short sight ranges turn synchrony into travelling waves across the field, the stone wall splits the meadow into two out-of-step halves, and an amber torch entrains the swarm. The engine is unchanged: the bridge reads `Swarm` output, and rendering never feeds back.

## Key Decisions

- **New bridge crate `simbiguity-fireflies-wasm`, not a heavier `simbiguity-rhythms-wasm`.** `simbiguity-rhythms-wasm` (76 kB) also serves the cortex/Kuramoto/Jansen–Rit demos. Its v0.2.0 baseline in `site/pkg-baseline.txt` is 76744 bytes, so the +10% cap is ~84 kB. Linking `simbiguity-render` (~+150–200 kB, compare `simbiguity_lava_wasm.wasm 188000`) would break that cap and make every rhythms demo download a renderer it never uses.
  - A dedicated bridge depending on `simbiguity-rhythms`, `simbiguity-sky`, `simbiguity-render`, `simbiguity-colour`, `simbiguity-core` and `simbiguity-math` follows the precedent of multi-engine and scene bridges (`simbiguity-house-wasm`, `simbiguity-walk-wasm`, `simbiguity-circuits-view-wasm`). Bridges may depend on several engines plus Presentation (`repo-rules/src/architecture_tests.rs`, `Layer::Bridge`).
  - Its layer is inferred from the `-wasm` suffix, so the layer table needs no row. The 2D chart path stays on `simbiguity-rhythms-wasm`.
- **No `static mut` in the new bridge.** `crates/simbiguity-rhythms-wasm/src/fireflies.rs` keeps a `static mut LIVE_FIREFLIES`. The new bridge uses the handle-table pattern of `crates/simbiguity-lava-wasm/src/lib.rs` (`lava_new` → handle), in line with "no global state".
- **Flash brightness comes straight from the engine.** `Swarm::flashes()` is the engine's exponentially decaying flash intensity (`flash_decay_s`, default 0.12 s), and the bridge maps it linearly to emitted radiance.
  - Firefly colour: the bioluminescence spectrum is modelled as a Gaussian at 562 nm (FWHM ≈ 60 nm, *Photinus*) built with `simbiguity_colour::Spectrum::from_fn` and converted once to linear sRGB with `spectrum_to_linear_srgb`.
  - Per-fly brightness: `Instances` share one material, so flies are bucketed into 8 brightness bins, each an `Instances` group with emissive strength at the bin centre. The bins quantise to ≤ 1/16 of peak and give 8 instanced draws for up to 2000 flies with no renderer change.
  - Alternative considered: a per-instance emissive scale via `InstanceSet` tint. Deferred, because it needs a shader change and the bins are visually indistinguishable after bloom.
- **Firelight: the 7 brightest flash clusters become point lights.** `MAX_LIGHTS = 8`. The moon is the directional `scene.light`, and up to 7 `LightSource::sphere` lights (radius 5 mm, luminous flux from the cluster's summed flash) are placed at the centroids of the brightest clusters. Clusters come from the engine's `flash_intensity_at` / `local_order_at` point queries on a coarse grid, so a synchronous flash visibly lights the grass tips. Only the moon casts a shadow map (`Shadow`), which keeps within `MAX_SHADOWS`.
- **Night vision and exposure are physical.**
  - Moonlight lux comes from `simbiguity_sky::night_sky(when, place)` (the same call the 2D demo makes through `simbiguity-sky-wasm`); the moon direction comes from its altitude and azimuth. The starfield is `simbiguity_sky::stars::bright_stars()` on a dome.
  - The scene sets `post.vision = true` (the mesopic stage in `crates/simbiguity-render/src/vision.rs`, as used by `crates/simbiguity-render-wasm/src/night_scene.rs`) plus `Look::realistic()` with auto-exposure, which settles around EV100 ≈ −2 for a full-moon meadow.
  - Bloom (`Post::bloom`, `bloom.rs` dual filter) gives each flash a halo without faking glow sprites.
- **Grass reuses `GrassLayer` with a gentle procedural breeze.** The `Program::Grass` instanced blades use the bend-texel pattern from `crates/simbiguity-wind-wasm/src/scene.rs`. The breeze is presentation-only: a deterministic seeded sine/noise bend with no physics claims. Alternative considered: using `simbiguity_plants::GrassField` as in `crates/simbiguity-plants-wasm/src/wind.rs`. Rejected to keep the new bridge free of a third engine. It can be added later if a "windy night" preset is wanted.
- **The stone wall is the engine's occluder.** The 3D wall mesh is built from `meadow_wall`'s `LineOccluder` AABB, so what blocks sight in the model is what you see blocking it.

## Implementation

### 1. New bridge crate `simbiguity-fireflies-wasm`

**New file**: `crates/simbiguity-fireflies-wasm/Cargo.toml` (new)

`crate-type = ["cdylib", "rlib"]`, with path dependencies on `simbiguity-rhythms`, `simbiguity-sky` (std), `simbiguity-colour` (std), `simbiguity-core` (std), `simbiguity-math` and `simbiguity-render` (`default-features = false, features = ["std", "outdoor"]` for `GrassLayer`).

**New file**: `crates/simbiguity-fireflies-wasm/src/lib.rs` (new)

Handle-table C-ABI with these `fireflies_*` exports:
- Lifecycle: `abi_version`, `last_error_ptr`/`_len`, `new(preset, seed)`, `free`.
- Stepping and controls: `advance(seconds)` (fixed 1/120 s substeps), `set_controls(epsilon, radius, adapt, torch_on, torch_period, wall_on)`, `torch_pulse`.
- Camera: `orbit`, `zoom`, `set_eye_level`.
- Night: `set_night(jd)` (moon phase and time).
- Frame: `encode(w, h)`, `commands_ptr`/`_len`, mesh and texture upload accessors as in `lava-wasm`.
- Readouts: order parameter `r`, mean frequency and moon lux.
- `fingerprint`.

**New file**: `crates/simbiguity-fireflies-wasm/src/presets.rs` (new)

Port the Dusk / Waves / Torch / Wall scenes from `site/demos/fireflies/state.js` (count, ε, radius, adaptation, torch, occluder, seed), and reuse `build_meadow_positions` semantics so a preset's swarm is bit-identical to today's 2D demo for the same seed.

### 2. Night meadow scene

**New file**: `crates/simbiguity-fireflies-wasm/src/scene.rs` (new)

`MeadowScene` builds:
- Terrain: a gently rolling meadow mesh with a mown path, a dark treeline of instanced conifers using `InstanceSet` + `LodLevel`, and the dry-stone wall from the `LineOccluder` bounds.
- Grass: a `GrassLayer` of ~40k blades.
- Sky: a star dome from `bright_stars()` and the moon disk at its sky position.
- Light: moonlight as `scene.light` with lux from `night_sky`, plus a `Shadow`.
- Media: faint ground mist (`Medium::fog`, σs ≈ 0.005 /m) so flashes scatter softly.
- `Look::realistic()` with `post.vision = true` and auto-exposure.

**New file**: `crates/simbiguity-fireflies-wasm/src/glow.rs` (new)

- `firefly_rgb()`: computes the 562 nm Gaussian spectrum → linear sRGB once.
- `bin_flashes(&Swarm) -> [Vec<Vec3>; 8]`: brightness buckets from `flashes()`.
- `firelight(&Swarm) -> Vec<LightSource>`: ≤ 7 sphere lights, from a coarse grid scan of `flash_intensity_at` with non-maximum suppression.

All three are pure functions with native unit tests.

### 3. Registration checklist

- **File**: `scripts/build-site.sh`: add `simbiguity-fireflies-wasm` to `bridges`.
- **New file**: `site/pkg-budget/simbiguity_fireflies_wasm.txt` (new), with scalar and SIMD budgets and `# reason:` lines. Target ≤ 240000 bytes scalar, between `simbiguity_lava_wasm` (188000) and `simbiguity_flocks_wasm` (246000, also `outdoor`).
- **File**: `repo-rules/src/check_budgets_tests.rs`: add the two artifact names if the list is exhaustive.
- **New file**: `site/js/engines/fireflies.js` (new) plus the generated `site/js/engines/fireflies.exports.js` (via `cargo run -p xtask -- exports`) and `site/js/engines/fireflies.test.js` (new).
- **New file**: `api/simbiguity-fireflies-wasm.txt` (new) via `xtask public-api`.
- **New file**: `changelog.d/fireflies-3d-night-meadow.md` (new).
- **New file**: `crates/simbiguity-fireflies-wasm/timing-inventory.toml` (new).
- Total scalar budget: the current scalar budgets sum to ~7.89 MB against the 8.36 MB v0.2.0 total cap. Check headroom together with the other queued photoreal plans, and add an `approve total_scalar …` line with a reason if needed.

### 4. Browser viewport

**File**: `site/demos/fireflies/demo.js`

Load `simbiguity_fireflies_wasm.wasm` and create `WebGL2Executor.create(gl)` with `bindOrbitZoom`. Add an "eye level" toggle (camera at 1.6 m inside the meadow), a moon-phase/time picker (replacing the separate `simbiguity-sky-wasm` call), and the existing ε / sight-range / adaptation / torch / wall controls. Click on the meadow sets the torch position (pick ray → ground).

**New file**: `site/js/fireflies-bridge.js` (new) and `site/js/fireflies-bridge.test.js` (new)

A thin typed-array/JSON copy layer, modelled on `site/js/lava-bridge.js`.

**File**: `site/demos/fireflies/meadow-view.js`

Retire the Canvas2D painter (keep any pure helpers the HUD still needs) and update `site/demos/fireflies/views.test.js`. `chart-view.js` (order parameter `r(t)`) stays 2D.

**File**: `site/demos/fireflies/demo.toml` and `site/demos/fireflies/index.html`

Update `crates = [...]` to include `simbiguity-fireflies-wasm` and `simbiguity-render`, update the blurb, and refresh `thumb.png`.

### 5. Realism and timing

**File**: `crates/simbiguity-fireflies-wasm/src/tests.rs` (new)

Native tests for every acceptance value below, plus `fireflies_meadow_frame_pacing` (`#[ignore = "realtime_budget"]`, `FramePacingStats`, raw p99/max ≤ 16.7 ms at 2560 × 1440 with 600 flies and 40k blades, step + encode).

**File**: `xtask/src/realism_demos.rs` and `site/realism-floor.txt`

Add a `fireflies` canonical demo (Dusk preset at the first unison flash, eye-level camera) with floors `clipped` (HDR flashes may clip, so the floor is ≤ 0.02 of pixels) and `floating_objects 0`. No FLIP floor: the path-traced reference does not draw `GrassLayer`/`Instances`, and a night scene below the reference's noise floor would make FLIP meaningless. Record this as advisory.

## Reused existing code

- `Swarm` (`new`, `with_phases`, `flashes`, `phases`, `positions`, `order`, `mean_frequency_hz`, `flash_torch`, `add_led_at`, `add_occluder`, `try_step`), `FireflyParams` and `LineOccluder` from `crates/simbiguity-rhythms/src/fireflies/mod.rs` and `crates/simbiguity-rhythms/src/fireflies/types.rs`.
- `flash_intensity_at` and `local_order_at` from `crates/simbiguity-rhythms/src/fireflies/spatial.rs`.
- Swarm construction semantics (`build_meadow_positions`, `meadow_wall`) from `crates/simbiguity-rhythms-wasm/src/fireflies.rs`.
- `night_sky` / `NightSky::horizontal_lux` from `crates/simbiguity-sky/src/night.rs`, and `bright_stars` from `crates/simbiguity-sky/src/stars.rs`.
- `Spectrum::from_fn` from `crates/simbiguity-colour/src/spectrum.rs`, and `spectrum_to_linear_srgb` from `crates/simbiguity-colour/src/fresnel.rs`.
- `mesopic`, `photopic_luminance`, `scotopic_luminance`, `saturation` and `perceive` from `crates/simbiguity-render/src/vision.rs`; the `post.vision` pattern from `crates/simbiguity-render-wasm/src/night_scene.rs`.
- From `crates/simbiguity-render/src/lib.rs`: `Scene`, `GrassLayer`, `Instances`, `InstanceSet`, `LightSource::sphere`, `Shadow`, `Medium`, `Look::realistic`, `OrbitCamera`, `FirstPersonCamera`, `encode_frame`, `MAX_LIGHTS`.
- The `GrassLayer` bend-texel construction in `crates/simbiguity-wind-wasm/src/scene.rs`, and the handle-table ABI in `crates/simbiguity-lava-wasm/src/lib.rs`.
- `WebGL2Executor` (`site/js/webgl2-executor.js`), `bindOrbitZoom` (`site/js/orbit-input.js`), and `FramePacingStats` (`crates/simbiguity-core/src/timing.rs`).
- Existing-implementation survey: the fireflies demo is Canvas2D only (`meadow-view.js`, `chart-view.js`). The renderer's only night scene is the indoor colour-chart room (`night_scene.rs`). No bridge renders `Swarm` in 3D.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `firefly_bins_cover_every_fly` | 0 | exact | required | (Σ instances over 8 brightness bins) − `Swarm::len()` for the 240-fly Waves preset |
| `firefly_glow_one_decay_time_after_flash` | 0.3679 | ±0.07 | required | emissive strength / peak one `flash_decay_s` after a flash = `e⁻¹`. The tolerance covers 1/16-of-peak bin quantisation |
| `firelight_never_exceeds_light_slots` | <= 7 | — | required | point lights added for a fully synchronous 600-fly flash (moon uses the 8th slot) |
| `firefly_colour_is_yellow_green` | 562 | ±3 nm | required | dominant wavelength of the emissive linear-sRGB colour recovered from the 562 nm Gaussian |
| `moonlit_meadow_ev100` | -2.3 | ±0.5 EV | target | full moon E ≈ 0.2 lux on grass with albedo 0.4: L = 0.2·0.4/π = 0.0255 cd/m²; EV100 = log₂(L·100/12.5) = −2.29 |
| `moonlight_drains_grass_colour` | <= 0.5 | — | target | `saturation(perceive(grass))` at 0.0255 cd/m² ÷ the same at 100 cd/m² (mesopic shift) |
| `wall_matches_engine_occluder` | 0 | ±0.001 m | required | 3D wall AABB − `LineOccluder` min/max |
| `fireflies_3d_preset_matches_2d_swarm` | 0 | exact | required | phase-vector hash difference vs `simbiguity-rhythms-wasm` for the same preset and seed after 30 s |
| `fireflies_3d_deterministic_replay` | 0 | exact | required | `fireflies_fingerprint` difference across two runs |
| `fireflies_meadow_frame_pacing` | <= 16.7 | — | target | ms p99; `#[ignore = "realtime_budget"]`, 2560×1440, 600 flies + 40k blades |
| `simbiguity_fireflies_wasm_scalar_size_within_budget` | <= 240000 | — | target | bytes; new budget file; `simbiguity_rhythms_wasm` stays ≤ 84418 (baseline +10%) |

## Scenarios to Demonstrate

- **Dusk to unison under a full moon**: eye-level camera in the grass. 180 fireflies start flickering at random and, within about 40 s, the whole meadow pulses as one. Each pulse blooms and briefly lights the grass tips gold-green against a colour-drained blue-grey moonlit field.
- **Travelling waves of light**: Waves preset with a 9 m sight range, viewed from a hillside orbit. Flashes ripple across the field as rolling fronts instead of global unison.
- **The stone wall splits the swarm**: wall on. The two halves of the meadow settle into their own rhythms, visibly out of step either side of the 3D dry-stone wall.
- **Leading the swarm with a torch**: click to place an amber torch at the meadow edge. Ermentrout adaptation pulls the nearby flies onto the torch's period, and entrainment spreads outward.
- **New-moon darkness vs full moon**: same preset at new moon (~0.001 lux). The meadow almost vanishes into scotopic grey and the fireflies dominate the frame.