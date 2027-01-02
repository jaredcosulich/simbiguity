---
title: "A battery switched into a 20 Ω / 10 mH / 10 µF loop rings the capacitor up to the exact 10·(1 + e^(−π/3)) = 13.5092 V at π/3 ms, in the transient circuit solver"
mode: backend
createdAt: "2027-01-02T06:08:22Z"
source: manual
---

## Summary

The transient circuit engine (`crates/simbiguity-circuits/src/sim.rs`, `crates/simbiguity-circuits/src/mna.rs`) is checked for first-order RC and RL charging, for undriven LC energy (`lc_ringing_trapezoidal_preserves_energy` in `crates/simbiguity-circuits/tests/analysis.rs`), and for steady AC amplitudes at resonance (`crates/simbiguity-circuits/tests/ac.rs`). Nothing checks a **damped second-order transient**: the ring-up of a series RLC circuit when a battery is connected. That is the circuit every "why do circuits overshoot?" lesson and the oscilloscope demo lean on. A resistor stamped into the wrong branch of the companion model, a wrong inductor history term, or a sign slip between the capacitor and inductor updates would all leave the RC, RL and LC tests green.

The step response has an exact answer. With α = R/(2L), ω₀ = 1/√(LC), ω_d = √(ω₀² − α²) and the capacitor uncharged at t = 0:

- capacitor voltage **v_C(t) = V·(1 − e^{−αt}(cos ω_dt + (α/ω_d) sin ω_dt))**
- first peak at **t_p = π/ω_d**, value **V·(1 + e^{−απ/ω_d})**
- current **i(t) = (V/(ω_dL))·e^{−αt}·sin ω_dt**, peaking at t = atan(ω_d/α)/ω_d

For V = 10 V, R = 20 Ω, L = 10 mH, C = 10 µF: α = 1000 s⁻¹, ω₀ = 3162.28 rad/s, ζ = 0.316228, and ω_d = **3000 rad/s** exactly. So:

- capacitor peak **13.5092 V** at **t_p = π/3 ms = 1.04720 ms** (a 35.09% overshoot, e^{−π/3})
- first undershoot **8.76855 V** at 2t_p = 2.09440 ms
- current peak **0.208537 A** at **0.416349 ms**

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped the exact trapezoidal (Crank–Nicolson) recurrence for this state-space system: at dt = 1 µs the sampled capacitor peak is 13.509204 V at 1.047 ms and the current peak 0.2085365 A; at dt = 10 µs the peak is 13.50968 V at 1.050 ms. So the discrete error at 1 µs is under 1e-5 V, far inside the tolerances below.
- **The API reaches it.** `Circuit::{node, add_battery, add_resistor, add_inductor, add_capacitor}` (`crates/simbiguity-circuits/src/netlist.rs`) build the loop; `CircuitSim::new(c).with_integrator(Integrator::Trapezoidal)` and `sim.step(Seconds(1e-6))` advance it; `sim.state().solution()` gives `voltage_across(cap)` and `current(ind)` (`crates/simbiguity-circuits/src/solution.rs`). `rc_circuit_charging_matches_exact_solution` already shows a new `CircuitSim` starts with the capacitor uncharged, which is the step-response initial condition.
- **Backward Euler is a useful contrast.** It adds numerical damping, so at dt = 10 µs its overshoot is visibly below the exact 35.09%: the python implicit-Euler recurrence peaks at 13.331 V. A target-level row records that, the way `backward_euler_damps_resonance` does for AC.
- **Not already covered.** No test in `crates/simbiguity-circuits/tests` or `crates/simbiguity-circuits/src/mna_tests.rs` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins an RLC overshoot, peak time or transient current peak. `.codeyam/plans/completed/analogies-demo-an-rlc-circuit-and-a-mass-on-a-spring-resonate-identically.md` and `.codeyam/plans/completed/circuits-ac-signal-sources-oscilloscope-probes-and-rlc-resonance.md` are about steady AC resonance.

## Key Decisions

- **The closed form is the target.** The test computes every expected value from α and ω_d, not from another integration.
- **The solver changes, not the expected value.** If a required row misses, check the capacitor and inductor companion stamps and their history updates in `mna.rs` before touching a tolerance.
- **No existing check loosens.** The RC, RL, LC and AC tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-circuits/tests/rlc_step.rs` (new)

Helper `series_rlc() -> (CircuitSim, cap, ind)` builds 10 V → 20 Ω → 10 mH → 10 µF with the trapezoidal integrator. The tests step at dt = 1 µs for 3 ms and record v_C and i each step.

- `series_rlc_capacitor_overshoots_to_the_exact_peak`: the maximum v_C.
- `series_rlc_peak_arrives_at_pi_over_omega_d`: the time of that maximum.
- `series_rlc_first_undershoot_matches_the_exact_minimum`: the minimum v_C after t_p.
- `series_rlc_current_peaks_at_the_exact_value_and_time`
- `series_rlc_tracks_the_closed_form_throughout`: max |v_C(sim) − v_C(exact)| over the 3 ms.
- `series_rlc_settles_on_the_battery_voltage`: v_C after 20 ms (20 time constants 1/α).
- `backward_euler_understates_the_overshoot`: the same circuit with `Integrator::BackwardEuler` at dt = 10 µs.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-circuits/src/mna.rs`, `crates/simbiguity-circuits/src/sim.rs`

### 3. Capability text

**File**: `crates/simbiguity-circuits/capabilities/circuits-that-change-over-time.toml`

Add the underdamped series-RLC step response to `description`, and the new tests to `proves`.

## Reused existing code

- `Circuit::{new, node, add_battery, add_resistor, add_inductor, add_capacitor}` (`crates/simbiguity-circuits/src/netlist.rs`)
- `CircuitSim::{new, with_integrator, state}`, `Integrator::{Trapezoidal, BackwardEuler}` (`crates/simbiguity-circuits/src/sim.rs`, `crates/simbiguity-circuits/src/component.rs`)
- `Solution::{voltage_across, current}` (`crates/simbiguity-circuits/src/solution.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `series_rlc_capacitor_overshoots_to_the_exact_peak` | 13.5092 V | ±0.001 V | required | V(1 + e^{−π/3}) |
| `series_rlc_peak_arrives_at_pi_over_omega_d` | 1.04720 ms | ±2 µs | required | π/3000 s |
| `series_rlc_first_undershoot_matches_the_exact_minimum` | 8.76855 V | ±0.001 V | required | V(1 − e^{−2π/3}) at 2.0944 ms |
| `series_rlc_current_peaks_at_the_exact_value_and_time` | 0.208537 A at 0.416349 ms | ±1e-4 A, ±2 µs | required | (V/ω_dL)·e^{−αt}·sin ω_dt |
| `series_rlc_tracks_the_closed_form_throughout` | 0 V | ≤ 1e-3 V | required | max error over 0–3 ms |
| `series_rlc_settles_on_the_battery_voltage` | 10.0000 V | ±1e-4 V | required | after 20 ms |
| `backward_euler_understates_the_overshoot` | 13.331 V | ±0.01 V | target | the exact implicit-Euler recurrence at dt = 10 µs; 0.18 V below the true peak |

## Scenarios to Demonstrate

- The circuit lab's oscilloscope on a battery switched into a 20 Ω / 10 mH / 10 µF loop: the capacitor trace overshoots to about 13.5 V a little after 1 ms, dips to 8.8 V, and rings down onto 10 V.