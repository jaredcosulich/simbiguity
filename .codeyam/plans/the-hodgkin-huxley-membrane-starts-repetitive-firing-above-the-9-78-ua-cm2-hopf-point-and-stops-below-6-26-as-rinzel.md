---
title: "The Hodgkin-Huxley membrane starts repetitive firing above the 9.78 uA/cm2 Hopf point and stops below 6.26, as Rinzel showed"
mode: backend
createdAt: "2026-12-30T21:03:13Z"
source: manual
---

## Summary

The neurons demo's single-compartment Hodgkin–Huxley membrane (`HodgkinHuxley` in `crates/simbiguity-neurons/src/hh.rs`) is checked for its spike shape, rest potential, refractoriness and axon conduction speed, but nothing checks its best-known steady-current result: the squid membrane at 6.3 °C stays at rest under steady currents up to the subcritical Hopf point, **I ≈ 9.78 µA/cm²**, and once it is firing it keeps firing as the current drops, down to the saddle-node of periodic orbits at **I ≈ 6.26 µA/cm²** (Rinzel 1978, *On repetitive activity in nerve*, Fed. Proc. 37:2793; Rinzel & Miller 1980, Math. Biosci. 49:27). Between the two, rest and repetitive firing coexist (bistability). This plan pins those two currents and that hysteresis with quasi-static current ramps, so the demo's "inject a steady current" control reproduces the textbook onset of repetitive firing.

## Key Decisions

- **Quasi-static ramps, not current steps.** A sudden step kicks the membrane off rest and can land on the limit cycle anywhere in the bistable band, so it cannot locate the Hopf point. A slow ramp up from 0 keeps the membrane on its equilibrium branch (HH accommodates to slow ramps), and a slow ramp down from a firing state stays on the periodic branch. Ramp rate is to be confirmed empirically at execution (start at 0.005 µA/cm² per ms and halve it until the measured currents move by less than 0.05 µA/cm²).
- **The published values are for the standard 1952 parameters at 6.3 °C**, which are `HhParams::squid_1952()`'s defaults. The crate's −65 mV rest convention is a pure voltage shift of the 1952 sign convention, so the currents are unchanged.
- **The Hopf point is checked as a bracket** (rest holds at 9.5, fails at 10.1) rather than a fitted number: on a slow up-ramp the subcritical Hopf shows a slow-passage delay, so a single "first spike" current overestimates it.
- **Physics is fixed if a row misses; the expected values are not.** If the cessation current misses 6.26, look first at the time step (`max_stable_dt_ms`) and the Rush–Larsen gate update before touching tolerances.

## Implementation

### 1. Ramp protocol helper and the bifurcation tests

**New file**: `crates/simbiguity-neurons/tests/hh_bifurcation.rs`

A small helper drives a `HodgkinHuxley` through `HhInput::SetCurrent` on a linear ramp at a fixed `dt_ms` (≤ `HhParams::max_stable_dt_ms()`), then holds, and returns the spike times from `HhState::spike_count` / `last_spike_ms`. Tests:

- `hh_rest_survives_slow_ramp_to_9_5`: ramp 0 → 9.5 µA/cm², hold 500 ms, zero spikes during the hold.
- `hh_fires_repetitively_above_hopf_at_10_1`: ramp 0 → 10.1, hold 500 ms, firing sustained (≥ 20 spikes in the hold, last inter-spike interval within 2% of the previous).
- `hh_bistable_at_8_0`: two membranes at 8.0 µA/cm² for 500 ms, one reached by up-ramp (silent), one by down-ramp from 12 (firing).
- `hh_repetitive_firing_stops_near_6_26`: ramp 12 → 4 µA/cm²; the current at the last spike is the cessation current.
- `hh_onset_frequency_at_cessation`: the firing rate just above cessation (mean of the last five inter-spike intervals before firing stops).

### 2. Model card note

**File**: `crates/simbiguity-neurons/src/hh.rs`

Add one sentence to the module docs naming the two currents and the tests that pin them, so the model card shows the result.

## Reused existing code

- `HodgkinHuxley`, `HhParams`, `HhInput`, `HhState` from `crates/simbiguity-neurons/src/hh.rs`
- `HhParams::max_stable_dt_ms` from `crates/simbiguity-neurons/src/hh.rs` for the step size
- Spike-counting pattern from the existing `hh_spike_overshoots` test in `crates/simbiguity-neurons/src/hh.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hh_rest_survives_slow_ramp_to_9_5` | 0 | 0 | required | spikes during the hold, below the 9.78 µA/cm² Hopf point |
| `hh_fires_repetitively_above_hopf_at_10_1` | ≥ 20 | — | required | spikes in a 500 ms hold above the Hopf point |
| `hh_bistable_at_8_0` | 0 | 0 | required | spikes on the up-ramp membrane; the down-ramp twin must fire ≥ 20 |
| `hh_repetitive_firing_stops_near_6_26` | 6.26 | ±0.25 | required | µA/cm², Rinzel 1978 saddle-node of periodic orbits |
| `hh_onset_frequency_at_cessation` | ≥ 40 | — | target | Hz; HH is a Hodgkin class-II neuron, so firing starts at a non-zero rate (≈ 50–70 Hz at 6.3 °C) |

## Scenarios to Demonstrate

- Neurons demo, steady current 9.5 µA/cm² reached slowly: the membrane trace sits flat at rest.
- Same demo at 10.1 µA/cm²: a regular spike train.
- 8.0 µA/cm² reached from above: still firing (the bistable band), with the readout naming both thresholds.