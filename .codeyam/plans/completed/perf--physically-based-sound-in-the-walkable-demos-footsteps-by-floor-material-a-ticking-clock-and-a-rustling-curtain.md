---
title: "perf -- Physically based sound in the walkable demos: footsteps by floor material, a ticking clock and a rustling curtain heard through room reverb, doors and a binaural head model"
mode: ui
createdAt: "2026-12-21T21:22:42Z"
prefix: "perf"
order: 37
source: manual
---

## Summary

The flagship room, the house and the walk demo are silent today. With this plan each page gets a **Sound** button, off by default. Turn it on and you hear the place:

- **Footsteps that follow the floor.** In the flagship room, walking on the oak boards gives a hard knock. Step onto the rug and the knock turns into a soft thud. In the walk demo, the pine ramp sounds different from the oak floor.
- **The alarm clock ticks.** You hear it from where it sits on the table. Turn your head and the tick moves from one ear to the other. In the house, walk away from the clock's room and the tick fades and gets duller. Close a door and it is muffled.
- **The curtain rustles in the breeze.** When you switch the breeze on, the linen curtain makes a soft rustle. The faster the cloth moves, the louder it gets, and it goes quiet when the cloth stops.
- **Every room has its own echo.** The echo is worked out from the room's size and what its surfaces are made of. A bare oak-and-plaster room rings. The rug, the sofa and the curtains damp it.

All of it is worked out in Rust from the same physics that the acoustics demo teaches (Sabine reverberation, door transmission loss, Hertz contact). The browser only plays what Rust tells it to. The sound engine is a small separate download (about 110 KB) that is fetched only when you press Sound. Pages that stay silent load exactly as fast as today.

## Key Decisions

- **The scene describes its acoustics as plain numbers, and the audio bridge listens to those numbers.** The rule is that bridges never depend on each other, and `simbiguity-render-wasm` must not pick up another engine. So none of the three scene bridges links `simbiguity-audio`. Instead each one exports an *acoustic layout*: a flat `f64` buffer listing rooms (boxes plus floor, wall and ceiling catalog materials), floor patches (the rug), portals (doors and the window, with leaf material and how far open), absorbers (furniture: catalog material and surface area) and emitters (clock, curtain). The format lives in the foundation crate `simbiguity-geometry`, which every bridge already uses. That fits ARCHITECTURE.md's rule that "a room is drawn by the renderer, collided with by physics and measured by acoustics". JS copies the buffer from one wasm memory into the other, which is pure plumbing.
- **A sound command buffer, replayed by a thin JS executor.** This mirrors the draw-command design. `simbiguity-audio` runs a fixed-step `Soundscape` at 1/60 s. Each step writes zero or more events: which pre-made sample bank entry to play, its start offset in samples within the step, its overall gain, how much goes dry versus to the reverb, the reverb room, the interaural delay for each ear, and the head-shadow filter coefficients for each ear. JS turns each event into `AudioBufferSourceNode → IIRFilterNode/DelayNode per ear → ChannelMergerNode`, plus a `ConvolverNode` holding the room impulse response that Rust made. JS does no arithmetic beyond `ctx.currentTime + offset`.
- **Our own binaural approximation, with no HRTF data.** Two textbook models, both hand-checkable, replace today's `StereoPannerNode`:
  - **Woodworth's ITD** (interaural time difference): `ITD = (a/c)(θ + sin θ)`, with head radius a = 0.0875 m and c = 343 m/s. That gives 0.656 ms at 90°.
  - **Brown–Duda's single-pole head-shadow filter** (ILD, interaural level difference): `H = (1 + jαω/2ω₀)/(1 + jω/2ω₀)`, with ω₀ = c/a and `α(θ) = 1.05 + 0.95·cos(θ/150°·180°)`. At high frequency the near ear gets α = 2.0 (+6.02 dB) and the far ear gets α ≈ 0.281 (−11.0 dB). That is a 17.0 dB ILD at 90°.
  - Rust bilinear-transforms the filter into first-order IIR coefficients, and `IIRFilterNode` plays them as given.
