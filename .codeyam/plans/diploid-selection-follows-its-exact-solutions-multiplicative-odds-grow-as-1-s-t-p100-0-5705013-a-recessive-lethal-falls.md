---
title: "Diploid selection follows its exact solutions: multiplicative odds grow as (1+s)^t (p100=0.5705013), a recessive lethal falls as q0/(1+t·q0)=1/102, and heterozygote advantage settles at 0.6 contracting by 19/22"
mode: backend
createdAt: "2027-01-02T09:17:13Z"
source: manual
---

## Summary

The evolution demo's deterministic selection engine (`selection_step` / `deterministic_step` in `crates/simbiguity-evolution/src/selection.rs`, which drives `MothSim::step_generation` in `crates/simbiguity-evolution/src/moth_sim.rs` for the infinite-population case) is pinned on Haldane's peppered-moth sweep length, recessive mutation–selection balance and the Hardy–Weinberg one-generation reset. Three textbook **exact solutions of the diploid selection recursion** `p' = p·(p·w_AA + q·w_Aa)/w̄` are untested (Crow & Kimura 1970, *An Introduction to Population Genetics Theory*, ch. 5; Hartl & Clark, *Principles of Population Genetics*, §5.2):

1. **Multiplicative fitness turns selection into a geometric ratio.** With `w = ((1+s)², 1+s, 1)` the odds obey `p'/q' = (1+s)·p/q` exactly. So `p_t/q_t = (1+s)^t·p0/q0`: with s = 0.05 and p0 = 0.01, **p_100 = 0.5705013**.
2. **A recessive lethal falls harmonically.** With `w = (1, 1, 0)` (`Fitness::deleterious_recessive(1.0, 0.0)`), `q' = q/(1+q)` exactly, so `q_t = q0/(1 + t·q0)`: from q0 = 0.5, **q_100 = 1/102 = 0.00980392**. That is why lethal recessives linger.
3. **Heterozygote advantage has a stable interior equilibrium with a known contraction rate.** With `w = (1−s, 1, 1−t)`, s = 0.2 and t = 0.3, the recursion settles to **p̂ = t/(s+t) = 0.6**. Deviations shrink each generation by **λ = 1 − (st/(s+t))/w̄(p̂) = 19/22 = 0.8636364**, where w̄(p̂) = 1 − st/(s+t) = 0.88. A python iteration of `selection_step` reproduces p_100 = 0.5705013 and q_100 = 0.00980392 to 1e-15, and a central-difference dp'/dp at p̂ gives 0.8636364.

## Key Decisions

- **Exact identities get round-off tolerances.** Rows 1 and 2 are algebraic identities of the recursion the engine implements, so after 100 generations they are pinned to 1e-12 absolute. Any drift would mean `selection_step` changed its arithmetic (for example, renormalising w̄ differently).
- **Measure λ near the fixed point.** Start at p0 = 0.6 + 1e-4, iterate 30 generations and take the mean of e_{n+1}/e_n over generations 10–30. The nonlinear correction is O(e) ≈ 1e-5, so ±1e-4 is safe. Also pin p̂ itself after 300 generations from p0 = 0.1.
- **Drive both entry points.** Each identity is asserted on `selection_step` directly and through `deterministic_step(p, fitness, Mutation::none())`, the path `MothSim` uses. The two must agree bit-for-bit, because zero mutation must be a no-op.
- **Add a `Fitness::multiplicative(s)` constructor.** `genic` is additive, `(1+2s, 1+s, 1)`, so the multiplicative case has no constructor yet. Validate `1 + s ≥ 0`, following `genic`.

## Implementation

### 1. Constructor

**File**: `crates/simbiguity-evolution/src/selection.rs`

Add `Fitness::multiplicative(s) -> Result<Self, EvolutionError>` returning `((1+s)², 1+s, 1)`, and `Fitness::overdominant(s, t)` returning `(1−s, 1, 1−t)` with `0 ≤ s, t ≤ 1`. Add `overdominant_equilibrium(s, t) -> Result<f64, EvolutionError>` (t/(s+t)) and `overdominant_contraction(s, t)` (the λ above) next to `recessive_equilibrium` in `crates/simbiguity-evolution/src/balance.rs`.

### 2. Acceptance tests

**File**: `crates/simbiguity-evolution/tests/selection_exact.rs` (new)

- `multiplicative_selection_odds_grow_geometrically`: p_100 against 0.5705013.
- `recessive_lethal_frequency_falls_as_q0_over_one_plus_t_q0`: q_100 against 0.00980392.
- `overdominance_settles_at_t_over_s_plus_t`: p_300 from 0.1 against 0.6.
- `overdominance_contracts_by_nineteen_twenty_seconds`: measured λ against 0.8636364.
- `deterministic_step_without_mutation_matches_selection_step`: bit-identical across all three regimes.
- `multiplicative_and_overdominant_constructors_reject_invalid_s`.

## Reused existing code

- `Fitness::new`, `Fitness::genic`, `Fitness::deleterious_recessive`, `Mutation::none`, `selection_step`, `deterministic_step` in `crates/simbiguity-evolution/src/selection.rs`
- `recessive_equilibrium`, `iterate_balance` in `crates/simbiguity-evolution/src/balance.rs`
- `haldane_peppered_moth_sweep_generations` in `crates/simbiguity-evolution/tests/acceptance.rs` (harness precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `multiplicative_selection_odds_grow_geometrically` | 0.5705013 | ±1e-12 | required | odds (1.05)^100·(0.01/0.99) |
| `recessive_lethal_frequency_falls_as_q0_over_one_plus_t_q0` | 0.00980392 | ±1e-12 | required | 0.5/(1 + 100·0.5) = 1/102 |
| `overdominance_settles_at_t_over_s_plus_t` | 0.6 | ±1e-9 | required | s = 0.2, t = 0.3 |
| `overdominance_contracts_by_nineteen_twenty_seconds` | 0.8636364 | ±1e-4 | required | 1 − (st/(s+t))/w̄, w̄ = 0.88 |
| `deterministic_step_without_mutation_matches_selection_step` | 0 | exact | target | bit-identical |

## Scenarios to Demonstrate

- Evolution demo, selection panel: three presets plot p_t against its dashed closed form. The multiplicative sweep is a straight line on a log-odds axis, the lethal recessive is a 1/(1+t·q0) hyperbola that never quite vanishes, and heterozygote advantage spirals into 0.6 at 0.864 per generation.