---
title: "Night vision: how the eye sees by moonlight, from colour to grey"
mode: ui
createdAt: "2026-12-06T15:34:46Z"
source: manual
dependsOn: ["hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

By moonlight the world loses its colour. Reds turn black, blues seem brighter than they should, and fine detail blurs, because below about 3 cd/m² the eye's rods take over from its cones. A renderer that shows a 0.2 lux moonlit room the way it shows a daylit one, only darker, looks wrong in a way every player feels. This plan adds human night vision to simbiguity's HDR pipeline: photopic, mesopic and scotopic vision by the CIE's mesopic system, the Purkinje shift, desaturation and loss of acuity in the dark, and the slow adaptation of eyes moving from a bright room into a dark one. A game that starts in a dark room lit by moonlight, where the first lamp brings colour back, needs exactly this.

## Key Decisions

- **Vision is a tone-mapping stage, not a post-effect filter.** It works on the HDR scene's absolute luminance, so the same scene looks colourful at 50 lux and grey at 0.05 lux without any tuning by the game.
- **Scotopic luminance from the scene's spectrum, not a guess.** Each pixel's rod response uses the scotopic luminous efficiency V′(λ) (peak 507 nm). The renderer works in RGB, so the plan uses the standard linear-RGB-to-scotopic weights derived from V′(λ), and the colour-science plan's spectral data where it exists.
- **The CIE 191:2010 mesopic system** blends photopic and scotopic between 0.005 and 5 cd/m², so twilight and lamplit corners fall between the two correctly.
- **Night look, with sources:** desaturation toward a slightly blue grey in scotopic light (Purkinje), and reduced acuity (a luminance-dependent blur) with its source cited. No artistic "moonlight blue" tint beyond what the cited model gives.
- **Adaptation over time.** Light adaptation takes seconds; dark adaptation takes minutes (cones in about 7 minutes, rods in 20 to 30). Simulate the first minute faithfully and cap the rest with a documented speed-up, because a game cannot ask the player to wait 30 minutes. State the speed-up on the model card.
- **Deterministic and frame-rate independent:** adaptation state advances with the fixed simulation clock, not with the display frame time.

## Implementation

### 1. Vision model

**New file**: `crates/simbiguity-render/src/vision.rs`

V′(λ)-based scotopic luminance, the CIE mesopic weighting, desaturation, acuity blur radius and the adaptation state with its time constants, all as plain functions with tests.

### 2. Pipeline stage

**File**: `crates/simbiguity-render/src/frame.rs`

Insert the vision stage after exposure and before filmic tone mapping in the HDR pipeline that the HDR plan builds. A scene option turns it off for diagrams and demos that should stay "photographic".

### 3. Demo and model card

A demo room with a colour chart under a dimmer slider from 500 lux to 0.01 lux, plus a "step from the hall into the dark" adaptation demo. Capabilities manifest entries with assumptions (the average adult observer, no individual differences, the documented adaptation speed-up).

## Reused existing code

- `exposure` in `crates/simbiguity-render/src/brdf.rs` and the HDR frame pipeline from the HDR plan
- `LightSource` photometric units in `crates/simbiguity-render/src/scene.rs`, so luminance is in real cd/m²

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `scotopic_peak_wavelength` | 507 nm | ±1 nm | required | V′(λ) |
| `incandescent_s_over_p_ratio` | 1.41 | ±0.05 | target | 2856 K illuminant A |
| `full_colour_above_five_candela_per_square_metre` | 1.0 | ±0.01 | required | saturation factor |
| `no_colour_below_five_millicandela_per_square_metre` | 0.0 | ±0.01 | required | saturation factor |
| `red_darker_than_blue_by_moonlight` | ≥ 3 | — | target | ratio of blue to red perceived brightness at equal photopic luminance, scotopic regime |
| `vision_stage_cost_at_1440p` | ≤ 0.5 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- A colour chart at 500, 5, 0.5 and 0.05 lux: colour drains, reds go first
- Lighting a lamp in a moonlit room: colour returns where the lamplight falls
- Walking from a lamplit hall into a dark room: the room is black at first and slowly opens up