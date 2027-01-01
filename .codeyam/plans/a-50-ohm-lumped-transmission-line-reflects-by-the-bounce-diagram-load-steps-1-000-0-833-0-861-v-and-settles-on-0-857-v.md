---
title: "A 50-ohm lumped transmission line reflects by the bounce diagram: load steps 1.000, 0.833, 0.861 V and settles on 0.857 V"
mode: backend
createdAt: "2027-01-01T00:32:53Z"
source: manual
---

## Summary

The circuits engine (`crates/simbiguity-circuits`) simulates capacitors and inductors with SPICE-style companion models (`Integrator::BackwardEuler` / `Integrator::Trapezoidal`, `crates/simbiguity-circuits/src/component.rs`). Its only transmission-line check, `lc_chain_200_section_delay` in `crates/simbiguity-circuits/tests/large.rs`, checks that a step reaches section k at k·√(LC) *within 10%*, on an unterminated line. Nothing checks what a line is actually for: its characteristic impedance Z₀ = √(L/C) and the reflections a mismatched load and source send back and forth.

For a lossless line of one-way delay T, driven by a step V_s through a source resistance R_s into a load R_L, the voltages are exact staircases (Pozar, *Microwave Engineering*, 4th ed., §2.3; Ulaby, *Fundamentals of Applied Electromagnetics*, §2-12, the bounce diagram):

```text
Γ_L = (R_L − Z₀)/(R_L + Z₀),   Γ_S = (R_S − Z₀)/(R_S + Z₀),   V₁ = V_s · Z₀/(R_S + Z₀)
V_load(T<t<3T)  = V₁(1 + Γ_L)
V_load(3T<t<5T) = V₁(1 + Γ_L)(1 + Γ_L Γ_S)
...   → V_s · R_L/(R_S + R_L) as t → ∞
```

This plan builds a 200-section LC ladder with L = 250 nH and C = 100 pF per section, so Z₀ = 50 Ω, √(LC) = 5 ns and T = 1 µs. Driven by 1 V through R_S = 25 Ω into R_L = 150 Ω (Γ_S = −1/3, Γ_L = +1/2, V₁ = 0.6667 V), the load steps **0 → 1.0000 V → 0.8333 V → 0.8611 V → 0.8571 V (final)** and the source end steps **0.6667 V → 0.8889 V → 0.8519 V**.

## Investigation

- **The line is already buildable.** `Circuit::{node, set_ground, add_battery, add_inductor, add_capacitor}` plus `CircuitSim::new(c).with_integrator(Integrator::Trapezoidal)` and `sol.node_voltage(node)` are exactly what `lc_chain_200_section_delay` uses. A resistor component exists for R_S and R_L. `SolverKind::Sparse` handles 400+ nodes (`large_circuits_sparse_solver`).
- **Initial state.** The existing delay test observes a travelling front, so the simulation starts from uncharged reactive elements. The implementation confirms this first. If `CircuitSim::new` ever seeds a DC operating point, the step is applied by a switch closing at t = 0 instead. The switch component already exists (`switches-and-bulb-brightness` capability).
- **A lumped ladder rings.** A ladder is a low-pass filter with cutoff ω_c = 2/√(LC). A step therefore arrives with Gibbs ringing that trapezoidal integration does not damp. Plateau values are read as the mean over the middle half of each plateau (for example, the load over 1.5T to 2.5T), where the ringing averages out. The 50% crossing time of the arriving edge is read the same way as the existing test.
- **Time step.** dt = 0.5 ns (a tenth of a section delay) keeps trapezoidal phase error per section far below the tolerances. The implementation reports the sensitivity to dt = 0.25 ns.

## Key Decisions

- **The references are exact bounce-diagram values, computed in the test.** A helper `bounce_plateaus(v_s, r_s, r_l, z0, n)` returns the first n plateau voltages at each end. It is a pure function with its own unit tests: a matched load gives one step, an open load doubles, and a shorted load gives zero.
- **Plateau rows are `required`.** The steady level between reflections follows only from Kirchhoff's laws plus L and C. A lumped line that misses Γ by more than 1% has the wrong impedance, which is a wrong physics answer. The arrival-time and ringing rows are `target`.
- **The existing 10% test stays as it is.** The new tests tighten arrival time to 2% on a terminated line. They do not edit it.
- **Headless first, demo second.** The ladder is a test fixture. The circuit-lab demo gets a "long cable" experiment only after the tests pass.

## Implementation

### 1. Bounce-diagram reference

**File**: `crates/simbiguity-circuits/tests/transmission_line.rs` (new)

`bounce_plateaus` and `ladder_line(n, l, c, r_s, r_l) -> (Circuit, NodeId /*source end*/, NodeId /*load end*/)`, with unit tests for the reference.

### 2. Acceptance tests

**File**: `crates/simbiguity-circuits/tests/transmission_line.rs` (new)

These are the tests in Acceptance Values, all on the 200-section, 50 Ω, T = 1 µs ladder with trapezoidal integration.

### 3. Circuit-lab experiment

**Files**: `site/demos/circuit-lab/experiments.js`, `site/demos/circuit-lab/scope.js`, `site/demos/circuit-lab/experiments.test.js`

Add a "Long cable" experiment: a source, a 200-section ladder and a selectable load (matched, 150 Ω, open, short). The two-channel scope shows the source and load ends on a 10 µs sweep. Add `it()` cases pinning that the experiment is listed and that its scope reads the two ends of the line.

## Reused existing code

- `Circuit`, `CircuitSim`, `Integrator::Trapezoidal`, `SolverKind::Sparse`, `Solution::node_voltage` (`crates/simbiguity-circuits/src/`)
- The ladder construction in `lc_chain_200_section_delay` (`crates/simbiguity-circuits/tests/large.rs`)
- The circuit-lab scope and experiment registry (`site/demos/circuit-lab/scope.js`, `site/demos/circuit-lab/experiments.js`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `matched_line_has_no_reflection` | 0.5000 | ±0.5% | required | R_S = R_L = 50 Ω: load plateau 1.5T to 4T, V |
| `open_line_doubles_the_incident_step` | 1.0000 | ±1% | required | R_S = 50 Ω, R_L = ∞: load plateau after T, V |
| `mismatched_line_load_first_plateau` | 1.0000 | ±1% | required | R_S = 25, R_L = 150 Ω: V₁(1+Γ_L), 1.5T to 2.5T |
| `mismatched_line_load_second_plateau` | 0.8333 | ±1% | required | 3.5T to 4.5T |
| `mismatched_line_load_third_plateau` | 0.8611 | ±1% | target | 5.5T to 6.5T |
| `mismatched_line_source_end_plateaus` | 0.6667, 0.8889, 0.8519 | ±1% | required | 0.5T to 1.5T, 2.5T to 3.5T, 4.5T to 5.5T |
| `mismatched_line_settles_to_divider` | 0.85714 | ±0.2% | required | 150/175 after 40T |
| `terminated_line_edge_arrives_at_one_way_delay` | 1.000 | ±2% | target | µs; 50% crossing at the load, matched case |

## Scenarios to Demonstrate

- The circuit-lab Long cable with a matched 50 Ω load: one clean step, no echo
- The same cable left open: the far end jumps to twice the launched voltage
- The 25 Ω source and 150 Ω load: the staircase 1.00 → 0.83 → 0.86 V settling on 0.857 V, matching the bounce diagram drawn beside the scope