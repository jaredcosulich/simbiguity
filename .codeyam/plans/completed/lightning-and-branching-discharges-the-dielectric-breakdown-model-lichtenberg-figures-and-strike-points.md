---
title: "Lightning and branching discharges: the dielectric breakdown model, Lichtenberg figures and strike points"
mode: ui
createdAt: "2026-12-14T13:58:47Z"
source: manual
---

## Summary

Lightning, the fern-like Lichtenberg figures burned into wood, and diffusion-limited
crystal growth all share one model. The pattern grows where the electric field (or
the concentration gradient) is strongest, and that field obeys Laplace's equation
(Niemeyer, Pietronero & Wiesmann 1984). This plan adds a new engine,
**`simbiguity-lightning`**: the **dielectric breakdown model** on 2D and 3D grids, with
the exponent η setting how branched the discharge is (η = 1 gives DLA-like fractals of
dimension about 1.7). It also covers strike-point selection over terrain and
buildings (taller objects attract strikes; the rolling-sphere method from lightning
protection codes) and thunder timing. A game gets a branching bolt to render, where
it hit, and when the thunder arrives.

## Key Decisions

- **Laplace solve per growth step** with red-black SOR (or multigrid) written in-crate;
  growth probability ∝ |E|^η; seeded.
- **Strike points**: the leader starts from cloud height and grows downward; grounded
  tall objects carry ground potential so they attract it. The rolling-sphere test
  (45 m radius) is exposed for teaching protection zones.
- **Outputs**: branch segments with a current weight per segment (for glow and width),
  the strike point, and thunder delay at a listener (`distance / 343 m/s`) for
  `simbiguity-audio` through the caller.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-lightning/src/lib.rs`

Modules `laplace.rs`, `dbm.rs` (`Discharge::new(grid, eta, seed)`, `grow_until_contact`),
`fractal.rs` (box-counting dimension), `strike.rs` (`strike_point`, `rolling_sphere_protected`),
`thunder.rs`, `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-lightning` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `lightning` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-lightning/capabilities.toml` (new);
`api/simbiguity-lightning.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-lightning-wasm/src/lib.rs`

**New file**: `site/demos/lightning/index.html`

A storm over a village: bolts strike the church spire more than the fields; a
rolling sphere showing protected zones; an η slider from bushy to stringy; a
Lichtenberg figure on a wooden board.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `laplace_solver_residual` | 0 | ≤ 1e-8 | required | max residual after solve |
| `dbm_eta_one_fractal_dimension` | 1.75 | ±0.08 | target | 2D, box counting |
| `eta_zero_is_compact` | 1.95 | ±0.05 | target | 2D Eden-like cluster |
| `tall_mast_attracts_strikes` | > 0.5 | — | target | share of 100 seeded strikes hitting the mast |
| `thunder_delay_at_1029_m` | 3.0 s | ±1e-9 | required | 343 m/s |
| `lightning_deterministic` | 0 | 0 | required | same seed → identical bolt |
| `bolt_128x256_grow` | ≤ 16 ms | — | advisory | one complete bolt |

## Scenarios to Demonstrate

- A night storm with bolts and delayed thunder
- A lightning rod protecting a house (rolling sphere)
- η swept from compact to stringy
- A Lichtenberg figure spreading across a plank