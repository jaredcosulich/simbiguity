---
title: "The Sun demo's window shows the real night sky: the Moon in its phase and the bright stars"
mode: ui
createdAt: "2026-12-27T11:08:07Z"
source: manual
dependsOn: ["moonless-and-crescent-nights-in-the-sun-demo-show-the-room-as-a-dark-adapted-eye-would"]
---

## Summary

The Sun and sky demo's readouts describe the night sky in detail: moon altitude and azimuth, lit fraction, phase name, moonrise and moonset, moonlight lux. But the window itself shows a flat colour. A learner who picks the 4 December full moon reads "Moon 38° up in the south-east, 100% lit" and sees no Moon. Picking the 23 December crescent shows no crescent in the evening west, and there are never any stars. `simbiguity-sky` already computes the Moon's place and phase and the Yale bright stars' positions for any date and place. The fireflies meadow already draws a star dome and a moon disc from them. The Moon plan's "a visible Moon" and "stars in the demo" steps were left unbuilt. This plan shows through the Sun demo's window the Moon at its real position, lit on the correct side with the correct phase, and the bright stars that are really in that patch of sky.

## Investigation

- `crates/simbiguity-render-wasm/src/sun_scene.rs`: the window is lit by `window_color` / `window_nits`, a single sample of `sky.radiance_at(WINDOW_VIEW_ELEVATION, facing)` (around line 224). `room_toward(position, facing)` (line 157) already maps an altitude and azimuth into the room's frame for a window facing `facing`. Moon data reaches the readouts (`moon_readouts`, `MoonTimes`, `is_moonlit`) but not the picture.
- `crates/simbiguity-render-wasm/src/sun.rs`: the readout doc (around line 87) lists moon altitude, azimuth, lit fraction and phase name. They all exist already.
- Engine: `moon_position_jd`, `moon_phase_jd` and `bright_limb_angle` in `crates/simbiguity-sky/src/moon.rs`; `bright_stars` and `Star::horizontal` in `crates/simbiguity-sky/src/stars.rs`.
- Existing drawing: `sync_night_sky_to_scene` in `crates/simbiguity-fireflies-wasm/src/sky.rs` places a star dome in three magnitude tiers (`stars_above_horizon`) and a moon disc on a `SKY_DOME_RADIUS` sphere, using `horizontal_to_dir`. It lives in a bridge, so the render bridge cannot reuse it as it stands.
- Layer rules (`repo-rules/src/layers.rs`): engines "never see a pixel" and presentation crates "never see an engine". So a shared sky-dome builder belongs in `simbiguity-render` and takes plain numbers (directions, magnitudes, lit fraction, bright-limb angle), not `simbiguity-sky` types.
- `.codeyam/plans/completed/moon-and-night-sky-moonlight-phases-and-the-bright-stars-from-date-time-and-place.md` records the two unbuilt steps ("4. Model card and demo, a visible Moon" and "… stars in the demo").

## Key Decisions

- **Lift the dome into the renderer, fed plain numbers.** Add a small `simbiguity-render` module that builds star points and a phase-shaded moon disc from `(direction, magnitude, colour)` lists and `(direction, lit_fraction, bright_limb_angle)`. The Sun scene and the fireflies meadow both call it. The fireflies bridge drops its private copy, so there is one implementation.
- **A real phase, not a full disc.** The terminator comes from the lit fraction, and the bright limb points toward the Sun (`bright_limb_angle`). The evening crescent is lit on its lower right, low in the west.
- **Only what the window can see.** Cull to the window's view cone through `room_toward`. Stars dimmer than a magnitude the exposure can show are dropped, so a bright full moon washes out the faint stars, as it does in reality.
- **Depends on the dark-adapted exposure plan.** On a moonless night, stars at −4 EV would be invisible. `moonless-and-crescent-nights-in-the-sun-demo-show-the-room-as-a-dark-adapted-eye-would` lowers that floor and edits the same file. Land it first.

## Implementation

### 1. Shared sky dome in the renderer

**New file**: `crates/simbiguity-render/src/sky_dome.rs` (new)

Plain-data inputs. It builds instanced star points (in magnitude tiers) and a moon disc mesh with a phase terminator, placed on a dome of a given radius.

### 2. The Sun scene draws them through the window

**File**: `crates/simbiguity-render-wasm/src/sun_scene.rs`

For the chosen date, place and time, compute the Moon's position and phase and the visible bright stars, convert them to room directions with `room_toward`, and add the dome behind the window. Add nothing in daylight.

### 3. Fireflies uses the shared builder

**File**: `crates/simbiguity-fireflies-wasm/src/sky.rs`

Replace the private star-dome and moon-disc code in `sync_night_sky_to_scene` with the new module. The meadow's look must stay the same (compare its scenario captures).

### 4. Readout and blurb

**File**: `site/demos/sun/readouts.js`

The readouts already state the phase. Add a line saying which window-facing directions would show the Moon tonight, for example "Moon visible through a south- or east-facing window". Update `site/demos/sun/demo.toml` and regenerate with `cargo run -p xtask -- demos`.

## Reused existing code

- `moon_position_jd`, `moon_phase_jd` and `bright_limb_angle` from `crates/simbiguity-sky/src/moon.rs`
- `bright_stars` from `crates/simbiguity-sky/src/stars.rs`
- `room_toward` from `crates/simbiguity-render-wasm/src/sun_scene.rs`
- `sync_night_sky_to_scene` and `horizontal_to_dir` from `crates/simbiguity-fireflies-wasm/src/sky.rs` (moved into the shared module)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `full_moon_disc_is_where_the_readout_says` | ≤ 0.5 | — | required | angle (°) between the drawn disc centre and the computed moon direction, 4 Dec, London |
| `crescent_bright_limb_faces_the_set_sun` | ≤ 5 | — | required | bright-limb angle error (°), 23 Dec evening |
| `no_moon_or_stars_in_daylight` | 0 | — | required | sky-dome instances drawn at noon |
| `fireflies_meadow_unchanged_by_shared_dome` | ≤ 0.01 | — | target | FLIP vs the pre-change capture |

## Scenarios to Demonstrate

- 4 December, full moon, window facing south-east: the Moon in the window with faint stars washed out
- 23 December evening, window facing west: a thin crescent low in the sky, lit toward the set Sun
- 19 December, moonless: a window of stars over the dark-adapted room
- Noon on any date: no Moon or stars drawn