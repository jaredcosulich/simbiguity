---
title: "Lorentzian Kuramoto synchrony rises along the exact Ott–Antonsen curve: r = 0.309178 at 1 s, half-built at ln(11.5) = 2.44235 s, 0.681207 at 5 s from r₀ = 0.2 at K = 2K_c"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The Kuramoto phase network (`crates/simbiguity-rhythms/src/kuramoto.rs`, theory in `crates/simbiguity-rhythms/src/kuramoto_theory.rs`) is checked for its **end state**: a Lorentzian network settles at r = √(1 − K_c/K) (`kuramoto_order_above_critical`), stays incoherent below K_c (`kuramoto_below_critical_stays_incoherent`), and the Gaussian network matches Kuramoto's self-consistency (`gaussian_kuramoto_order_at_k_1_0`, `gaussian_kuramoto_order_at_k_1_5`, all in `crates/simbiguity-rhythms/tests/acceptance.rs`). Nothing checks **how fast synchrony builds**. A coupling that is applied at half strength inside the RK4 stages, a stage time that is off, or an order parameter computed from stale phases would settle to nearly the same r∞ (the end state forgives a lot) while the approach is wrong.

For Lorentzian natural frequencies (half-width γ) the Ott–Antonsen (2008) reduction is exact in the large-N limit for phases that start wrapped-Cauchy distributed with concentration r₀, independent of frequency. The order parameter then obeys

**dr/dt = (K/2 − γ)·r − (K/2)·r³**, so **r(t)² = r∞² / (1 + (r∞²/r₀² − 1)·e^{−(K − 2γ)t})**, with r∞² = 1 − 2γ/K.

For γ = 0.5, K = 2 (twice critical) and r₀ = 0.2: r∞ = 1/√2, and

- **r(1 s) = 0.309178**, **r(5 s) = 0.681207**, **r(10 s) = 0.706922**
- half-way in r² (r = 0.5) at exactly **t½ = ln(11.5) = 2.44235 s**

## Investigation

- **Values** come from a scratch python3 check of the closed form. The same script ran the Kuramoto mean-field equations with RK4 at dt = 0.02 on deterministic inputs: Lorentzian midpoint-quantile frequencies (centre 2, γ = 0.5) and wrapped-Cauchy midpoint-quantile phases `2·atan(((1 − r₀)/(1 + r₀))·tan(π(u − ½)))`, decorrelated from the frequencies by a golden-ratio stride permutation. At N = 4000 it read r = 0.30929, 0.50146, 0.68129, 0.70932 at t = 1, 2.4423, 5, 10 s (largest error 0.0024); N = 2000 and 8000 stayed within 0.005.
- **The API reaches it.** `PhaseNetwork::new(phases, frequencies, Coupling::AllToAll(K), seed)` takes explicit initial phases; `FrequencyDistribution::Lorentzian { center, gamma }.quantile_frequencies(n)` gives the frequencies; `net.state().order.r` reads r after each `step`.
- **This is a different regime from the pinned ones.** Every existing Kuramoto test starts from uniform random phases and averages r over a late window; none samples r during the rise or starts on the Ott–Antonsen manifold.
- **Not already covered.** No test in `crates/simbiguity-rhythms` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a synchrony rise curve, a rise time, or the Ott–Antonsen equation. The only other rhythms plan this round is the Gaussian self-consistency one.

## Key Decisions

- **The Ott–Antonsen closed form is the target.** Expected values come from the formula above, never from a larger-N run.
- **Deterministic inputs, no averaging.** Quantile frequencies and quantile phases with a fixed stride keep the test seed-free; ±0.01 is four times the N = 4000 error.
- **Fix the integrator, not the tolerance.** If a required row misses, check the RK4 stages and the mean-field coupling in `kuramoto.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-rhythms/tests/ott_antonsen.rs` (new)

Helper `oa_network(n) -> PhaseNetwork`: N = 4000, Lorentzian quantile frequencies (centre 2.0, γ = 0.5), wrapped-Cauchy quantile phases with r₀ = 0.2 permuted by stride round(0.618·N) made coprime to N, `Coupling::AllToAll(2.0)`; step at 0.02 s.

- `ott_antonsen_start_has_the_requested_order`: r(0).
- `synchrony_rises_as_ott_antonsen_predicts_at_one_second`
- `synchrony_is_half_built_at_ln_eleven_point_five`: the time r first reaches 0.5.
- `synchrony_rises_as_ott_antonsen_predicts_at_five_seconds`
- `synchrony_settles_on_root_one_minus_kc_over_k`: r(10 s).
- `weaker_coupling_rises_more_slowly`: at K = 1.5, r(5 s) = r∞·(1 + (r∞²/r₀² − 1)e^{−2.5})^{−½}.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-rhythms/src/kuramoto.rs`

### 3. Capability text

**File**: `crates/simbiguity-rhythms/capabilities/kuramoto-coupled-phase-oscillators-and-synchrony-transition.toml`

Add the Ott–Antonsen rise curve to `description` and the new tests to `proves`.

## Reused existing code

- `PhaseNetwork::{new, step, state}`, `Coupling::AllToAll`, `OrderParameter` (`crates/simbiguity-rhythms/src/kuramoto.rs`)
- `FrequencyDistribution::{Lorentzian, quantile_frequencies, critical_coupling, theoretical_order}` (`crates/simbiguity-rhythms/src/kuramoto_theory.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ott_antonsen_start_has_the_requested_order` | 0.2000 | ±0.005 | required | wrapped-Cauchy quantile phases |
| `synchrony_rises_as_ott_antonsen_predicts_at_one_second` | 0.309178 | ±0.01 | required | N = 4000 check 0.30929 |
| `synchrony_is_half_built_at_ln_eleven_point_five` | 2.44235 s | ±3% | required | r = 0.5 crossing; ln(r∞²/r₀² − 1)/(K − 2γ) |
| `synchrony_rises_as_ott_antonsen_predicts_at_five_seconds` | 0.681207 | ±0.01 | required | N = 4000 check 0.68129 |
| `synchrony_settles_on_root_one_minus_kc_over_k` | 0.706922 | ±0.01 | required | r(10 s); r∞ = 0.707107 |
| `weaker_coupling_rises_more_slowly` | 0.456157 | ±0.01 | required | K = 1.5, r∞ = 0.57735, t = 5 s; N = 4000 check 0.45543 |

## Scenarios to Demonstrate

- The synchrony demo with 4000 oscillators started slightly bunched (r = 0.2) at twice the critical coupling: the order readout climbs to 0.31 after one second, passes 0.5 at 2.44 s and levels off just under 0.71.