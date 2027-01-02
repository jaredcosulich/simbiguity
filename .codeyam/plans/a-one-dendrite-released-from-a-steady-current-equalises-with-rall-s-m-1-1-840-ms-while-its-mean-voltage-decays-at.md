---
title: "A one-λ dendrite released from a steady current equalises with Rall's τ₁ = τ_m/(1 + π²) = 1.840 ms while its mean voltage decays at exactly e^(−t/τ_m) = 0.6065 after 10 ms"
mode: backend
createdAt: "2027-01-02T07:39:52Z"
source: manual
---

## Summary

The passive compartmental cable (`crates/simbiguity-neurons/src/cable.rs`) is checked against three **steady-state or charging** results of Rall's cable theory in `crates/simbiguity-neurons/src/cable_theory_tests.rs`: semi-infinite input resistance, erf(√(t/τ)) charging of a semi-infinite cable, and the 1/cosh(1) attenuation and R∞·coth(1) input resistance of a sealed one-λ cable. Nothing checks what a finite cable does **after the current stops**, which is how electrophysiologists actually measure a dendrite's electrotonic length (Rall's "peeling" of the voltage decay). It exercises a different path: `CompartmentalInput::ClearCurrents`, then free relaxation of a non-uniform voltage through the backward-Euler tridiagonal solve with both sealed ends acting at once. An axial coupling that is off by a factor at the sealed end, or a membrane conductance that is lumped inconsistently with the capacitance, would move the equalising time constant while leaving every steady-state test green.

For a sealed cable of electrotonic length L = ℓ/λ, the free voltage is an exact sum of cosine modes (Rall 1969; Jack, Noble & Tsien 1975 §4.6):

- **V(X, T) = Σ Bₙ cos(nπX/L)·e^{−t/τₙ}**, with **τₙ = τ_m / (1 + (nπ/L)²)**
- The n = 0 mode is uniform and decays with τ_m itself, so **the spatial mean of ΔV decays as exactly e^{−t/τ_m}**, whatever the starting profile (sealed ends pass no current).
- The difference between the two ends contains only odd modes, so after the n = 3 mode has died it decays with **τ₁**.

For the textbook dendrite already used by the cable tests (d = 1 µm, R_m = 20 000 Ω·cm², R_i = 100 Ω·cm, C_m = 1 µF/cm², so λ = 0.70711 mm, τ_m = 20 ms) cut to one λ: **τ₁ = 20/(1 + π²) = 1.83999 ms**, τ₂ = 0.49409 ms, τ₃ = 0.22265 ms. Ten milliseconds after the current stops the mean depolarisation is **e^{−1/2} = 0.606531** of its starting value.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped the engine's scheme (backward Euler, 100 compartments of 7.0711 µm over one λ, 0.05 nA into compartment 0 for 200 ms, then currents cleared, dt = 0.01 ms) and read: τ₁ from ln[(ΔV₀ − ΔV_end)(4 ms) / (ΔV₀ − ΔV_end)(8 ms)] = **1.84513 ms (+0.28%)**; the mean ratio at 10 ms = **0.606606 (+0.012%)**. At dt = 0.005 ms τ₁ read 1.84263 ms (+0.14%), so the τ₁ error halves with the step, as backward Euler's first order predicts (ratio 1.95). Going to 200 compartments changed τ₁ by less than 1e-4 relative, so the residue is the time step, not the grid.
- **The third mode is gone.** By 4 ms, e^{−4/0.2227} ≈ 1.6e-8 of the n = 3 mode is left, so the end-difference is pure n = 1 to far better than the tolerance.
- **The API reaches it.** `Compartmental::try_passive_uniform`, `apply(SetCurrentNa)`, `apply(ClearCurrents)`, `try_step_ms` and the state's `voltages_mv` are all public; `run_passive_cable` in `cable_theory_tests.rs` already builds and charges this cable.
- **Not already covered.** No test in `crates/simbiguity-neurons` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a voltage decay after the current stops, an equalising time constant τₙ, Rall's 1 + (nπ/L)² law, or the mean-voltage e^{−t/τ_m} law. The cable plan in `.codeyam/plans/completed/` covers R∞, erf charging and 1/cosh(1) only.

## Key Decisions

- **The closed form is the target.** Expected values come from τₙ = τ_m/(1 + (nπ/L)²) and e^{−t/τ_m}, not from a finer run.
- **Use the end difference for τ₁ and the mean for τ_m.** Each isolates one mode family exactly, so no curve-peeling fit is needed.
- **Fix the solver, not the tolerance.** If a required row misses, check the sealed-end rows of the tridiagonal assembly in `cable.rs` (`g_left_ms_per_cm2[0]`, `g_right_ms_per_cm2[N−1]`) and how `ClearCurrents` zeroes both current vectors.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-neurons/src/cable_decay_tests.rs` (new; add `#[cfg(test)] mod cable_decay_tests;` beside `cable_theory_tests` in `crates/simbiguity-neurons/src/lib.rs`)

Helper `run_release(dt_ms) -> Release`: the one-λ textbook cable in 100 compartments, 0.05 nA into compartment 0 for 200 ms, `ClearCurrents`, then step 12 ms recording ΔV₀, ΔV_end and the compartment-mean ΔV at 0, 4, 8 and 10 ms.

- `released_one_lambda_cable_end_difference_decays_with_rall_tau_one`: τ₁ at dt = 0.01 ms.
- `released_cable_mean_decays_with_the_membrane_time_constant`: mean ratio at 10 ms.
- `tau_one_error_halves_when_the_step_halves`: (τ₁(0.01) − τ₁ exact) / (τ₁(0.005) − τ₁ exact).
- `released_cable_ends_draw_together`: ΔV₀/ΔV_end is above 1.5 at release and within 1% of 1 by 10 ms.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-neurons/src/cable.rs`

### 3. Capability text

**File**: `crates/simbiguity-neurons/capabilities/passive-cable-equation-and-compartmental-axial-currents.toml`

Add the free decay (equalising time constants, mean decays with τ_m) to `description` and the new tests to `proves`.

## Reused existing code

- `run_passive_cable`, the `D_UM` / `R_M` / `R_I` / `C_M` / `E_REST_MV` / `TAU_MS` / `INJECT_NA` constants (`crates/simbiguity-neurons/src/cable_theory_tests.rs`)
- `length_constant_mm` (`crates/simbiguity-neurons/src/tridiagonal.rs`, re-exported through `crate::cable`)
- `Compartmental::{try_passive_uniform, apply, try_step_ms}`, `CompartmentalInput::{SetCurrentNa, ClearCurrents}` (`crates/simbiguity-neurons/src/cable.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `released_one_lambda_cable_end_difference_decays_with_rall_tau_one` | 1.83999 ms | ±1% | required | τ_m/(1 + π²); scheme check 1.84513 |
| `released_cable_mean_decays_with_the_membrane_time_constant` | 0.606531 | ±0.1% | required | e^{−10/20}; scheme check 0.606606 |
| `tau_one_error_halves_when_the_step_halves` | 2.0 | ±0.2 | required | backward Euler first order; scheme check 1.95 |
| `released_cable_ends_draw_together` | 1.0 | ±0.01 | required | ΔV₀/ΔV_end at 10 ms; above 1.5 at release |

## Scenarios to Demonstrate

- The passive dendrite in the neurons demo with the current switched off: the injected end falls fast for the first couple of milliseconds as charge spreads along the dendrite (τ₁ ≈ 1.8 ms), then the whole cable sinks together at the membrane's own 20 ms rate.