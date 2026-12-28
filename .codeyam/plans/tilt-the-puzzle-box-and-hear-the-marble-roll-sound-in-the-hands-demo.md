---
title: "Tilt the puzzle box and hear the marble roll: sound in the Hands demo"
mode: ui
createdAt: "2026-12-28T11:44:41Z"
source: manual
---

## Summary

The Hands demo lets you lift and tilt an open pine puzzle box until the marble inside rolls, and push a steel pin into a keyhole. Right now that happens in silence, though the engine can already compute both sounds. The hands plan left the scenario "Tilting a puzzle box and hearing the ball roll" unbuilt because contact sounds did not exist yet. They exist now: `simbiguity-audio-wasm` synthesises a steel ball rolling in a tilted wooden box (`roll_sound`) and a latch clicking home (`latch_sound`), and the Acoustics page plays them from buttons. This plan adds a **Sound** button to the Hands page. With it on, the marble starting to roll plays the roll for the box's actual tilt, panned to where the marble is, and seating the pin plays the click. Everything audible comes from the Rust bridges. The page only decides when to play it.

## Investigation

- Page: `site/demos/hands/demo.js` (55 lines) loads the physics bridge, builds `Hands` from `site/demos/hands/hands.js` (`handsApi`, with `tilt(radians)`, `readouts()`), and runs `startFrameLoop` with `showReadouts(document, room.readouts())`. It has a `box-tilted` preset (`site/demos/hands/state.js:9`) and a "Tilt the puzzle box" button (`site/demos/hands/index.html:71`). It loads no audio.
- Readouts: `site/demos/hands/readouts.js` `READOUT` maps slots 0–11 (`marble: 5` is the marble's position along the box in cm, `pin: 10` its depth in mm). They come from `Readouts::slot` in `crates/simbiguity-physics-view/src/hands/readouts.rs:46`, pinned by `slot_order_matches_the_browser_abi` (slots 0–11, slot 12 is `None`), through `physics_hands_readout` in `crates/simbiguity-physics-wasm/src/hands.rs:161`. There is no box-tilt or marble-speed readout.
- Sounds: `crates/simbiguity-audio-wasm/src/contact.rs` `roll_sound(tilt_deg, seed)` (line 338) returns 2 s of a 2 cm steel ball in a 30 × 20 cm walnut box tilted `tilt_deg` (−45…45), plus where it ended; `latch_sound()` (line 242) is a brass tongue snapped by a steel strike. The JS side is `contactRoll(tiltDeg, seed)` / `contactLatch()` on the acoustics bridge in `site/js/simbiguity-audio.js:106-113`, loaded through `loadAudio` in `site/js/engines/audio.js`.
- Playback: `Mixer` in `site/js/simbiguity-audio-mixer.js` (dry path, pan, low-pass) and the Acoustics page's `SoundPlayer.dry(samples, pan)` in `site/demos/acoustics/components/sound-player.js`. The lazy, gesture-gated pattern (no audio `.wasm` fetched until Sound is clicked) is `createHouseSoundController` in `site/demos/house/sound.js`.

## Key Decisions

- **Add two readouts in Rust rather than inferring motion in JS.** Slot 12 `box_tilt_deg` (the puzzle box's tilt along its long side) and slot 13 `marble_speed_cm_s`. The page's rule is "Rust measures; this only formats", and differencing `marble` positions in JS would be physics on the page. `physics_hands_readout` takes an index, so no export changes and the physics bridge's ABI version stays put; extend `slot_order_matches_the_browser_abi` to 0–13.
- **Trigger, don't stream.** The roll plays when the marble's speed rises through 1 cm/s from rest (one trigger per roll, re-armed once it has been still for 0.5 s), using `contactRoll(clamp(box_tilt_deg, −45, 45), seed)`. The click plays when `pin` goes from "not in" to seated. Streaming a live rolling synth from the hands simulation would need a new audio API, which is out of scope here.
- **Pan from the marble's position**, −1 at the box's left end to +1 at the right, from the `marble` readout. Played dry (`direct: 1`), since the listener is at arm's length.
- **Lazy and gesture-gated** like the house demo: the audio `.wasm` is fetched on the first Sound click, never on page load, so first-picture time does not change.
- **The hash remembers Sound only as off.** Browsers refuse to start audio without a click, so a linked `#sound=1` cannot autoplay. Do not add it.

## Implementation

### 1. Two new readouts

**File**: `crates/simbiguity-physics-view/src/hands/readouts.rs`

Add `box_tilt_deg` and `marble_speed_cm_s` to `Readouts` and to `slot` as slots 12 and 13, measured from the puzzle box's and marble's rigid bodies. Unit tests: a level box reads 0°, the `box-tilted` preset reads about 15°, and the marble's speed is above 1 cm/s shortly after tilting and near 0 at rest.

**File**: `site/demos/hands/readouts.js`

Add `boxTilt: 12, marbleSpeed: 13` to `READOUT`. They are not shown in the panel.

### 2. Sound controller

**New file**: `site/demos/hands/sound.js`

`createHandsSoundController({ getReadouts, loadAudio, makeContext })`: `toggle()` loads the audio bridge on first use, and `frame()` watches the readouts and plays the roll and the click by the rules above. All browser objects are injected, so a node test can drive it with fakes.

**New file**: `site/demos/hands/sound.test.js`

Covers: no fetch before the first toggle, one roll per roll and not one per frame, re-arming after the marble rests, tilt clamped to ±45°, pan from the marble's position, the click once per seating, and nothing played while Sound is off.

### 3. Page

**File**: `site/demos/hands/demo.js`
**File**: `site/demos/hands/index.html`

Add a Sound button beside the presets and call the controller from the frame loop. Add the audio bridge's `.wasm` to the page's lazy-preload list, not its modulepreloads.

## Reused existing code

- `roll_sound`, `latch_sound` in `crates/simbiguity-audio-wasm/src/contact.rs` (glossary entries `roll_sound`, `latch_sound`)
- `Mixer` in `site/js/simbiguity-audio-mixer.js` (glossary entry `Mixer`)
- `SoundPlayer` in `site/demos/acoustics/components/sound-player.js` (glossary entry `SoundPlayer`): its `dry(samples, pan)` is the playback shape to copy
- `createHouseSoundController` in `site/demos/house/sound.js` for the lazy, gesture-gated loading
- `Readouts` in `crates/simbiguity-physics-view/src/hands/readouts.rs` (glossary entry `Readouts`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `box_tilted_preset_reads_its_tilt` | 15 | ±1 | target | degrees, slot 12 |
| `marble_at_rest_reads_no_speed` | 0 | 0.1 | target | cm/s, level box after settling |
| `plays_one_roll_per_roll` | 1 | — | target | rolls triggered over a 3 s tilt (node test in `sound.test.js`) |

## Scenarios to Demonstrate

- Tilting the puzzle box with Sound on: the marble rolls and the roll is heard, panned toward the low end.
- The pin pushed home into the keyhole: one click.
- Sound off (the default): the page is silent and fetches no audio `.wasm`.
- A box tilted back the other way: the roll pans the other way.