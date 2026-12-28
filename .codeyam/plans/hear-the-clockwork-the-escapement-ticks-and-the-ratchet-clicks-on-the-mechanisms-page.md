---
title: "Hear the clockwork: the escapement ticks and the ratchet clicks on the Mechanisms page"
mode: ui
createdAt: "2026-12-28T11:44:41Z"
source: manual
---

## Summary

The Mechanisms page's clockwork bench has a seconds pendulum ticking an anchor escapement and a ratchet whose pawl clicks over the teeth. The readouts count them ("15 ticks", "slipped 0.8 mrad … (3 clicks)"), but you cannot hear them, and the sound of a clock is the first thing anyone knows about it. The room-acoustics plan left "pendulum clock ticks" as an unbuilt sound source. This plan adds a **Sound** button to the Mechanisms page. With it on, every tick the simulation counts plays an escapement tick, and every ratchet click plays a pawl click, each synthesised by the audio engine from the parts' materials. The tick's spacing is the simulation's own, so a learner who lengthens the pendulum hears it slow down.

## Investigation

- Readouts: `site/demos/mechanisms/readouts.js` `READOUT` has `ratchetClicks: 17`, `clockTicks: 25`, `clockInterval: 26`, `clockLength: 27`. They come from `physics_mech_readout` in `crates/simbiguity-physics-wasm/src/mechanisms.rs` (slot 25 `r.clock_ticks`, 17 `r.ratchet_clicks`), filled by the clockwork view in `crates/simbiguity-physics-view/src/mechanisms/clockwork.rs`. Presets include `clock-ticking` (`site/demos/mechanisms/state.js:20`) and the `start-clock` action (`site/demos/mechanisms/mechanisms.js:24`).
- Page: `site/demos/mechanisms/demo.js` runs `startFrameLoop` and calls `showReadouts(document, room.readouts())` each frame. It loads no audio.
- Audio engine: `crates/simbiguity-audio-wasm/src/contact.rs` builds contact sounds from catalog solids with modal synthesis. `latch_sound()` (line 242) is a thin brass tongue clamped at one end and snapped by a steel strike plate, which is physically a ratchet pawl. There is no escapement tick. The Acoustics page's clock (`SoundPlayer.tick` in `site/demos/acoustics/components/sound-player.js`) uses `impact(0, 0.02, 0.02)`, a 20 g drop onto a room floor, which stands in for a tick but is not one.
- JS bridge: `contactLatch()` in `site/js/simbiguity-audio.js`; `loadAudio` in `site/js/engines/audio.js`; `Mixer` in `site/js/simbiguity-audio-mixer.js`. The browser-API record for the audio bridge is `api/browser-abi/audio.txt` (version 1).

## Key Decisions

- **A real escapement tick, built like the latch.** Add `tick_sound()` to the audio bridge: a hardened-steel pallet striking a brass escape-wheel tooth (both from the material catalog), with the wheel's modes ringing, and the softer "tock" of the opposite pallet as a second, quieter strike. One new export, `audio_contact_tick`. Adding an export is allowed at the same ABI version; regenerate `api/browser-abi/audio.txt` and `site/js/engines/audio.exports.js` with the xtask commands, not by hand.
- **The ratchet reuses `latch_sound`.** A brass spring pawl snapped over a steel tooth is what that model already is. Say so in its doc comment.
- **Play on the counter, not on a timer.** When `clockTicks` rises by n between frames, play n ticks spaced by `clockInterval` (or by the frame time when n > 1). The same for `ratchetClicks`. A timer would tick at 1 s even when the simulation is paused or the pendulum is lengthened, which would be wrong.
- **Lazy and gesture-gated** like `site/demos/house/sound.js`: no audio `.wasm` fetched until Sound is clicked. Paused simulation means silence.
- **Budget.** The audio `.wasm` grows by one function. If it passes its size budget, add an allowance file under `site/pkg-budget/allowances/` for this branch rather than raising the base line.

## Implementation

### 1. The tick

**File**: `crates/simbiguity-audio-wasm/src/contact.rs`

Add `tick_sound()` with a doc comment giving the materials and sizes, and tests: deterministic (same samples twice), finite and limited to ±1, louder first strike than second, and a brighter spectrum than the latch (shorter steel-on-brass contact time).

**File**: `crates/simbiguity-audio-wasm/src/lib.rs`

Export `audio_contact_tick`, then regenerate the export list and the browser-API record.

**File**: `site/js/simbiguity-audio.js`

Add `contactTick()` beside `contactLatch()`.

### 2. Sound controller

**New file**: `site/demos/mechanisms/sound.js`

`createMechanismsSoundController({ getReadouts, loadAudio, makeContext })`: `toggle()` and `frame()`, playing ticks and clicks from counter deltas by the rule above.

**New file**: `site/demos/mechanisms/sound.test.js`

Covers: no fetch before the first toggle; one tick per counted tick; n ticks spread when a frame counts several; no sound while paused or with Sound off; ratchet clicks play the latch.

### 3. Page

**File**: `site/demos/mechanisms/demo.js`
**File**: `site/demos/mechanisms/index.html`

A Sound button and a call to the controller from the frame loop.

## Reused existing code

- `latch_sound` in `crates/simbiguity-audio-wasm/src/contact.rs` (glossary entry `latch_sound`) and the modal-synthesis helpers it uses
- `Mixer` in `site/js/simbiguity-audio-mixer.js` (glossary entry `Mixer`)
- `createHouseSoundController` in `site/demos/house/sound.js` for lazy loading
- `SoundPlayer` in `site/demos/acoustics/components/sound-player.js` (glossary entry `SoundPlayer`) for the dry-playback shape

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `tick_sound_is_deterministic` | 1 | — | required | identical samples on two calls |
| `plays_one_tick_per_counted_tick` | 15 | 0 | target | ticks played over 15 counted ticks (node test in `sound.test.js`) |

## Scenarios to Demonstrate

- The `clock-ticking` preset with Sound on: one tick a second, matching the readout's "tick every 1.002 s".
- The ratchet slipping under load: a burst of clicks matching the click count.
- Paused with Sound on: silence.
- Sound off (default): no audio `.wasm` requested.