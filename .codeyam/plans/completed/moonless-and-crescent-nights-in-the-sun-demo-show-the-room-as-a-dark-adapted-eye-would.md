---
title: "Moonless and crescent nights in the Sun demo show the room as a dark-adapted eye would"
mode: ui
createdAt: "2026-12-26T22:43:51Z"
source: manual
---

## Summary

In the Sun demo, the moonless night (`#date=newmoon`) and the evening crescent (`#date=crescent`) render almost black. The readouts describe the sky, but the picture shows nothing (obs-de33b1723b1d). The night light itself is modelled correctly. The cause is the camera: auto-exposure stops opening up at `DARKEST_EV100 = -4.0`, which is about right for a full moon. A moonless room meters around 3e-5 lux, roughly 12 stops below what that limit can expose. The fix lets the camera adapt further on dark nights, the way a dark-adapted eye does. It also turns on the renderer's existing night-vision stage (colour drains to grey, reds go dark first, detail blurs) whenever the camera opens past the old limit. The result is a room that reads as night, dim, grey and soft, rather than either black or falsely bright.

## Investigation

- **Exposure** (`crates/simbiguity-render-wasm/src/sun_scene.rs`):
  - The doc on `DARKEST_EV100` (line 149) reads "about right for a room under a full moon (the night-vision demo uses −3). Anything darker, a crescent or a moonless night, shows as the near-black it is." So the black is a documented choice, and the observation reports it as a bad experience.
  - `auto_exposure` (around line 351) computes `0.75 * ev_meter + 0.25 * SUNNY_EV100`, capped at `ev_meter + 1.5`, then clamped to `DARKEST_EV100..=15`.
  - Metered light is `ambient = DAYLIGHT_FACTOR * (sky_lux + beam.lux * sin_el + night.horizontal_lux())` (around line 242), with `DAYLIGHT_FACTOR` 0.03.
- **Night light** (`crates/simbiguity-sky/src/night.rs`): `NIGHT_GLOW_LUX = 0.001` covers airglow, starlight and zodiacal light, and `horizontal_lux` adds moonlight. The floor exists. Nothing here needs to change.
- **The night-vision stage already exists:** `crates/simbiguity-render/src/vision.rs` (mesopic/scotopic `perceive`, mirrored in `site/js/shaders/composite.frag`). It is enabled per scene by `post.vision`, which `night_scene` in `crates/simbiguity-render-wasm/src/night_scene.rs` sets. The Sun scene never sets it.
- **Tests that pin the current floor:** `night_is_dark_and_the_camera_adapts` (line 537) asserts `ev100` is within `DARKEST_EV100..=15` and at least 5 stops below noon. `auto_exposure_partly_adapts_and_is_held_in_range` (line 648) asserts `auto_exposure(0.0) == DARKEST_EV100`. The demo's URL dates are in `site/demos/sun/state.js` (`fullmoon`, `newmoon`, `crescent`).

## Key Decisions

- **Lower the floor to about EV −10, not to "whatever meters".** A dark-adapted eye gains roughly 6 stops over the full-moon setting. Going further would make a moonless night look like dusk, which is false in the other direction. Confirm the exact number against the captured frames. The aim is that furniture edges are visible and the room still reads clearly darker than the full-moon night.
- **The vision stage turns on with depth, not by date.** Turn it on when the exposure is below the old −4 floor, or when scene luminance is in the mesopic range. Reuse the stage as it is; do not hand-tune a colour grade.
- **The readouts stay true.** The lux and EV readouts in `site/demos/sun/readouts.js` show the real values. Nothing fakes extra light.

## Implementation

### 1. Darker exposure floor

**File**: `crates/simbiguity-render-wasm/src/sun_scene.rs`

Lower `DARKEST_EV100` to the dark-adapted value. Rewrite its doc to say what the new floor represents. Keep `auto_exposure`'s shape.

### 2. Night-vision stage in the Sun scene

**File**: `crates/simbiguity-render-wasm/src/sun_scene.rs`

Set `post.vision = true` on the scene when the chosen exposure is below −4 EV.

### 3. Tests

**File**: `crates/simbiguity-render-wasm/src/sun_scene.rs`

- Update `auto_exposure_partly_adapts_and_is_held_in_range` to the new floor.
- Add a test that the moonless and crescent dates expose brighter than the old floor yet at least 2 stops darker than the full moon.
- Add a test that the vision stage is on for `newmoon` and off at noon.
- Refresh the Sun demo's realism/scenario captures for the three moon dates.

## Reused existing code

- `perceive`, `mesopic` and `saturation` in `crates/simbiguity-render/src/vision.rs`
- The `post.vision` handling as used by `night_scene` in `crates/simbiguity-render-wasm/src/night_scene.rs`
- `NIGHT_GLOW_LUX` and `horizontal_lux` in `crates/simbiguity-sky/src/night.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moonless_night_exposes_past_the_full_moon_floor` | ≤ -6 | — | target | ev100 at `newmoon`, 3 am London |
| `moon_nights_keep_their_order` | ≥ 2 | — | required | stops between full-moon and moonless ev100 |

## Scenarios to Demonstrate

- `#date=newmoon&hour=2`: dim grey room, furniture edges visible.
- `#date=crescent&hour=19`: slightly brighter, still grey.
- `#date=fullmoon&hour=0`: brighter than both, colour mostly drained.
- `#date=jun&hour=12`: unchanged daylight.