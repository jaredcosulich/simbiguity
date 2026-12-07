---
title: "Contact sounds: what a struck, rolling or scraping object sounds like, from its material and shape"
mode: backend
createdAt: "2026-12-06T15:34:57Z"
source: manual
dependsOn: ["room-acoustics-and-spatial-audio-computed-from-the-room", "shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

The room acoustics plan gives simbiguity reverberation, occlusion and spatial audio, and it lets rigid-body impacts drive sound sources, but it does not say what an impact sounds like. A key hitting an oak floor, a steel ball rolling inside a walnut box, a latch clicking home, a book sliding across a table: each has a sound fixed by the object's material, shape and how it was struck. Players read these sounds without thinking, and some puzzles depend on them (find where the ball is inside a box by listening). This plan adds physically based contact sounds to `simbiguity-audio`: modal synthesis of struck objects from their material and dimensions, impact excitation from the physics engine's contact impulses, and rolling and scraping from contact speed and surface roughness.

## Key Decisions

- **Modal synthesis.** An object rings at its natural modes; each mode is a decaying sine with a frequency, damping and amplitude that depend on where it was struck. Frequencies come from closed-form results for bars, plates and shells (Euler–Bernoulli for bars and keys, Kirchhoff plates for panels and box lids), scaled by the material's stiffness and density. A game may supply measured modes for a hero object.
- **Material data from the shared catalog.** This plan adds Young's modulus and a loss factor (internal damping) to `simbiguity-materials`, with sources, so a brass key and an oak box differ for physical reasons.
- **Impact excitation from contact physics.** The physics engine reports contact impulses, speeds and the two bodies' materials; the caller passes them in as plain data. The contact time comes from Hertz contact theory, and it sets how bright the hit sounds: a hard, short contact excites high modes and a soft one doesn't.
- **Rolling and scraping as filtered noise driven by contact speed and roughness**, following published procedural models, so a ball rolling faster sounds faster and a ball on felt is quieter than on wood.
- **No dependency on physics.** `simbiguity-audio` keeps its rule: it takes plain event data, never imports `simbiguity-physics`.
- **Deterministic sample generation** at 48 kHz, so replays sound identical, with WebAudio only playing buffers.

## Implementation

### 1. Material properties

**New file**: `crates/simbiguity-materials/src/catalog.rs` (created by the material-catalog plan; this plan extends it)

Add Young's modulus and loss factor to each entry, with citations.

### 2. Modes

**New file**: `crates/simbiguity-audio/src/modal.rs`

Mode sets for bars, plates and shells from dimensions and material; strike-position weighting; decay from the loss factor.

### 3. Excitation, rolling and scraping

**New file**: `crates/simbiguity-audio/src/contact.rs`

Hertz contact duration, impact excitation, and rolling and scraping models driven by speed and roughness.

### 4. Demo and model card

A "tap the table" demo: drop a key, a coin and a book on oak, slate and felt, and roll a ball in a wooden box tilted by a slider. Capabilities entries state the assumptions (linear modes, no nonlinear rattles, simplified shapes).

## Reused existing code

- `simbiguity-audio`'s source and spatialization types from the room-acoustics plan this depends on
- The material catalog from the shared-material-catalog plan
- `sin_cos` and `exp` in `crates/simbiguity-math/src/float.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `steel_bar_first_free_mode` | 3113 Hz | ±1% | required | free–free bar, 0.1 m long, 6 mm square, E = 200 GPa, ρ = 7850 kg/m³ |
| `oak_decay_time_from_loss_factor` | 0.220 s | ±0.002 | required | T60 = 6.908/(π·f·η), f = 1000 Hz, η = 0.01 |
| `harder_contact_is_shorter` | ≥ 3 | — | target | contact-time ratio, steel ball on felt vs on oak |
| `faster_rolling_is_louder` | ≥ 6 dB | — | target | 0.5 m/s vs 0.1 m/s on oak |
| `sound_buffers_replay_bit_identical` | 0 differing samples | exact | required | |
| `contact_sound_synthesis_cost` | ≤ 0.2 ms | — | advisory | per impact, native |

## Scenarios to Demonstrate

- A key dropped on oak, then on a rug
- A ball rolling in a wooden box: listen to tell which corner it is in
- A latch clicking shut, and a book sliding across a table