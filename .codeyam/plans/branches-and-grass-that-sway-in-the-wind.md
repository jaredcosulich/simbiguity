---
title: "Branches and grass that sway in the wind"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
dependsOn: ["trees-and-plants-that-grow-toward-the-light-and-change-colour-with-the-seasons"]
---

## Summary

A still tree looks like a model; a tree that moves looks alive. Branches sway at their own natural frequencies, thin twigs and leaves flutter faster, gusts roll across a meadow as a visible wave, and a strong wind bends a sapling far more than an old trunk. This plan makes plants **move in the wind** with real mechanics: each branch is a tapered cantilever with a natural frequency from beam theory, driven by aerodynamic drag `½ρC_dAv²` from the weather engine's wind and gusts, coupled parent-to-child so a trunk's sway carries its branches; grass is a field of instanced bending blades driven by a travelling gust field. It runs cheaply as a **modal** model (a few oscillators per branch), the same idea `simbiguity-audio` uses for ringing objects.

## Key Decisions

- **Modal branch dynamics** (Stam 1997, *Stochastic dynamics: simulating the effects of turbulence on flexible structures*; Habel et al. 2009): each branch segment is a damped oscillator at its first bending mode, `f = (1.875² / 2π) · √(EI / (ρA L⁴))` for a cantilever, with E and ρ from the wood's catalog entry and the radius from the plant engine. Cheap enough for thousands of branches, and stable at any frame rate when stepped exactly (analytic damped-oscillator update).
- **Hierarchical coupling**: a branch's base moves with its parent's tip, giving the characteristic whip of a tree in a gust.
- **Wind field from weather**: mean wind and gusts from `WeatherSim` plus a scrolling turbulence field (seeded) so gusts travel across a field at the wind speed — the "waves in the wheat" effect.
- **Grass on the GPU, physics in Rust**: Rust computes the per-tile bend state (a 2D grid of oscillators); the vertex shader only bends each blade by its tile's value, keeping logic out of JS.
- **Lives in `simbiguity-plants`**: sway is how a plant responds to load, so it belongs with the plant model; it takes wind as plain numbers.

## Implementation

### 1. Branch modes

**New file**: `crates/simbiguity-plants/src/sway.rs`

`BranchModes::from_plant(plant, wood)`, `step(dt, wind_at)`, exact damped-oscillator update, drag with leaf area.

### 2. Grass field

**New file**: `crates/simbiguity-plants/src/grass.rs`

`GrassField` (tile grid of oscillators), `step(dt, wind_field)`, blade instance placement by seeded jitter.

### 3. Rendering

**New file**: `site/js/shaders/grass.vert`

Bends blades by the per-tile values Rust uploads as a texture; branch sway applied to the tree's instance transforms in the bridge.

### 4. Demo

**New file**: `site/demos/garden/index.html` (created by the plants plan)

Wind-speed slider and "storm" button; a meadow with gusts rolling across.

## Reused existing code

- `WeatherSim` from `crates/simbiguity-weather/src/evolve.rs` (wind speed, direction and gusts)
- `Elastic` (`youngs_modulus`) and density from `crates/simbiguity-materials/src/lib.rs` (oak, pine)
- the modal-oscillator idea from `crates/simbiguity-audio/src/modal.rs` (re-implemented in the plants crate; engines may not share code)
- the plant branch list from the plants plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cantilever_first_mode_frequency` | 5.79 Hz | ±1% | required | oak rod L = 2 m, r = 2 cm, E = 12 GPa, ρ = 700 kg/m³ |
| `exact_oscillator_update_conserves_energy_undamped` | 0 | ≤ 1e-12 | required | relative, 10 000 steps |
| `static_deflection_matches_drag_load` | 0 | ≤ 2% | required | steady wind, Euler–Bernoulli |
| `gust_travels_at_wind_speed` | 5.0 m/s | ±5% | required | grass field, 5 m/s wind |
| `sway_deterministic` | 0 | 0 | required | native vs WASM |

## Scenarios to Demonstrate

- A birch swaying gently in a breeze, twigs fluttering
- A storm: sapling bent far over, old oak barely moving
- A meadow with gusts rolling across as a wave
- Still air: everything at rest