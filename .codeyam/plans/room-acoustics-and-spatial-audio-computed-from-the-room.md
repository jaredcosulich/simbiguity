---
title: "Room acoustics and spatial audio computed from the room"
mode: ui
createdAt: "2026-12-05T20:13:29Z"
source: manual
dependsOn: ["render-a-whole-house-first-person-camera-frustum-and-portal-culling-level-of-detail", "shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

Sound sells a place: footsteps that change from wood to stone, a clock ticking in the next room, a hall that echoes and a library that doesn't. This plan adds spatial audio and room acoustics computed from the room itself: reverberation time from volume and surface materials (Sabine and Eyring), occlusion through walls and doorways, and distance attenuation. Physics drives the sound, so it is both realistic and teachable.

## Key Decisions

- **Absorption and transmission loss come from the shared catalog.** Octave-band absorption and wall transmission loss are read from `simbiguity-materials`, so a room sounds like what it looks like. This crate's `materials.rs` becomes lookups, with no table of its own.
- **Reverb from physics:** RT60 = 0.161·V / A (Sabine), with Eyring for absorptive rooms; material absorption coefficients by octave band from published tables (cited).
- **Rooms and portals from the whole-house rendering plan** decide occlusion: sound reaches you through open doorways, muffled through closed doors (transmission loss by material).
- **No dependency on the renderer or other engines.** `simbiguity-audio` takes rooms, portals, materials and sound sources as its own plain data types. The bridge or game converts the whole-house plan's room and portal data, and the waves and physics engines' outputs, into those types. So the audio crate never imports `simbiguity-render`, `simbiguity-waves` or `simbiguity-physics`, which keeps it to the engine layer's rules.
- **Synthesis in Rust, playback in WebAudio.** Rust produces the parameters (and impulse responses for convolution); JS only wires nodes. No audio files needed for reverb.
- **Sources from the simulations:** the waves engine's strings and pipes, pendulum clock ticks, contact impulses from rigid bodies (a book hitting the floor is as loud as its impact).

## Implementation

### 1. Acoustics

**New crate**: `crates/simbiguity-audio/src/lib.rs` (`acoustics.rs`, `materials.rs`, `spatial.rs`, `impulse.rs`)

### 2. Bridge and demo

**New file**: `crates/simbiguity-audio-wasm/src/lib.rs`
**New file**: `site/demos/acoustics/index.html` (change a room's size and materials; hear and see RT60 change)

### 3. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-audio` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `audio` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.
- `simbiguity-audio-wasm` is a bridge (layer 6: the top layer; nothing depends on it, including other bridges). It needs no umbrella feature.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

If the world builder (`simbiguity-world`) has landed, also add this engine's world adapter behind a feature, following the adapter guide in that crate's docs, so worlds built from material descriptions drive it automatically. If it hasn't landed, the world builder plan leaves the slot ready.

## Reused existing code

- Rooms and portals from the whole-house rendering plan
- Contact impulses from the rigid-body contacts plan
- Audio sample output from the waves engine plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sabine_rt60_example_room` | 1.27 s | ±1% | required | 10×8×4 m room, A = 40.6 m² sabins: 0.161·320/40.6 |
| `inverse_square_level_drop` | 6.02 dB | ±0.01 | required | doubling distance |
| `closed_door_attenuates_more_than_open` | 1 | — | required | |
| `impulse_response_decay_matches_rt60` | 1.27 s | ±5% | target | measured from the generated response |

## Scenarios to Demonstrate

- Walk from the stone hall into the carpeted library: the echo drops away
- A clock ticking behind a door that you hear more clearly when the door opens
- A book dropped on wood vs on carpet