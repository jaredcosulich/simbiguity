---
title: "A Gaussian-frequency Kuramoto network reaches Kuramoto's self-consistent order 0.715 at K = 1.0 and 0.925 at K = 1.5 above its sqrt(8/pi) sigma threshold"
mode: backend
createdAt: "2027-01-01T06:50:09Z"
source: manual
---

## Summary

The Kuramoto network in `crates/simbiguity-rhythms/src/kuramoto.rs` is checked above threshold only for a **Lorentzian** spread of natural frequencies, where r = √(1 − K_c/K) has a closed form (`kuramoto_order_above_critical`, `crates/simbiguity-rhythms/tests/acceptance.rs`). For the **Gaussian** spread, which is the natural one for real populations (fireflies, pacemaker cells, clapping audiences), the engine knows only K_c = √(8/π)·σ. `FrequencyDistribution::theoretical_order` returns `None`. No test runs a Gaussian network above threshold.

The Gaussian answer is still exact, through Kuramoto's self-consistency condition (Kuramoto 1975, *Lecture Notes in Physics* 39:420; Strogatz 2000, *Physica D* 143:1). Oscillators with |ω − Ω| ≤ Kr lock at sin θ = (ω − Ω)/(Kr). The drifting ones contribute nothing to r by symmetry, so

```text
r = K·r · ∫_{−π/2}^{π/2} cos²θ · g(K·r·sin θ) dθ,     g = N(0, σ²) about the mean
r → 0⁺ at K_c = 2 / (π·g(0)) = √(8/π)·σ
```

For σ = 0.5 rad/s (K_c = 0.797885 rad/s), Simpson quadrature with bisection on r gives the values below, computed while writing this plan. Each is set beside the Lorentzian formula at the same K_c, to show how differently the two distributions synchronise:

| K (rad/s) | Gaussian r (self-consistent) | √(1 − K_c/K) |
|---|---|---|
| 1.0 | **0.715174** | 0.449573 |
| 1.2 | 0.851001 | 0.578875 |
| 1.5 | **0.925182** | 0.684162 |
| 2.0 | **0.964247** | 0.775279 |

This plan makes `theoretical_order` answer for the Gaussian, and shows that a 2,000-oscillator network reaches it.

## Investigation

