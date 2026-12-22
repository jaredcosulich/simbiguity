---
title: "perf -- Real outdoor ground everywhere: every terrain demo uses landscape's layered materials, sky and haze, driven by its simulation fields"
mode: ui
createdAt: "2026-12-21T21:03:27Z"
prefix: "perf"
order: 23
source: manual
---

## Summary

The landscape demo already renders convincing ground: clipmap terrain with layered scanned materials chosen by slope, moisture and snow, triplanar cliffs, parallax, distance haze and a physical sky. Most other outdoor demos still draw their terrain as flat-shaded heightfields with uniform colour (screenshots from 2026-12-21):

- **hurricanes**: flat green land and flat blue sea.
- **lava**: a flat grey plane.
- **wildfire**: low-poly flat fields.
- **wind**: green stripes.
- **glaciers**: blotchy.
- **dunes**: clay-like sand.
- **avalanche**: smooth white plastic.
- **rivers**: banks with no ground detail.

This plan makes every outdoor demo use the same ground, sky and haze as landscape, with each demo's simulation fields (snow depth, burn state, moisture, lava temperature) driving the material layers.

## Key Decisions

- **One shared outdoor look.** Promote landscape's layered terrain material (`crates/simbiguity-render/src/terrain_material.rs`, `clipmap_layered.rs`, `terrain_atlas.rs`) to an API any demo can call with its own heightfield and a few per-cell fields.
- **Simulation fields become material weights:**
  - snow depth → snow layer;
  - burned fraction → char and ash;
  - wetness → darkened, glossier soil;
  - lava temperature → black-body emission over cooled basalt;
  - ice thickness → blue ice versus firn.

  A small, documented mapping per demo.
- **Use the physical sky and distance haze everywhere** (`simbiguity-sky`), so outdoor lighting matches the time of day.
- **Hurricanes from orbit gets real Earth-like ground.** Use a satellite-style land material (vegetation, desert and coast by latitude) and an ocean with sun glint, instead of flat colour.
- **Bounded cost.** Clipmaps already bound vertex count. Interaction p95 must stay at 16.7 ms or below in the health sweep.

## Implementation

### 1. Reusable outdoor ground API

**File**: `crates/simbiguity-render/src/terrain_material.rs`

Expose a `GroundLayers` (a new type) input taking a heightfield plus optional field textures, with documented layer rules.

### 2. Adopt it per demo

**File**: `site/demos/lava/demo.js`

Repeat for the hurricanes, wildfire, wind, glaciers, dunes, avalanche and rivers demos, each mapping its fields to layers in its wasm bridge.

## Reused existing code

- `crates/simbiguity-render/src/clipmap_layered.rs` and `crates/simbiguity-render/src/terrain_atlas.rs`
- `crates/simbiguity-terrain/src/layers.rs`
- `crates/simbiguity-sky`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ground_layers_snow_weight_follows_depth` | 0 | 0 | required | weight is monotonic in snow depth |
| `ground_layers_char_weight_follows_burn` | 0 | 0 | required | weight is monotonic in burned fraction |
| `outdoor_demo_interaction_frame_ms_p95` | ≤ 16.7 | — | target | health sweep |
| `outdoor_demo_realism_flip` | ≤ 0.10 | — | advisory | per demo, once scored |

## Scenarios to Demonstrate

- Wildfire: green hillside turning to char and ash behind the fire front.
- Lava: a glowing channel crusting to black basalt.
- Avalanche: a snow slope with real snow, rock outcrops and a sky.
- Hurricanes from orbit: an Earth-like coast and sea under the storm.