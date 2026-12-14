---
title: "Fireflies that flash in unison: pulse-coupled oscillators and spatial synchrony"
mode: ui
createdAt: "2026-12-14T13:58:47Z"
source: manual
---

## Summary

In parts of Southeast Asia and the Smoky Mountains thousands of fireflies flash
together. Each firefly is an oscillator that nudges its timing forward when it sees a
neighbour flash. Mirollo & Strogatz (1990) proved such **pulse-coupled oscillators**
synchronise from almost any start. `simbiguity-rhythms` has smoothly coupled Kuramoto
networks (`PhaseNetwork` in `crates/simbiguity-rhythms/src/kuramoto.rs`) but not
pulse coupling or space. This plan adds a `fireflies` module: integrate-and-fire
oscillators that see only nearby flashes, plus Ermentrout's (1991) model of
*Pteroptyx malaccae* adapting its own frequency. A summer meadow then synchronises
over a minute, and waves of light sweep across it when the visibility range is short.

## Key Decisions

- **Mirollo–Strogatz** with a concave state function and pulse strength ε; visibility
  radius and line-of-sight occluders as inputs.
- **Frequency adaptation** (Ermentrout 1991) so a firefly can lock to a flashing torch.
- **Output is a flash intensity per firefly per step**, ready as emissive instances in
  a game; synchrony measured with the existing `OrderParameter`.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Fireflies module

**New file**: `crates/simbiguity-rhythms/src/fireflies.rs`

`Swarm::new(positions, params, seed)`, `step(dt)`, `flashes()`, `add_led(period)`,
`order()`. Export from `crates/simbiguity-rhythms/src/lib.rs`; capabilities, public API,
changelog.

### 2. Bridge and demo

**File**: `crates/simbiguity-rhythms-wasm/src/lib.rs`

**New file**: `site/demos/fireflies/index.html`

A night meadow (moonlight from the sky engine) with fireflies drifting into sync; a
visibility slider that turns global sync into travelling waves; a torch you flash to
lead them.

## Reused existing code

- `OrderParameter::from_phases` from `crates/simbiguity-rhythms/src/kuramoto.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Vec3` from `crates/simbiguity-math/src/vec.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `all_to_all_swarm_synchronises` | 1.0 | ≥ 0.99 | required | order parameter after 50 cycles, N = 50, ε = 0.05 |
| `uncoupled_swarm_stays_incoherent` | < 0.3 | — | required | ε = 0, random phases, N = 200 |
| `firefly_entrains_to_led` | 1 | — | target | locks within the Ermentrout range |
| `fireflies_deterministic` | 0 | 0 | required |  |
| `ten_thousand_fireflies_step` | ≤ 1 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- Dusk: random flickering becoming unison
- Short visibility: waves of light rolling across the field
- Leading the swarm with a torch