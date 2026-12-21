---
title: "perf -- Real meadows: dense, clumped, wind-bent grass that hides the ground, with cover measured by Beer-Lambert"
mode: ui
createdAt: "2026-12-21T21:09:10Z"
prefix: "perf"
order: 15
source: manual
---

## Summary

In the demos, grass looks like a few spiky tufts on bare, pale ground. Screenshots from 2026-12-21 on the reference Mac show it:

- **garden** ("Field oak"): about two tufts per square metre on flat beige soil.
- **gaits** (horse paddock): thin dark spikes in rows, with the terrain texture showing between them.
- **wind** ("Wind over a ridge"): no grass is visible at all. The whole terrain gets 800 tufts (a 20 × 20 tile grid with 2 per tile).

The lighting is already right. `grass.frag` has sky irradiance, cascaded sun shadows, thin-blade transmission, sheen and root-to-tip AO, and the wind sway runs on real physics (`GrassField` oscillators in `simbiguity-plants`). What is missing is **enough grass, shaped like grass**. This plan adds a real meadow: curved, tapered blades in clumps, dense enough to hide the ground near the camera, thinned with distance in a way that keeps the ground covered, and still bending in the same simulated gusts. The user will see the garden's Gusty meadow and the horse paddock become lawns and pasture that ripple when a gust rolls through, instead of scattered spikes.

This is the first milestone of "natural detail". Fur and wet surfaces follow (see Key Decisions).

## Key Decisions

- **Why grass first: it is the most visible result for the least work.**
  - It shows in four human-scale outdoor demos (garden, gaits, fireflies, forest) and in every future outdoor scene.
  - The shading, the shadows and the wind physics are already built (completed plans `real-forests-and-grass-leaf-cards-with-light-through-leaves-dappled-shadows-and-fully-lit-grass-and-impostors` and `branches-and-grass-that-sway-in-the-wind`). Only density, blade shape and coverage are missing.
- **Follow-up 1: fur and hair shells for animals.** It would be the more striking result, but it needs a skinned creature mesh to grow shells from, and that does not exist yet. Fur waits for the queued `perf--believable-creatures-and-people-gpu-skinned-meshes-driven-by-the-existing-locomotion-rigs`.
  - Next plan after that one lands: N shell layers (8–16) extruded along skinned normals in the vertex shader, plus a strand-density noise texture with alpha cutoff, Kajiya–Kay anisotropic highlights and per-shell AO. Start with the horse coat.
  - The wind-bend texture from this plan can also comb the mane.
- **Follow-up 2: wet surfaces.** Most of it has already shipped in `weather-on-every-surface-wet-roads-reflecting-puddles-settling-snow-and-rain-on-glass-driven-by-the-simulations`: `crates/simbiguity-render/src/surface_weather/` (wetness layer, puddles, rain on glass) and `apply_wetness` in `crates/simbiguity-materials/src/modifiers.rs`. The remaining gap is small:
  - Drive `SurfaceWeather` from `WeatherSim` rain in the outdoor demos (lightning, garden, gaits) rather than only in render showcase scenes such as `wet_street_scene.rs`.
  - Add wet grass: lower roughness and darker tint once rain has fallen, reusing this plan's meadow.
  - Add drips from leaf tips.
  - That is a short later plan.
- **Shared meadow builder, in `simbiguity-render`.**
  - Today each bridge has its own copy of `build_grass_tuft_mesh` and its own scatter. The copies are in `simbiguity-wind-wasm/src/geometry.rs`, `simbiguity-plants-wasm/src/meshes.rs`, `simbiguity-locomotion-wasm/src/paddock_assets.rs` and `simbiguity-fireflies-wasm/src/foliage.rs`.
  - Blade shape and scatter density are rendering concerns, and every bridge already depends on `simbiguity-render` (`GrassLayer`), so one module there serves them all without adding engine-to-engine dependencies.
  - The bend physics stays where it is: `GrassField` in plants, and the paddock's own breeze texels.
- **Coverage is measured, not guessed.**
  - Ground cover through a random field of blades follows the Beer–Lambert gap fraction: `cover = 1 − exp(−n · a_proj)`, where `n` is blades per m² and `a_proj` is the mean blade area projected along the view ray.
  - The builder picks `n` from a target cover at the camera's typical elevation, and the tests check the generated field against the formula.
