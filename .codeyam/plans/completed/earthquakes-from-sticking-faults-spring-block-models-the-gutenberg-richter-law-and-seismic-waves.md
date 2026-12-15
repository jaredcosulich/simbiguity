---
title: "Earthquakes from sticking faults: spring-block models, the Gutenberg-Richter law and seismic waves"
mode: ui
createdAt: "2026-12-14T13:59:10Z"
source: manual
---

## Summary

Faults stick, load up slowly and slip suddenly. A chain of blocks joined by springs
and dragged over a rough surface (Burridge–Knopoff 1967), or its cellular version
(Olami–Feder–Christensen 1992), reproduces the most famous law in seismology: for
every magnitude-6 quake there are about ten magnitude-5s (Gutenberg–Richter, b ≈ 1).
This plan adds a new engine, **`simbiguity-quakes`**. It covers stick-slip on a single
block, OFC and Burridge–Knopoff fault models, moment magnitude, and P- and S-wave
arrivals with simple attenuation, so a lesson can locate an epicentre from S−P times
and a game can shake the ground at the right moment.

## Key Decisions

- **Three levels**: a single spring-block (exact stick-slip period), OFC (fast, shows
  the power law), Burridge–Knopoff with velocity-weakening friction.
- **Seismic waves are analytic**, not a wave solver: arrival times from distance and
  P/S speeds, peak ground velocity from magnitude and distance with a cited attenuation
  relation. That gives a shake amplitude a game can apply to a camera.
- **Event catalogue output** (time, place, magnitude), with Aki's maximum-likelihood
  b-value estimator.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-quakes/src/lib.rs`

Modules `block.rs`, `ofc.rs`, `burridge_knopoff.rs`, `magnitude.rs`
(`moment_magnitude`, `aki_b_value`), `waves.rs` (`arrival_times`, `epicentre_from_sp`,
`peak_ground_velocity`), `error.rs`. `Fault::step(dt)`, `events()`, `shaking_at(pos, t)`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-quakes` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `quakes` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-quakes/capabilities.toml` (new);
`api/simbiguity-quakes.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-quakes-wasm/src/lib.rs`

**New file**: `site/demos/quakes/index.html`

A spring-block chain you drag; an OFC fault filling a magnitude histogram that
straightens into a line on log axes; three seismographs from which you triangulate an
epicentre.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moment_magnitude_of_1e18` | 5.933 | ±1e-3 | required | (2/3)(log₁₀M₀ − 9.1) |
| `s_minus_p_time_at_100_km` | 11.905 s | ±1e-3 | required | Vp = 6, Vs = 3.5 km/s |
| `single_block_stick_slip_period` | 1.0 | ±1e-6 | required | simulated ÷ 2(Fs−Fd)/(k·v) |
| `ofc_conservative_stress_conserved` | 0 | ≤ 1e-12 | required | α = 0.25, periodic |
| `aki_b_value_of_gr_sample` | 1.0 | ±0.05 | target | 10 000 seeded G–R magnitudes |
| `ofc_shows_power_law` | 1 | — | target | log–log histogram linear over 2 decades |

## Scenarios to Demonstrate

- One block: steady creep, then a slip, again and again
- A fault over centuries building a Gutenberg–Richter line
- Locating an epicentre from three seismograms
- Ground shaking that arrives later and weaker farther away