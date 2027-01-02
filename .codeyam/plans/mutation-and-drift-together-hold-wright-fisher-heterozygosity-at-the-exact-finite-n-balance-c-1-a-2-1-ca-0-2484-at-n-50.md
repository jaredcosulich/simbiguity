---
title: "Mutation and drift together hold Wright-Fisher heterozygosity at the exact finite-N balance c(1−a)/(2(1−ca)) = 0.2484 at N = 50, u = 0.0025, not the diffusion 0.25"
mode: backend
createdAt: "2027-01-02T04:28:41Z"
source: manual
---

## Summary

The Wright-Fisher engine (`crates/simbiguity-evolution/src/wright_fisher.rs`) is checked for neutral drift (`heterozygosity_decay_rate_is_one_over_2n`, `neutral_fixation_probability_is_one_over_2n`), for Kimura fixation under selection (`simulated_fixation_matches_kimura`) and for the deterministic mutation–selection balance (`mutation_selection_balance_recessive`) in `crates/simbiguity-evolution/tests/acceptance.rs`. Nothing checks what happens when **mutation and drift act together**. That is the balance that keeps real populations variable, and it is where an error in the order of mutation and sampling, or in the per-line mutation step, would show.

For two alleles with symmetric mutation rate u (A→a and a→A), mutation applied before binomial sampling of 2N copies, the mean heterozygosity h = E[2p(1 − p)] obeys an **exact** one-line recursion, with no diffusion approximation:

  p′ = u + (1 − 2u)p  ⇒  p′(1 − p′) = ¼ − (1 − 2u)²(¼ − p(1 − p))
  E[p″(1 − p″) | p′] = p′(1 − p′)(1 − 1/2N)  (binomial sampling)

so h_{t+1} = c·[½ − a(½ − h_t)] with c = 1 − 1/2N and a = (1 − 2u)². Its fixed point is

  **h\* = c(1 − a) / (2(1 − c·a))**

and every line relaxes toward it geometrically at rate c·a per generation. With N = 50 and u = 0.0025 (4Nu = 0.5): **h\* = 0.248431**, rate c·a = 0.980125, and from h₀ = 0.5 (every line at p = ½): **h₅₀ = 0.340630**, **h₁₀₀ = 0.282221**. The diffusion limit 4Nu/(1 + 8Nu) = 0.25 (Wright 1931, the Beta(4Nu, 4Nu) stationary distribution) is 0.6% higher, a useful cross-check but not the target.

With asymmetric rates μ (A→a) and ν (a→A), the expected allele frequency obeys E[p_{t+1}] = ν + (1 − μ − ν)E[p_t] exactly, because binomial sampling is unbiased. Its fixed point is **ν/(μ + ν)**: 0.75 at μ = 0.002, ν = 0.006.

## Investigation

- **Values** come from a scratch python3 check that iterated the recursion and, separately, ran a 20,000-line numpy Wright-Fisher with mutation before sampling. It gave 0.28339 at t = 100 (exact 0.282221) and a 1001–2000-generation time-average of 0.24828 (exact 0.248431). The per-generation standard deviation of the 20,000-line mean is 0.0014.
- **Engine order matches the derivation.** `Population::step_generation` calls `deterministic_step(p, fitness, mutation)` (selection, then `p·(1 − μ) + (1 − p)·ν`), then `sample_binomial(2N, p_next)`. Neutral `Fitness::neutral()` makes `selection_step` the identity.
- **The measured quantity matches.** `Population::mean_heterozygosity` returns the mean over lines of 2p(1 − p) with p = count/2N, including absorbed lines. That is exactly the h in the recursion.
- **Absorption does not bias the check.** With mutation on, `step_generation` no longer skips fixed or lost lines (the `zero_mut` guard), so lines leave 0 and 2N as the recursion assumes.
- **The stationary row is a time average.** Successive generations are correlated over ~1/(1 − c·a) ≈ 50 generations. Averaging generations 1001–3000 (about 40 independent samples of a 0.0014-sd mean) gives a standard error near 2e-4. The transient is e^{−20} below the target by generation 1000.