- **Distance thinning keeps the ground covered.**
  - `pack_grass_instances` (`crates/simbiguity-render/src/frame_outdoor.rs`) already drops instances past 28 m by hash. Today that leaves bald ground in the distance.
  - Each survivor will carry a width multiplier `1/keep`, packed into the unused instance tint alpha, so projected area per m² (and therefore cover) stays roughly constant while instance count falls.
- **Speed guard:** near-field density is capped by a per-scene blade budget, and the per-frame pack loop gets a ratio regression guard. **Realism guard:** the cover tests, plus a gap-fraction check from a rendered frame.

## Implementation

### 1. Meadow builder: curved blades, clumped scatter, Beer–Lambert density

**New file**: `crates/simbiguity-render/src/meadow.rs`

- `build_blade_clump_mesh(blades: u32, segments: u32) -> Mesh`
  - Tapered blades with a 3-segment curve, both sides facing out.
  - `uv.y` runs from root to tip (`grass.vert` and `grass.frag` already rely on this).
  - Blades are fanned around a clump centre.
- `MeadowSpec`: area, target cover, view elevation, blade width and height ranges, clump radius, `max_instances` and seed. `MeadowSpec::density_for_cover(cover, elevation)` inverts the Beer–Lambert relation.
- `scatter_meadow(spec, height_at: impl Fn(f64, f64) -> f64, exclusions) -> Vec<InstanceTransform>`
  - Seeded clumped placement: parent points, then jittered children.
  - Per-instance tint variation, plus a dry-tip fraction passed in as a parameter.
  - Deterministic for a given seed.
- Teaching doc comments explain the gap fraction and why clumping looks natural.
- Register the module in `crates/simbiguity-render/src/lib.rs` under the `outdoor` feature, next to `GrassLayer`.

### 2. Width-compensated distance thinning

**File**: `crates/simbiguity-render/src/frame_outdoor.rs`

- In `pack_grass_instances`, write `1/keep` (clamped to ≤ 3) into the packed tint alpha for survivors in the thinning band, with alpha 1 elsewhere.
- Raise `thin_start` for dense layers so the band starts beyond the near field. Make it a `GrassLayer` field with today's 28 m as the default.

**File**: `site/js/shaders/grass.vert` (and `site/js/shaders/wgsl/grass_vert.wgsl`)

- Widen the blade's local x by `a_instTint.a` before the bend.
- Give each instance its own bend stiffness and phase from a hash of the root position, so neighbouring clumps do not move in lockstep inside one tile.
- Pass alpha through as 1.0 so `grass.frag` is unchanged.
- This is display only. No physics moves into JS or GLSL.

### 3. Garden adopts the meadow

**File**: `crates/simbiguity-plants-wasm/src/wind.rs`

- Replace the `generate_blades(per_tile = 2 or 3)` path in the grass rebuild with `scatter_meadow`.
  - Target cover 0.9 at the default camera elevation for "Gusty meadow" and the storm presets, 0.7 for the lawn presets.
  - Keep the trunk exclusions and `grass_blade_tint(day_of_year)`.
- Delete `build_grass_tuft_mesh` in `crates/simbiguity-plants-wasm/src/meshes.rs` in favour of `build_blade_clump_mesh`.
- The `GrassField` bend grid and its texels are unchanged.

### 4. Paddock adopts the meadow

**File**: `crates/simbiguity-locomotion-wasm/src/paddock_terrain.rs`

- Replace the placement loop in `build_grass_instances` with `scatter_meadow` on both shoulders beyond `TRACK_HALF_WIDTH_M`, using the terrain height sampler.
- `relocate_grass_instances` keeps working on the new transforms.
- Delete the paddock's `build_grass_tuft_mesh` (`paddock_assets.rs`).
- Raise `DEFAULT_GRASS_BLADES` (`paddock.rs`) to whatever the cover target needs, within the instance budget.

### 5. Fireflies, and a cover readout for the wind demo

**File**: `crates/simbiguity-fireflies-wasm/src/foliage.rs`

