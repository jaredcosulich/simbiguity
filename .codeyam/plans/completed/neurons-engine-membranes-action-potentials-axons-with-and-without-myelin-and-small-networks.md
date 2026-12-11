---
title: "Neurons engine: membranes, action potentials, axons with and without myelin, and small networks"
mode: ui
createdAt: "2026-12-10T13:23:37Z"
source: manual
---

## Summary

A new engine, `simbiguity-neurons`, simulates excitable cells: how a membrane charges, fires an action potential, recovers, and sends the spike down an axon. It covers the leaky integrate-and-fire neuron, the Hodgkin–Huxley squid axon (1952) with its temperature dependence, the cable equation for passive dendrites, conducting axons with and without myelin, and synapses joining neurons into small networks. This is the source of every signal the brain instruments record: the Universal Brain Model reads EEG, MEG and intracranial recordings that are sums of exactly these currents. In the House of Ambiguity it drives "The frog on the iron railing" (Galvani) and "How fast is a thought?" (Helmholtz's 1850 nerve-speed measurement), both in "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`. On its own it is a full lesson in electrophysiology, from an RC membrane to saltatory conduction.

## Key Decisions

- **One engine for excitable membranes.** Neurons are their own model, not a circuit: voltage-gated conductances with gating variables are beyond the circuit solver's components. The passive membrane is still taught as an RC circuit in the docs, citing the circuits engine's RC demo.
- **Three levels of detail, one API.** `Lif` (leaky integrate-and-fire), `HodgkinHuxley` (the four-variable 1952 model, modern sign convention, rest ≈ −65 mV) and `Compartmental` (a chain of HH or passive compartments joined by axial resistance, for dendrites and axons). All implement `Simulation` from `simbiguity-core` with a fixed step.
- **Real units, stated:** millivolts, milliseconds, µA/cm², µm, Ω·cm, and the temperature in °C with the Q10 = 3 factor φ = 3^((T − 6.3)/10) applied to the gates.
- **Stable integration:** exponential-Euler (Rush–Larsen) for gates and backward Euler for the cable's diffusion term, solved with a tridiagonal (Thomas) solve; documented step limits.
- **Myelin** as passive internodes between active nodes of Ranvier, so saltatory conduction emerges rather than being prescribed.
- **Synapses and small networks:** alpha-function conductance synapses with reversal potentials (excitatory and inhibitory), delays, and a deterministic network stepper. Seeded noise currents only through `simbiguity-core::Rng`.
- **Outputs for other engines:** membrane and axial currents per compartment, so a game can hand them to `simbiguity-bioelectric` as current dipoles. No direct dependency.
- **Errors:** `NeuronError` for non-positive capacitance, diameters or steps, and unstable step sizes.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-neurons/src/lib.rs`
**New file**: `crates/simbiguity-neurons/src/lif.rs`
**New file**: `crates/simbiguity-neurons/src/hh.rs` — rate functions, gates, temperature factor
**New file**: `crates/simbiguity-neurons/src/cable.rs` — length constant, compartment chain, tridiagonal solve
**New file**: `crates/simbiguity-neurons/src/axon.rs` — stimulation, myelin, conduction-velocity measurement
**New file**: `crates/simbiguity-neurons/src/synapse.rs`
**New file**: `crates/simbiguity-neurons/src/network.rs`
**New file**: `crates/simbiguity-neurons/src/error.rs`
**New file**: `crates/simbiguity-neurons/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Workspace member, `neurons` umbrella feature, `Layer::Engine`, layer-table row, `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-neurons-wasm/src/lib.rs`
**New file**: `site/demos/neurons/index.html` (with `demo.js`, `state.js` and tests)

The page has three panels. A membrane: inject current and see the voltage, the spike, the refractory period, and the firing rate against current. An axon: stimulate at either end, toggle myelin and temperature, and time the spike between two electrodes as Helmholtz did. A tiny network: two neurons inhibiting each other alternate, a half-centre oscillator.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: single-compartment or cylindrical compartments; HH squid-axon channels, not mammalian; no ion concentration changes; synapses are deterministic. References: Hodgkin & Huxley 1952 (https://doi.org/10.1113/jphysiol.1952.sp004764), Dayan & Abbott, *Theoretical Neuroscience*, ch. 5–6, "Cable theory" (https://en.wikipedia.org/wiki/Cable_theory), Hursh 1939 on myelinated velocity.

## Reused existing code

- `Simulation`, the fixed clock and `Rng` from `crates/simbiguity-core/src/simulation.rs`, `crates/simbiguity-core/src/clock.rs`, `crates/simbiguity-core/src/rng.rs`
- `exp` from `crates/simbiguity-math/src/float.rs`
- The RC teaching link: `site/demos/rc-charging/` (cited in docs, no code dependency)
- Crate and demo layout of `crates/simbiguity-flocks/src/lib.rs` and `site/demos/flocks/demo.js`
- Nothing equivalent exists: no membrane, Hodgkin–Huxley, cable or spiking code in `crates/` (searched for neuron, membrane, hodgkin, spike, axon).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lif_rheobase` | 1.5 nA | ±1e-9 | required | V_rest −70 mV, V_th −55 mV, R 10 MΩ |
| `lif_rate_at_two_nanoamps` | 72.13 Hz | ±0.5% | required | τ 10 ms, no refractory: T = τ·ln(RI/(RI − ΔV)) = 13.86 ms |
| `hh_rests_near_minus_65` | −65.0 mV | ±0.5 | required | standard 1952 parameters, 6.3 °C |
| `hh_spike_overshoots` | ≥ 30 mV | — | required | peak of a suprathreshold pulse |
| `temperature_factor_at_16_3_c` | 3.0 | ±1e-12 | required | Q10 = 3 |
| `passive_cable_length_constant` | 0.707 mm | ±1% | required | d 1 µm, R_m 20 000 Ω·cm², R_i 100 Ω·cm: steady voltage falls to 1/e |
| `squid_axon_conduction_velocity` | 18.8 m/s | ±15% | target | HH's computed value, 476 µm axon at 18.5 °C |
| `myelin_speeds_conduction` | ≥ 5 | — | target | ratio of myelinated to bare velocity at the same diameter |
| `second_spike_fails_when_refractory` | 0 | exact | target | second pulse 2 ms after the first gives no spike |
| `same_inputs_same_spikes` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- A membrane at rest, a subthreshold pulse that dies away, and a suprathreshold pulse that fires
- The firing-rate curve: nothing below 1.5 nA, then rising rate
- Helmholtz's experiment: stimulate near and far, subtract the latencies, get the speed
- A cold axon conducting slowly, warmed and speeding up
- A myelinated axon with the spike jumping node to node