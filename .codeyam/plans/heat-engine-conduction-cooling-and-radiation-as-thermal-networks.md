---
title: "Heat engine: conduction, cooling and radiation as thermal networks"
mode: backend
createdAt: "2026-12-06T13:20:54Z"
dependsOn: ["shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
source: manual
---

## Summary

Simbiguity has no notion of heat. Nothing warms up, cools down or conducts, so a teacup is never hot, a fire never warms a room and a radiator does nothing. This plan adds a heat engine, `simbiguity-thermal`: objects and rooms as thermal masses connected by conduction, convection and radiation, stepped over time. It is exactly the electrical analogy learners already meet in the circuits engine (temperature as voltage, heat flow as current, thermal resistance and capacitance), so it doubles as a lesson in why the same maths describes both. Each law is checked against a hand-computed textbook answer.

## Key Decisions

- **Material properties come from the shared catalog.** Conductivity, specific heat and emissivity are read from `simbiguity-materials` rather than a table in this crate. `materials.rs` below becomes thin helpers (such as building a wall from a catalog id, area and thickness), with no numbers of its own.
- **Lumped thermal networks, not a 3D heat solver.** A house needs "this cup, this wall, this room's air" to warm and cool correctly, not temperature fields inside every object. A network of nodes (heat capacity) and links (thermal resistance) captures that, runs fast, and maps one-to-one onto RC circuits. A fine-grained grid for one object can come later if a puzzle needs it.
- **Three kinds of link.** Conduction (`kA/L`), convection (`hA`, Newton's law of cooling), and radiation (Stefan–Boltzmann, `εσA(T₁⁴ − T₂⁴)`, linearised each step). Plus heat sources (a fire, a bulb's wasted power) and fixed-temperature boundaries (outdoors).
- **Backward Euler with the shared linear solver.** Unconditionally stable for stiff networks (thin metal next to a thick wall), using `lu_solve` / `SparseLu` from `simbiguity-math`, the same solvers the circuits engine uses. Deterministic and bit-identical on replay.
- **A separate crate that never depends on circuits.** Coupling (a bulb's electrical power becoming heat, a filament's temperature feeding back into the tungsten plan's resistance) is done by the caller passing numbers between engines. This keeps the one-concern-per-crate rule.
- **Real material data with sources.** Conductivity, specific heat and emissivity for brick, plaster, oak, glass, copper, water and air, each cited.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-thermal/src/lib.rs`

`#![no_std]` + `alloc`, a `ThermalError` enum, and module docs on the thermal–electrical analogy.

### 2. Network and stepping

**New file**: `crates/simbiguity-thermal/src/network.rs`

Nodes with heat capacity and temperature, links of the three kinds, sources and boundaries, and a fixed-timestep `step` that assembles and solves the backward-Euler system. Implement `Simulation` from `simbiguity-core` so it snapshots and replays like the other engines.

### 3. Materials

**New file**: `crates/simbiguity-thermal/src/materials.rs`

The material table with sources, and helpers such as "a wall of this material, area and thickness".

### 4. Capabilities and a demo

**New file**: `crates/simbiguity-thermal/capabilities.toml`

A cooling-cup and room-heating demo with a time-acceleration control, plus a status-page entry for the new crate.

### 5. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-thermal` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `thermal` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

If the world builder (`simbiguity-world`) has landed, also add this engine's world adapter behind a feature, following the adapter guide in that crate's docs, so worlds built from material descriptions drive it automatically. If it hasn't landed, the world builder plan leaves the slot ready.

## Reused existing code

- `lu_solve` in `crates/simbiguity-math/src/linsolve.rs` and `SparseLu` in `crates/simbiguity-math/src/sparse.rs`
- The `Simulation` and `Snapshot` traits and `Seconds` from `simbiguity-core`
- The backward-Euler approach and its tests in the circuits engine (`crates/simbiguity-circuits/tests/analysis.rs`) as the model for the time-stepping tests

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `brick_wall_conducts_seven_hundred_twenty_watts` | 720 W | ±1e-9 | required | k = 0.72 W/m·K, A = 10 m², ΔT = 20 K, L = 0.2 m |
| `tea_cools_to_forty_two_degrees_after_one_time_constant` | 42.07 °C | ±0.05 | required | 80 °C cup, 20 °C room, τ = 600 s: 20 + 60/e |
| `cooling_converges_to_the_exact_exponential_as_dt_shrinks` | 2.0 | ±0.1 | required | error ratio when dt halves: backward Euler is first order |
| `blackbody_square_metre_at_1000_k_radiates` | 56 704 W | ±1 W | required | σ = 5.670374e-8 |
| `kilowatt_heater_warms_a_kilogram_of_water` | 14.33 K | ±0.01 | required | no losses: ΔT = Pt / (mc) = 1000 × 60 / 4186 |
| `two_layer_wall_conducts_like_resistors_in_series` | 629.4 W | ±0.1 | required | 0.2 m brick (k 0.72) + 0.02 m plaster (k 0.5), 10 m², ΔT 20 K |
| `energy_is_conserved_in_a_closed_network` | 0 | ±1e-9 J | required | |
| `thermal_snapshot_restore_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Scenarios to Demonstrate

- A cup of tea cooling on a table, with its temperature curve
- A cold room warming from a fire, and losing heat through a window versus a brick wall
- The same network drawn as a circuit, to show the analogy
- A lamp left on, its bulb's wasted power warming a lampshade