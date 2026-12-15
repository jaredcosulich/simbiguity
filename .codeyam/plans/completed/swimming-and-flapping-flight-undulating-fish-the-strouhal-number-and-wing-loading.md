---
title: "Swimming and flapping flight: undulating fish, the Strouhal number and wing loading"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
dependsOn: ["walking-and-running-animals-spring-mass-legs-central-pattern-generators-and-the-walk-trot-gallop-switch"]
---

## Summary

The walking plan gives animals legs; this plan adds fins and wings to the same
`simbiguity-locomotion` engine. Swimming animals from tadpoles to whales flap at a
**Strouhal number** St = fA/U between about 0.2 and 0.4 (Taylor, Nudds & Thomas 2003).
A fish's body bends in a travelling wave and pushes water back (Lighthill's
elongated-body theory). A bird must fly faster than its **minimum speed**, set by
wing loading, and its wingbeat frequency follows Pennycuick's scaling. The engine
outputs a midline curve for a fish and wing angles for a bird, plus forward speed and
energy cost. Flocks and schools can then use real speeds and flap rates.

## Key Decisions

- **Fish**: carangiform/anguilliform midline wave `y(x,t) = A(x)·sin(kx − ωt)` with
  thrust from Lighthill's formula and drag from a body coefficient; speed settles
  where they balance.
- **Birds**: quasi-steady blade-element flapping wing with lift `½ρV²SC_L`, minimum
  speed from `C_L,max`, and wingbeat frequency from Pennycuick (2008).
- **Presets with cited morphology** (trout, eel, tuna; pigeon, gull, hummingbird).
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Swimming

**New file**: `crates/simbiguity-locomotion/src/swim.rs`

`Swimmer::new(preset)`, `set_tail_beat(freq, amp)`, `step(dt)`, `midline()`, `speed()`,
`strouhal()`.

### 2. Flapping flight

**New file**: `crates/simbiguity-locomotion/src/fly.rs`

`Flyer::new(preset)`, `minimum_speed()`, `wingbeat_frequency()`, `step(dt, wind)`,
`wing_angles()`. Export both from `crates/simbiguity-locomotion/src/lib.rs`; capabilities,
public API, changelog.

### 3. Bridge and demo

Extend the locomotion bridge and the gaits demo page that the walking plan (this
plan's `dependsOn`) creates: new scenes with a trout and an eel side by side with
their St readouts, and a pigeon taking off, cruising and stalling below its minimum
speed. The swimmers and flyers reuse that plan's animal type and allometry tables.

## Reused existing code

- `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cruising_swimmer_strouhal_in_band` | 0.3 | ±0.1 | target | trout preset at cruise |
| `pigeon_minimum_flight_speed` | 8.44 m/s | ±0.01 | required | m = 0.4 kg, S = 0.06 m², C_L,max = 1.5 |
| `bigger_bird_flaps_slower` | < 1.0 | — | required | gull ÷ pigeon wingbeat frequency |
| `no_thrust_without_tail_beat` | 0 | ≤ 1e-12 | required | fish coasts to rest |
| `swim_fly_deterministic` | 0 | 0 | required | same seed → identical trajectories |

## Scenarios to Demonstrate

- A trout cruising vs sprinting, with St staying in band
- An eel's whole-body wave
- A pigeon taking off, cruising, and stalling when slowed too far
- A hummingbird hovering