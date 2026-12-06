---
title: "Batteries that run down: capacity, state of charge and discharge curves"
mode: backend
createdAt: "2026-12-06T13:20:54Z"
source: manual
---

## Summary

Simbiguity's batteries never run down. `Component::Battery` has an EMF and an internal resistance, so it already sags under load, but it can deliver current forever at the same voltage. Real batteries hold a fixed charge: as they drain, their open-circuit voltage falls along a discharge curve and their internal resistance rises, which is why a torch dims and finally goes out. This plan adds battery capacity and state of charge to the circuits engine, so circuits that run for minutes or hours behave the way real ones do, and learners can see "amp-hours" as charge that actually runs out.

## Key Decisions

- **Opt-in, so nothing existing moves.** A battery with no capacity behaves exactly as today. Only batteries given a capacity in amp-hours track state of charge, so existing tests, puzzles and golden hashes are unchanged.
- **Coulomb counting for state of charge.** State of charge falls by `I·dt / (3600·capacity_ah)` each step, using the solved battery current. That is exact for the charge drawn and easy to check by hand.
- **Chemistry as a small table, not a fitted formula.** Open-circuit voltage and internal resistance come from piecewise-linear curves over state of charge (alkaline AA, NiMH AA, 9 V alkaline, lead-acid 12 V), each with a cited data-sheet source. Tables are easy to read, test and extend.
- **A drained battery says so.** At 0% the battery stops sourcing current and reports a `drained` diagnostic, the same way a blown bulb reports itself, so a puzzle can ask "why did the light go out?".
- **Recharging is in scope.** Current flowing into a rechargeable chemistry raises state of charge, capped at 100%. Alkaline cells refuse charge and report it.

## Implementation

### 1. Capacity and state of charge on the battery

**File**: `crates/simbiguity-circuits/src/component.rs`

Extend `Component::Battery` with an optional chemistry and capacity (or add a `Component::Cell` variant if that keeps existing match arms simpler; decide at build time). Document what an amp-hour is.

### 2. Discharge over simulated time

**File**: `crates/simbiguity-circuits/src/sim.rs`

`CircuitSim` currently only time-steps when a capacitor, inductor or signal source is present. Make a battery with capacity count as time-dependent too. After each step, update state of charge from the solved current, then refresh the battery's EMF and internal resistance from its chemistry table for the next step. Include state of charge in snapshots so undo and replay stay bit-identical.

### 3. Chemistry tables

**New file**: `crates/simbiguity-circuits/src/chemistry.rs`

The discharge tables, with their sources and a short note on why voltage falls and resistance rises as a cell drains.

### 4. Diagnostics

**File**: `crates/simbiguity-circuits/src/diagnostics.rs`

Add a drained-battery issue, plus a rejected-charge issue for primary (non-rechargeable) cells.

### 5. Capability and demo

**File**: `crates/simbiguity-circuits/capabilities.toml`

Add a "Batteries that run down" capability proved by the new tests. Add a torch-dimming moment to an existing circuits demo with a time-acceleration control (hours of discharge in seconds).

## Reused existing code

- The Norton stamp for a battery with internal resistance, in `crates/simbiguity-circuits/src/component.rs`
- `CircuitSim` transient stepping in `crates/simbiguity-circuits/src/sim.rs`
- `Seconds` and `Snapshot` from `simbiguity-core`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `battery_without_capacity_is_unchanged` | 0 | ±1e-12 | required | existing battery results do not move |
| `two_amp_hour_cell_at_half_amp_for_an_hour_is_three_quarters_full` | 0.75 | ±1e-9 | required | 0.5 A × 1 h / 2 Ah = 25% used |
| `two_amp_hour_cell_at_half_amp_lasts_four_hours` | 14400 s | ±1 step | required | 2 Ah / 0.5 A, using a constant-current load |
| `drained_battery_sources_no_current` | 0 A | ±1e-12 | required | and reports the drained diagnostic |
| `discharge_snapshot_restore_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Tests

Checks with no single number to pin, alongside the Acceptance Values above:

- `alkaline_open_circuit_voltage_follows_its_curve`: interpolating the cited alkaline AA table at 50% charge gives the table's value exactly.
- `torch_dims_as_its_battery_drains`: a bulb on a draining cell delivers less power at every step than the step before.
- `nimh_cell_recharges_and_alkaline_refuses`: current into a NiMH cell raises its state of charge (capped at 100%); an alkaline cell refuses charge and reports it.

## Scenarios to Demonstrate

- A torch whose bulb visibly dims over a simulated evening, then goes out
- Two cells of different chemistry side by side under the same load
- A drained-battery puzzle: the light is out and the diagnostic says why
- Recharging a NiMH cell from a supply