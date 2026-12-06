---
title: "Light in the air: sunbeams, fog and dust motes"
mode: ui
createdAt: "2026-12-06T13:28:09Z"
source: manual
dependsOn: ["soft-shadows-for-sun-spot-and-point-lights", "hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

Light you can see in the air is one of the strongest cues that a room is real: sunbeams through a dusty window, a lamp's glow in a smoky study, dust motes drifting in a shaft of light. The queued lighting plans light surfaces only; the air between them stays perfectly clear. This plan adds participating media to the renderer: air that scatters and absorbs light, shafts shaped by the soft-shadow maps, and dust motes that drift and sparkle. The physics is checked against textbook answers (Beer–Lambert absorption, a correctly normalised scattering phase function), so it also teaches why the sky is bright and why fog hides distance.

## Key Decisions

- **Ray-marched single scattering in a froxel grid.** Scattering is accumulated in a low-resolution camera-aligned 3D grid, then applied to the frame. That's the standard real-time method; it keeps the cost bounded and works with every light type.
- **Henyey–Greenstein phase function.** One parameter (`g`) moves between forward-scattering dust and even fog. It is easy to normalise and to test.
- **Density from data, not hard-coded.** The medium's density per region (a dusty attic, a smoky room) is a plain field the scene provides, so the fluids engine's smoke density can feed it later without the renderer depending on fluids.
- **Dust motes as instanced particles.** Seeded drift with `Rng`, lit only when inside a light shaft (sampled from the shadow map), so they sparkle in the beam and vanish outside it. All logic is in Rust; the JS runs one shader.
- **Depends on soft shadows and HDR.** Shafts need shadow maps, and scattered light needs high dynamic range to look right.

## Implementation

### 1. Medium description

**File**: `crates/simbiguity-render/src/scene.rs`

Add a participating-medium description to `Scene`: global density, scattering and absorption coefficients, phase `g`, and optional local density volumes.

### 2. Scattering math

**New file**: `crates/simbiguity-render/src/media.rs`

Beer–Lambert transmittance, the Henyey–Greenstein phase function and froxel-grid sizing, all in Rust with tests. Docs explain scattering versus absorption for a learner.

### 3. Draw commands and shader

**File**: `crates/simbiguity-render/src/commands.rs`

Commands for the froxel scattering pass and its composite, and the matching shader in `site/js/shaders/`.

### 4. Dust motes

**New file**: `crates/simbiguity-render/src/motes.rs`

Seeded mote positions and drift, emitted as one instanced draw.

### 5. Capabilities and demo

**File**: `crates/simbiguity-render/capabilities.toml`

Add "Light in the air" proved by the tests below, plus a demo: a dusty room with a sunbeam and a smoky study with a lamp.

## Reused existing code

- `Scene` in `crates/simbiguity-render/src/scene.rs`
- `Command` and `CommandBuffer` in `crates/simbiguity-render/src/commands.rs`
- The bloom pass and its shaders (`site/js/shaders/blur.frag`, `site/js/shaders/composite.frag`) as the model for a full-screen composite
- `Rng` in `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fog_transmittance_over_ten_metres` | 0.3679 | ±1e-4 | required | Beer–Lambert e^(−σd), σ = 0.1 /m, d = 10 m |
| `henyey_greenstein_integrates_to_one` | 1.0 | ±1e-3 | required | over the sphere, for g = −0.5, 0, 0.8 |
| `isotropic_phase_is_one_over_four_pi` | 0.0796 | ±1e-4 | required | g = 0 gives 1/(4π) |
| `no_medium_leaves_the_frame_unchanged` | 0 | ±1e-6 | required | zero density adds no light |
| `motes_snapshot_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Tests

- `shadowed_air_scatters_no_light`: a froxel fully inside a shadow receives no in-scattered light from that light.

## Scenarios to Demonstrate

- A sunbeam through a dusty window, with motes sparkling only inside it
- The same room with the medium turned off, for comparison
- A smoky study lit by one lamp
- Fog in a long hallway hiding its far end