- **The physics in the sounds:**
  - **Footsteps:** a heel strike is a `contact::Collision` (leather heel on the floor's catalog `Solid`) rung through `contact::strike` on the floor's modes. Wool carpet's low modulus stretches the contact time, and `contact_spectrum` then removes the highs. That is the same physics behind ISO 10140 impact-sound improvement for floor coverings.
  - **Gait:** a footfall every 0.70 m of horizontal eye travel while the eye height is steady (grounded). Each step's variant is picked by `simbiguity_core::rng::Rng::with_stream(seed, step_index)`, so the same walk gives the same steps.
  - **Clock:** an escapement impulse on the `"brass"` modal body at a fixed beat rate, heard through `Scene::hear` (inverse-square, portal occlusion, room reverberant field).
  - **Curtain:** seeded band-limited noise whose level follows the cloth's mean speed. The flagship adds this as a new readout. Its power goes as v², and it is silent below 0.02 m/s.
- **Sample banks are made once, and steps only pick.** On load, Rust makes 4 footstep variants per floor material in the layout, 1 clock tick and one 0.25 s rustle grain per seed. A step then only does bookkeeping. That keeps `audio_world_step` well under a tenth of a millisecond.
- **Web Audio rules:**
  - The `AudioContext` is created inside the Sound button's click handler, as autoplay policy requires, and `resume()` is called there too.
  - The context is suspended on `visibilitychange` → hidden and resumed on return.
  - At most 16 voices are live at once. Rust drops the quietest events beyond that, deterministically.
  - Events are scheduled 100 ms ahead of `currentTime`.
  - No AudioWorklet in this milestone. Events are short one-shots and a worklet would need a second module plus SharedArrayBuffer (COOP/COEP), which GitHub Pages cannot send. It is noted as a follow-up if continuous beds grow.
- **Determinism:** `Soundscape` implements `simbiguity_core::Simulation` with a `Snapshot`. The same layout, seed and pose sequence give a bit-identical event buffer and sample banks. The audio bridge's existing determinism probe (`audio_det_probe`/`audio_det_replay`) gains a "walk the flagship layout" scenario.
- **Follow-ups (not in this milestone):**
  - **Rain on the window**, as Poisson water-drop `Collision`s on `"glass"`. It waits for a room demo that actually shows rain, likely `perf--one-walkable-world-step-out-of-a-furnished-cottage-onto-the-landscape-under-one-live-sun-with-exterior-portals`, so the sound never contradicts the picture.
  - **Furnished house rooms** come for free when `perf--real-rooms-everywhere-the-box-room-demos-get-furnished-finished-rooms-from-the-prop-kit` lands, because the house layout reads its props.
  - **An AudioWorklet** for continuous beds.

## Implementation

### 1. Acoustic layout: one plain-number description of a place's sound

**New file**: `crates/simbiguity-geometry/src/acoustic_layout.rs`
**File**: `crates/simbiguity-geometry/src/lib.rs`

- Add `AcousticLayout` with these parts:
  - `rooms: Vec<LayoutRoom { min: [f64;3], max: [f64;3], floor: u16, walls: u16, ceiling: u16 }>`
  - `patches: Vec<FloorPatch { room, min: [f64;2], max: [f64;2], material: u16 }>`
  - `portals: Vec<LayoutPortal { rooms: [u16;2] /* u16::MAX = outside */, centre, width, height, leaf: u16, open: f64 }>`
  - `absorbers: Vec<Absorber { room, material: u16, area: f64 }>`
  - `emitters: Vec<Emitter { kind: EmitterKind /* Clock, Curtain */, room, position: [f64;3] }>`
- Material fields are indices into `simbiguity_materials::all()`. Add `simbiguity-materials` (foundation → foundation is allowed) for `material_index(id)`.
- Add `encode(&self) -> Vec<f64>` (a versioned header plus counts, then the records) and `decode(&[f64]) -> Result<AcousticLayout, GeometryError>`.
- Tests:
  - A round trip is lossless.
  - A truncated buffer is refused with an error, not a panic.
  - A `FloorPatch` outside its room is refused.

### 2. Binaural approximation: Woodworth ITD and Brown–Duda head shadow

**New file**: `crates/simbiguity-audio/src/binaural.rs`
**File**: `crates/simbiguity-audio/src/lib.rs`

- `pub const HEAD_RADIUS: f64 = 0.0875`.
- `woodworth_itd(azimuth) -> f64`.
- `head_shadow_alpha(angle_from_ear) -> f64`.
- `head_shadow_gain_db(angle_from_ear, frequency) -> f64` (the analogue magnitude, for tests).
- `head_shadow_iir(angle_from_ear, sample_rate) -> ([f64;2],[f64;2])`: bilinear-transformed feedforward and feedback coefficients for `IIRFilterNode`.
- `Ears::for_direction(listener_yaw, source_dir) -> Ears { delay_s: [f64;2], iir: [([f64;2],[f64;2]);2] }`. Only the far ear is delayed.
- Each doc comment teaches the model and cites Woodworth (1938) and Brown & Duda (1998).
- Tests: the acceptance values below, plus that the digital filter's magnitude at 4 kHz matches the analogue one within 0.5 dB at 44.1 kHz.

### 3. Soundscape: footsteps, clock, curtain and room reverb at a fixed step

**New file**: `crates/simbiguity-audio/src/soundscape.rs`
**File**: `crates/simbiguity-audio/src/lib.rs`

- `Soundscape::from_layout(&AcousticLayout, seed) -> Result<Soundscape, AudioError>` does four things:
  - Builds a `scene::Scene` from the rooms and portals. Each `acoustics::Room` gets the shell surfaces via `Surface::of(id, area)`, with floor patches subtracted from the floor area and absorbers added as extra `Surface`s.
  - Makes each room's IR with `impulse::impulse_response(rt60_eyring, SAMPLE_RATE, 2.0, seed ^ room)`.
  - Builds the sample banks (`contact::strike` per floor material × 4 variants, the clock tick, the rustle grains).
  - Places the emitters as `spatial::Source`s.
- `step(&mut self, input: &WorldInput { eye: [f64;3], yaw: f64, grounded: bool, door_open: [f64; N], curtain_speed: f64 }) -> &[SoundEvent]`. Within one step it:
  - Updates the gait (footfall every `STRIDE_M = 0.70`, on the floor patch or room floor under the eye).
  - Advances the clock phase (`TICKS_PER_S = 2.0`, a typical mantel-clock beat).
  - Adds a rustle grain when the curtain speed is above `RUSTLE_THRESHOLD_M_S = 0.02`.
  - For each event, calls `Scene::hear` for gain, direct fraction and cutoff, then `binaural::Ears` for the per-ear delay and IIR.
  - Caps the events at `MAX_VOICES = 16`, quietest first out.
- Implement `Simulation`/`Snapshot` from `simbiguity-core`.
- No `unwrap()`: errors go through `AudioError`.
- Worked-example tests, per the table below:
  - The bare flagship shell's RT60.
  - Ten footfalls over 7.0 m.
  - Zero footfalls standing still.
  - Rug versus oak above 1 kHz.
  - The clock behind a closed versus open door.
  - Rustle silent when still, and rising with speed.
  - Bit-identical replay.
- Timing:
  - A regression guard uses `simbiguity_core::timing::measure_interleaved_ratio` and `check_ratio_budget`.
  - An `#[ignore = "realtime_budget"]` step-cost test is added.
  - Both are listed in `crates/simbiguity-audio/timing-inventory.toml`.

### 4. Audio bridge: load a layout, step it, hand back the command buffer

**New file**: `crates/simbiguity-audio-wasm/src/world.rs`
**File**: `crates/simbiguity-audio-wasm/src/lib.rs`
**File**: `crates/simbiguity-audio-wasm/src/determinism.rs`

- Exports use only the C-mappable types in `repo-rules/src/bridge_headers.rs`:
  - `audio_world_layout_buf(len: u32) -> *mut f64`
  - `audio_world_load(len: u32, seed: u32) -> i32`
  - `audio_world_step(x, y, z, yaw_deg: f64, grounded: u32, curtain_speed: f64) -> i32`, which returns the event count
  - `audio_world_set_portal(i: u32, open: f64) -> i32`
  - `audio_world_events_ptr() -> *const f64`, with a fixed stride documented in a `world_event` layout module, as `heard` does in `state.rs`
  - `audio_world_bank_count/len/ptr(i)`
  - `audio_world_ir_len/ptr(room)`
- Add a determinism scenario that walks a fixed pose script through an embedded copy of the flagship layout buffer, and update the golden.
- Run `cargo run -p xtask -- exports` and `-- headers` to regenerate `site/js/engines/audio.exports.js` and the C header.
- Native unit tests drive the exports end to end.

### 5. Scene bridges export their acoustic layouts

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`
**File**: `crates/simbiguity-render-wasm/src/flagship_scene/layout.rs`
**File**: `crates/simbiguity-house-wasm/src/house_scene.rs`
**File**: `crates/simbiguity-walk-wasm/src/walk.rs`

- **Flagship:**
  - Build the `AcousticLayout` next to `place_room_architecture`. Use `ROOM_SIZE` 4.8 × 3.0 × 4.4 m, `"oak"` floor and `"lime-plaster"` walls and ceiling.
  - The rug is a `"wool-carpet"` patch, 2.45 × 1.85 m, at its placed position.
  - The window is a 1.50 × 1.60 m `"glass"` portal to the outside on the +x wall. The door is an `"oak"` portal at the −z wall.
  - Absorbers come from each placed prop: its catalog material × its `simbiguity_geometry::measure` `area_per_material`. The sofa, curtain and books count here.
  - Emitters are the `"alarm_clock"` slot position and the curtain at x = +2.4.
  - Add the export `render_flagship_acoustic_layout_ptr/len`.
  - Append a 19th readout, the curtain cloth's mean particle speed (m/s), to `refresh_readouts`, and bump `FLAGSHIP_READOUT_COUNT` to 19.
- **House:**
  - One room per `room_bounds(c, r)` (5 × 2 rooms, each 4 m and 2.6 m high), with floor material from `house_scene`'s floorboards (`"oak"`).
  - The doors become portals with `"walnut"` leaves. Their open state follows `house_set_door`.
  - The clock emitter goes at the `"alarm_clock"` `ScannedSlot`.
  - Export `house_acoustic_layout_ptr/len`.
- **Walk:**
  - Make patches from the level pieces using `piece_material` (`"oak"` floor and stairs, `"pine"` ramp).
  - Export `walk_acoustic_layout_ptr/len`.
- Tests in each bridge:
  - The flagship layout has the oak floor, the 4.53 m² rug patch and the glass window portal.
  - The house rooms tile the plan with one portal per door.
  - The walk ramp patch is pine.

### 6. Thin JS executor and the Sound button on three pages

**New file**: `site/js/simbiguity-soundscape.js`
**New file**: `site/js/simbiguity-soundscape.test.js`
**File**: `site/js/simbiguity-audio.js`
**File**: `site/demos/flagship-room/index.html`
**File**: `site/demos/flagship-room/session.js`
**File**: `site/demos/house/index.html`
**File**: `site/demos/house/controls.js`
**File**: `site/demos/walk/index.html`
**File**: `site/demos/walk/runner.js`

- Add the `World` methods to `AcousticsBridge` in `simbiguity-audio.js`.
- `simbiguity-soundscape.js` exports `createSoundscape({ loadAudio, layout, makeContext })`:
  - On the first `enable()`, which must be called from a click, it lazily runs `loadAudio(new URL("../pkg/simbiguity_audio_wasm.wasm", …))`, makes the `AudioContext`, builds the `AudioBuffer`s from the banks and IRs, and creates one `ConvolverNode` per room.
  - `frame(readouts)` advances `audio_world_step` once per 1/60 s of simulated time accumulated. It replays each event as source → per-ear `IIRFilterNode` (coefficients from Rust) → per-ear `DelayNode` → `ChannelMergerNode`, plus a send to the room convolver. The start time is `currentTime + 0.1 + offset`.
  - It suspends and resumes on `visibilitychange`.
- Each page:
  - Adds an `aria-pressed` **Sound** toggle, off by default.
  - Passes its scene bridge's layout buffer and pose readouts. Flagship and walk use the readouts eye and yaw; house uses `house_pose`.
  - Forwards door toggles (house `toggleDoor`).
- JS tests use a fake `AudioContext`:
  - With sound off, no audio wasm is fetched.
  - Events map to the right node parameters with no arithmetic beyond the scheduling time.
  - Voices never exceed 16.
  - The context is made only inside a click.

## Reused existing code

Source files: `crates/simbiguity-audio/src/acoustics.rs` (`rt60_eyring`), `crates/simbiguity-audio/src/scene.rs` (`MUFFLE_DB`, `Scene::hear`), `crates/simbiguity-materials/src/catalog.rs` (`ABS_WOOD_FLOOR`, `ABS_CARPET`, `ABS_PLASTER`, `ABS_GLASS`, `ABS_LIGHT_FABRIC`), `crates/simbiguity-geometry/src/measure.rs` (`area_per_material`).

- `crates/simbiguity-audio` (from the completed `room-acoustics-and-spatial-audio-computed-from-the-room` and `contact-sounds-what-a-struck-rolling-or-scraping-object-sounds-like-from-its-material-and-shape` plans):
  - `acoustics::Room`/`Surface::of`/`rt60_eyring`
  - `scene::Scene::hear` (inverse-square, portal transmission loss, `MUFFLE_DB`, reverberant field)
  - `spatial::Portal`/`Source`/`Listener`/`Heard`
  - `impulse::impulse_response`/`measure_rt60`
  - `contact::Collision`/`Hit`/`strike`/`contact_spectrum`
  - `modal::Solid::from_catalog`/`modes`
- `simbiguity-materials` (completed `shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds`): cited octave-band absorption, for example `ABS_WOOD_FLOOR` [0.15, 0.11, 0.10, 0.07, 0.06, 0.07], `ABS_CARPET`, `ABS_PLASTER`, `ABS_GLASS`, `ABS_LIGHT_FABRIC`, plus transmission loss and the moduli used for contact.
- `crates/simbiguity-audio-wasm`:
  - The error and status pattern, `catalog::materials`/`material_index`.
  - The `determinism.rs` probe and replay contract (from the completed `one-determinism-contract-for-every-bridge-…` plan).
- `site/js/simbiguity-audio.js` (`AcousticsBridge`), `site/js/engines/audio.js` (`loadAudio`), and the gesture-gated `AudioContext` pattern in `site/demos/acoustics/components/sound-player.js` and `site/demos/waves/demo.js`.
- `site/js/simbiguity-audio-mixer.js` `Mixer`. Its dry/wet/convolver wiring is the template for the per-ear executor, which replaces its `StereoPannerNode`.
- Scene data:
  - Flagship: `ROOM_SIZE`, `place_room_architecture`, `place_curtain_and_rail`, the rug from `clutter::rug(2.45, 1.85, …)`, the `alarm_clock` asset slot.
  - House: `room_bounds`, `Door`, `ScannedSlot`, `CROSS_DOORS`, `house_pose`, `house_set_door`.
  - Walk: `piece_material`.
- `simbiguity_geometry::measure` `area_per_material` for absorber areas, `simbiguity_core::rng::Rng::with_stream`, and `simbiguity_core::timing::{measure_interleaved_ratio, check_ratio_budget}`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `woodworth_itd_at_90_degrees` | 0.656 ms | ±0.002 | required | (0.0875/343)·(π/2 + 1) |
| `woodworth_itd_straight_ahead_is_zero` | 0 ms | ±1e-12 | required | θ = 0 |
| `head_shadow_high_frequency_ild_at_90_degrees` | 17.0 dB | ±0.1 | required | near α = 2.0 (+6.02 dB), far α = 1.05 + 0.95·cos 216° = 0.281 (−11.0 dB) |
| `head_shadow_iir_matches_analogue_at_4khz` | 0 dB | ±0.5 | required | bilinear filter vs analogue magnitude at 44.1 kHz |
| `layout_round_trip_is_lossless` | 1 | — | required | encode → decode equals the original |
| `flagship_bare_shell_rt60_1khz` | 1.91 s | ±1% | required | V = 63.36 m³; A = 16.59·0.07 + 4.53·0.37 + 21.12·0.03 + 52.8·0.03 + 2.4·0.12 = 5.34 m² sabins; 0.161·63.36/5.34 (Sabine, shell + rug + window only) |
| `flagship_furnished_rt60_500hz` | 0.6 s | ±0.2 | target | realism floor: furnished living rooms measure ~0.4–0.8 s; absorbers from sofa, curtain, books bring the 1.9 s shell down |
| `footfalls_every_0_7_m` | 10 | exact | required | 7.0 m straight walk at 1.4 m/s, grounded |
| `standing_still_makes_no_footsteps` | 0 | exact | required | 600 steps at one pose |
| `rug_footstep_quieter_than_oak_above_1khz` | ≥ 15 dB | — | target | carpet's low modulus lengthens contact time (cf. ISO 10140 impact improvement of floor coverings) |
| `clock_through_closed_door_quieter_than_open` | ≥ 10 dB | — | target | house: walnut door leaf transmission loss vs open portal |
| `curtain_rustle_silent_when_still` | 0 | exact | required | events below 0.02 m/s cloth speed |
| `curtain_rustle_louder_with_breeze` | 6.02 dB | ±0.1 | required | power ∝ v²: doubling speed adds 20·log10(2) |
| `voice_cap_holds` | ≤ 16 | — | required | live voices per step, quietest dropped deterministically |
| `soundscape_replay_is_bit_identical` | 1 | — | required | same layout, seed, pose script → identical event buffer and banks over 600 steps |
| `world_step_cost` | ≤ 0.1 ms | — | advisory | `#[ignore = "realtime_budget"]`, per 1/60 s step on the reference core |
| `world_step_ratio_guard` | ≤ 1.25 | — | target | median ratio vs reference loop, interleaved; baseline recorded when it lands |
| `bank_build_cost` | ≤ 40 ms | — | advisory | one-time footstep/tick/rustle banks + IRs for the flagship layout |
| `sound_off_fetches_no_audio_wasm` | 0 | exact | required | JS test: page load with Sound off makes no request for simbiguity_audio_wasm.wasm |
| `sound_on_frame_p95_delta_ms` | ≤ 0.5 | — | target | flagship walk p95 frame interval with Sound on minus Sound off, browser bench |

## Scenarios to Demonstrate

- Flagship room, Sound on, walking from the oak boards onto the rug: the footsteps soften from a knock to a thud.
- Flagship room, Sound on, standing still and turning slowly: the clock's tick moves from the right ear to the left.
- Flagship room with the breeze on, then off: the curtain rustles while the cloth swings and goes quiet as it settles.
- House, Sound on, walking out of the clock's room and closing the door: the tick drops by about 10 dB and loses its highs, then comes back clearly when the door reopens.
- Walk demo, Sound on, walking up the pine ramp and back onto the oak floor: two distinct footstep timbres.
- Any of the three pages with Sound off: no audio wasm request in the network log, and the same load time as before.