## Key Decisions

- **The exact discrete recursion is the target, not the diffusion formula.** The engine is an exact Wright-Fisher sampler, so its mean heterozygosity must follow the exact finite-N recursion. The diffusion value 0.25 is recorded in the test comment only.
- **The engine changes, not the expected value.** h\*, h₅₀ and h₁₀₀ are computed in the test from the closed forms above. If a required row misses, check the mutation step in `deterministic_step`, the order of mutation and sampling in `step_generation`, and the binomial sampler's mean and variance before touching a band.
- **No existing check loosens.** The neutral-drift, Kimura and mutation–selection tests keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-evolution/tests/mutation_drift.rs` (new)

Helper `exact_mutation_drift_heterozygosity(n: u32, u: f64, h0: f64, generations: u64) -> f64` iterates the recursion. Its fixed point is the closed form above.

- `mutation_drift_heterozygosity_after_50_generations_matches_exact_recursion`: `Population::new(50, 20_000, 50, Fitness::neutral(), Mutation::new(0.0025, 0.0025)?, seed)`, 50 generations, then `mean_heterozygosity()`.
- `mutation_drift_heterozygosity_after_100_generations_matches_exact_recursion`: the same population, read at generation 100.
- `mutation_drift_stationary_heterozygosity_matches_closed_form`: the same, averaged over generations 1001–3000.
- `mutation_drift_mean_frequency_settles_at_nu_over_mu_plus_nu`: μ = 0.002, ν = 0.006, 20,000 lines starting at p = ½. `mean_frequency()` averaged over generations 1001–2000.
- `mutation_drift_recursion_helper_matches_closed_form_fixed_point`: the helper run for 5,000 generations equals c(1 − a)/(2(1 − c·a)) to 1e-12. This guards the test's own arithmetic.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-evolution/src/selection.rs` (`deterministic_step`), `crates/simbiguity-evolution/src/wright_fisher.rs` (`step_generation`), `crates/simbiguity-evolution/src/binomial.rs`

### 3. Capability text

**File**: `crates/simbiguity-evolution/capabilities/hardy-weinberg-and-wright-fisher-drift.toml`

Add the mutation–drift balance h\* = c(1 − a)/(2(1 − c·a)) and its diffusion limit 4Nu/(1 + 8Nu) to `description`, and the new tests to `proves`.

## Reused existing code

- `Population::{new, step_generation, step_generations, mean_heterozygosity, mean_frequency}` (`crates/simbiguity-evolution/src/wright_fisher.rs`)
- `Fitness::neutral`, `Mutation::new` (`crates/simbiguity-evolution/src/selection.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `mutation_drift_heterozygosity_after_50_generations_matches_exact_recursion` | 0.340630 | ±0.004 | required | exact recursion from h₀ = 0.5, N = 50, u = 0.0025, 20,000 lines |
| `mutation_drift_heterozygosity_after_100_generations_matches_exact_recursion` | 0.282221 | ±0.004 | required | same run at t = 100 |
| `mutation_drift_stationary_heterozygosity_matches_closed_form` | 0.248431 | ±0.002 | required | c(1 − a)/(2(1 − c·a)), mean over generations 1001–3000 (diffusion limit 0.25) |
| `mutation_drift_mean_frequency_settles_at_nu_over_mu_plus_nu` | 0.75000 | ±0.005 | required | ν/(μ + ν), μ = 0.002, ν = 0.006 |
| `mutation_drift_recursion_helper_matches_closed_form_fixed_point` | 0.248431 | ±1e-12 | required | guards the test's own recursion |

## Scenarios to Demonstrate

- The evolution demo with mutation turned on at N = 50: many replicate lines no longer all fix or lose; the mean heterozygosity falls from 0.5 and levels off near 0.248 instead of decaying to zero