- **Sampling noise, not the solver, is the risk.** `FrequencyDistribution::sample` draws Gaussian frequencies with `Rng::normal_with`. For N = 2,000 the sample standard deviation wanders by σ/√(2N) ≈ 1.6 %, which moves K_c by the same amount. Because r rises steeply just above K_c (dr/dK ≈ 0.68 between K = 1.0 and 1.2), that is ±0.011 in r from the draw alone. A deterministic **midpoint-quantile** sample, ωᵢ = mean + σ·Φ⁻¹((i + ½)/N), removes it.
- **Simulated while writing this plan.** The RK4 mean-field update of `PhaseNetwork` was rerun in a scratch script, with N = 2,000 quantile frequencies (mean 2.0, σ = 0.5), uniform random phases, dt = 0.02 s, 2,000 warm-up steps and the mean of r over the next 1,000. Results: r = **0.7172** ± 0.0073 (time std) at K = 1.0, against 0.715174 (+0.3 %). r = **0.92515** ± 0.0010 at K = 1.5, against 0.925182. r = **0.038** at K = 0.6, below threshold. So ±0.01 is a fair target band for N = 2,000, and the existing Lorentzian ±0.03 is a fair `required` band.
- **No shared inverse normal.** Engine crates do not share code with each other, and `simbiguity-math` has no erf. `simbiguity-perception` has its own inverse normal. This crate gets a small private `normal_quantile` (Acklam's rational approximation, |error| < 1.2 × 10⁻⁹), tested against known quantiles.

## Key Decisions

- **The Gaussian order at K = 1.0 is `required` at ±0.03.** That is the same band the Lorentzian test uses. A network whose Gaussian synchrony misses Kuramoto's self-consistent value by more than that is solving the model wrongly. The ±0.01 band and the other K values are `target`.
- **`theoretical_order` answers for both distributions.** For the Gaussian it solves the self-consistency condition by bisection on r ∈ (0, 1], with fixed-panel Simpson quadrature, and returns `Some(0.0)` at or below K_c. The Lorentzian branch is unchanged.
- **Quantile sampling is a new constructor, not a change to `sample`.** `PhaseNetwork::from_distribution` and its seeded draws stay bit-identical, so the existing tests and the demo's seeded networks do not move. A new `FrequencyDistribution::quantile_frequencies(n)` and `PhaseNetwork::from_quantiles(n, distribution, coupling, seed)` are added, with the seed drawing only the initial phases.
- **No existing expectations change.**

## Implementation

### 1. Gaussian self-consistent order and quantile frequencies

**File**: `crates/simbiguity-rhythms/src/kuramoto.rs`

Extend `FrequencyDistribution::theoretical_order` to the Gaussian case as above. Add `quantile_frequencies(n)`, a private `normal_quantile(p)`, and `PhaseNetwork::from_quantiles`. Unit tests in the module cover: `normal_quantile(0.975)` = 1.959964, the Gaussian `theoretical_order(2.0)` = 0.964247, `theoretical_order(K_c·0.99)` = 0, and quantile frequencies that are symmetric about the mean. `kuramoto.rs` is already 578 lines, so the Gaussian solver and the quantile helpers go in a new sibling `crates/simbiguity-rhythms/src/kuramoto_theory.rs`, re-exported through the `FrequencyDistribution` impl.

### 2. Acceptance tests

**File**: `crates/simbiguity-rhythms/tests/acceptance.rs`

These are the tests in Acceptance Values, each using `from_quantiles(2000, Gaussian { mean: 2.0, std_dev: 0.5 }, K, 101)`, 2,000 steps of dt = 0.02 s, then the mean r over 1,000 more.

### 3. Demo and capability card

**Files**: `crates/simbiguity-rhythms/capabilities/kuramoto-coupled-phase-oscillators-and-synchrony-transition.toml`, `site/demos/rhythms/readouts.js`

The card gains the Gaussian self-consistent order in `proves`, with Strogatz (2000) in the references. The rhythms demo's Kuramoto readout shows "theory r∞" for Gaussian networks too, where it now shows a dash.

## Reused existing code

- `FrequencyDistribution::critical_coupling`, `FrequencyDistribution::theoretical_order`, `PhaseNetwork::from_distribution`, `OrderParameter::from_phases` (`crates/simbiguity-rhythms/src/kuramoto.rs`)
- The warm-up-then-average pattern of `kuramoto_order_above_critical` (`crates/simbiguity-rhythms/tests/acceptance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gaussian_kuramoto_order_at_k_1_0` | 0.715174 | ±0.03 | required | N = 2,000 quantile frequencies, mean 2.0, σ = 0.5 (K_c = 0.797885), dt = 0.02 s, mean r over steps 2,000–3,000 |
| `gaussian_kuramoto_order_at_k_1_0` | 0.715174 | ±0.01 | target | same run, tight band (scratch rerun: 0.7172) |
| `gaussian_kuramoto_order_at_k_1_5` | 0.925182 | ±0.01 | target | same setup, K = 1.5 (scratch rerun: 0.92515) |
| `gaussian_kuramoto_below_critical_stays_incoherent` | ≤ 0.1 | — | target | K = 0.6, mean r (scratch rerun: 0.038) |
| `gaussian_theoretical_order_solves_self_consistency` | 0.964247 | ±1e-6 | target | `theoretical_order(2.0)`, σ = 0.5 |
| `gaussian_theoretical_order_vanishes_below_critical` | 0 | 0 | target | `theoretical_order(0.99·K_c)` |

## Scenarios to Demonstrate

- The rhythms demo's Kuramoto panel with a Gaussian spread at K = 1.0, with its live r settling on 0.72 and "theory r∞ 0.715" beside it
- The same network at K = 1.5 (r = 0.93) and at K = 0.6 (incoherent, r ≈ 0.04), showing the sharp Gaussian onset
- A Gaussian and a Lorentzian network with the same K_c side by side at K = 1.0: the Gaussian is far more synchronised (0.72 against 0.45)