---
title: "Animal coat patterns: Turing reaction-diffusion stripes and spots, and why tails are striped"
mode: ui
createdAt: "2026-12-14T13:59:09Z"
source: manual
---

## Summary

Alan Turing (1952) showed that two chemicals reacting and diffusing at different
rates can form spots and stripes out of uniform noise. James Murray (1981) used the
idea to explain why a leopard has spots on its body but rings on its tail, and why
an animal can have a spotted body and a striped tail but never the reverse. This plan
adds a new engine, **`simbiguity-morphogenesis`**: reaction–diffusion
(Gray–Scott, Schnakenberg, Gierer–Meinhardt) on flat grids, cylinders (tails, legs)
and growing domains, plus the linear-stability analysis that predicts the pattern's
wavelength before you run it. The output is a concentration grid a caller maps to
fur colour, shell banding or fish markings.

## Key Decisions

- **Engine, not texture**: patterns grow over time and respond to domain growth, so
  they are stepped simulations; `simbiguity-texture` or a game maps the grid to colour.
- **Dispersion relation in-crate** so a learner sees the predicted unstable band and
  fastest-growing wavelength, and tests check the simulation against it.
- **Shapes**: periodic plane, cylinder (wrap in one direction), and a tapering
  cylinder for a tail, with optional uniform domain growth.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-morphogenesis/src/lib.rs`

Modules `models.rs` (`GrayScott`, `Schnakenberg`, `GiererMeinhardt`), `domain.rs`
(plane, cylinder, tapered cylinder, growth), `stability.rs` (`dispersion`,
`fastest_wavelength`, `turing_unstable`), `error.rs`. `Pattern::step(dt)`,
`concentration_at(u, v)`, `presets` (leopard, zebra, cheetah, giraffe, pufferfish).

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-morphogenesis` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `morphogenesis` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-morphogenesis/capabilities.toml` (new);
`api/simbiguity-morphogenesis.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-morphogenesis-wasm/src/lib.rs`

**New file**: `site/demos/patterns/index.html`

Patterns growing live on a flat panel and on an animal silhouette whose tail is a
cylinder; parameter map of Gray–Scott (spots, stripes, mazes, mitosis); the dispersion
curve beside the simulation.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `fft2d` from `crates/simbiguity-math/src/fft.rs` (measuring the dominant wavelength)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `uniform_state_stays_uniform_without_noise` | 0 | 0 | required | exact steady state |
| `pattern_wavelength_matches_linear_theory` | 1.0 | ±10% | target | FFT-measured ÷ linear-theory wavelength, Schnakenberg |
| `stable_parameters_decay_to_uniform` | ≤ 1e-6 | — | required | outside the Turing band |
| `narrow_tail_makes_stripes_body_makes_spots` | 1 | — | target | anisotropy of pattern on each domain |
| `patterns_deterministic` | 0 | 0 | required | same seed → identical pattern |
| `pattern_256x256_step` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- Noise resolving into leopard spots
- The same model on a thin tail making rings
- Gray–Scott mitosis: spots that divide
- Changing diffusion ratio: pattern vanishing as the band closes