- Swap `build_grass_tuft_mesh` and `build_grass_instances` for the shared builder. `MEADOW_GRASS_TUFTS = 13_334` becomes a cover-driven count with the same budget.
- The wind demo's ridge scale (12 m per render unit) cannot show individual blades. Leave its grass as it is and name a ground-level "walk into the meadow" view as a follow-up. Do not fake blades 6 m tall.

### 6. Coverage and cost measurement

**New file**: `crates/simbiguity-render/src/meadow.rs` (its `#[cfg(test)] mod tests`; the file is created in step 1)

- Monte Carlo gap fraction: cast seeded rays at a fixed elevation through the scattered blades and compare with the Beer–Lambert value.
- Determinism.
- Cover held constant across the thinning band.
- Interleaved ratio guard for `pack_grass_instances` at the garden's instance count, using `simbiguity_core::timing::measure_interleaved_ratio`. Add an entry to `crates/simbiguity-render/timing-inventory.toml`.

## Reused existing code

- `GrassLayer`, `InstanceTransform` and `pack_grass_instances` / `encode_grass_draw` (`crates/simbiguity-render/src/scene.rs`, `crates/simbiguity-render/src/frame_outdoor.rs`): the GPU instancing path, unchanged apart from the tint-alpha width.
- `site/js/shaders/grass.frag`: the full lighting already shipped (sky SH, PCSS cascades, cloud shadows, transmission, sheen, self-AO). It is not touched.
- `GrassField`, `WindField` and `pack_bend_rgba8` (`crates/simbiguity-plants/src/grass.rs`): wind-driven bend physics and its texture, unchanged.
- `grass_blade_tint` and the trunk exclusions (`crates/simbiguity-plants-wasm/src/wind.rs`); the seasonal tint and `init_grass_wind_bend` in `crates/simbiguity-plants-wasm/src/forest_grass.rs`.
- The `build_grass_tuft_mesh` copies, which are replaced: `crates/simbiguity-wind-wasm/src/geometry.rs`, `crates/simbiguity-plants-wasm/src/meshes.rs`, `crates/simbiguity-locomotion-wasm/src/paddock_assets.rs`, `crates/simbiguity-fireflies-wasm/src/foliage.rs`.
- `simbiguity_core::timing::measure_interleaved_ratio` / `check_ratio_budget` for the regression guard.
- The realism board and health sweep from queued plans (`perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them`, `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during`) pick up the frame-time and picture metrics. Neither is a hard prerequisite.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `meadow_gap_fraction_matches_beer_lambert` | 0.727 | ±0.03 | required | n = 1000 blades/m², 5 mm × 0.30 m blades, view elevation 30°: a = 0.005·0.30·cos30° = 0.001299 m², cover = 1 − e^(−1.299) |
| `density_for_cover_inverts_beer_lambert` | 1000 | ±1 | required | the same worked example run backwards from cover 0.727 |
| `meadow_scatter_bit_identical_for_same_seed` | 0 | — | required | differing transforms between two runs |
| `thinning_band_keeps_cover` | ≤ 0.05 | — | target | change in Monte Carlo cover between 20 m and 80 m from the eye |
| `garden_gusty_meadow_cover_at_eye` | ≥ 0.9 | — | target | rendered ground-pixel gap fraction within 10 m, reference Mac |
| `garden_meadow_instances` | ≤ 40000 | — | target | clump instances after frustum and thinning, default camera |
| `pack_grass_instances_ratio` | ≤ 1.5 | — | advisory | median ratio against the reference loop, interleaved |
| `garden_gusty_meadow_frame_ms_p95` | ≤ 16.7 | — | target | WebGPU, reference Mac, during orbit |
| `paddock_trot_frame_ms_p95` | ≤ 16.7 | — | target | gaits Horse 3D Paddock with the dense pasture |

## Scenarios to Demonstrate

- Garden, "Gusty meadow": ankle-to-knee grass covering the ground, with a gust visibly rolling across it as a lighter, leaning band.
- Garden, "Field oak": a lawn under the oak with the dappled trunk shadow falling across the blades, not on bare soil.
- Gaits, "Horse 3D Paddock": the horse trotting down the dirt track between dense pasture shoulders that sway in the breeze.
- Fireflies: a dusk meadow dense enough that the fireflies hover just above the blade tips.
- Thinning check: the camera pulled back to 80 m in the garden, with the meadow still reading as continuous grass and no bald ring.