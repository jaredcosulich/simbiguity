---
title: "The Moran process fixes a mutant with exactly (1−r^−i)/(1−r^−N): 0.10678148 at r = 1.1 and N = 20, i/N when neutral, and a neutral lineage resolves in 70.954793 events on average"
mode: backend
createdAt: "2027-01-02T12:18:56Z"
source: manual
---

## Summary

The evolution crate models drift with the Wright–Fisher process (`Population` in `crates/simbiguity-evolution/src/wright_fisher.rs`) and Kimura's diffusion approximation (`fixation_probability` in `crates/simbiguity-evolution/src/selection.rs`). It has no Moran process. The Moran process is the overlapping-generations birth–death model whose absorption probabilities are **exact, not diffusion-approximate** (Moran 1958; Nowak, *Evolutionary Dynamics*, ch. 6). A mutant of relative fitness r, starting from i copies in a population of N, fixes with probability **ρ = (1 − r^{−i})/(1 − r^{−N})**. For a single mutant with r = 1.1 and N = 20 that is **0.10678148**. Two mutants give 0.20385555, r = 2 with N = 10 gives 0.50048876, and a deleterious r = 0.9 with N = 20 gives 0.015378140. In the neutral limit it is exactly **i/N**. A neutral single mutant's lineage is resolved, by fixation or loss, after a mean of **t₁ = N·(N−1)·(1/(N−1)) + N·Σ_{j=2}^{N−1} 1/j = 70.954793 birth–death events** at N = 20 (exact rational 275295799/3879876).

## Key Decisions

- **Exact formulas plus an exact stochastic engine.** Add `moran_fixation_probability(n, r, i)` and `moran_neutral_absorption_time(n, i)` as closed forms. Add a seeded event-by-event `MoranPopulation` (pick a reproducer proportional to fitness, pick a uniform individual to die) using `simbiguity_core::Rng`. The closed forms are required; the Monte Carlo agreement is a target (statistical).
- **r → 1 continuity.** Near r = 1 the closed form is 0/0. Use an expm1-style expansion, the same way `fixation_probability` Taylor-expands near α = 0. Pin ρ(1 ± 1e-12) = 1/N to 1e-9.
- **Distinct from Kimura.** Keep the existing diffusion function untouched. One test shows the Moran ρ and Kimura's value differ measurably at N = 20 (they converge only as N grows), so the two are not confused.
- The absorption-time closed form must match an exact tridiagonal solve of the chain. Both are in the test as independent routes.

## Implementation

### 1. Moran module

**New file**: `crates/simbiguity-evolution/src/moran.rs`

`moran_fixation_probability`, `moran_neutral_absorption_time`, and `MoranPopulation { n, mutants, fitness, rng, events }` with `new(..) -> Result<_, EvolutionError>`, `step_event()`, `run_until_absorbed(max_events) -> Option<(bool, u64)>`, `mutant_count()`. Implement `Simulation` / `Snapshot` like `Population` so replay is bit-exact.

### 2. Register

**File**: `crates/simbiguity-evolution/src/lib.rs`

Add `pub mod moran;` and re-exports.

### 3. Tests

**New file**: `crates/simbiguity-evolution/tests/moran_exact.rs`

Each test carries a `///` description comment.

## Reused existing code

- `simbiguity_core::Rng` (`Rng::new`, `next_f64`, `range_u32`) from `crates/simbiguity-core/src/rng.rs`
- `EvolutionError` from `crates/simbiguity-evolution/src/error.rs`
- Pattern: `Population` in `crates/simbiguity-evolution/src/wright_fisher.rs` (seeded replicate stepping, `Simulation`/`Snapshot`)
- Test style: `crates/simbiguity-evolution/tests/selection_exact.rs`
- Nothing equivalent exists: `grep -rni moran crates` is empty.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moran_single_mutant_r_1_1_n_20_fixes_with_exact_rho` | 0.10678148 | ±1e-8 | required | (1 − 1/r)/(1 − r^−20) |
| `moran_two_mutants_r_1_1_n_20` | 0.20385555 | ±1e-8 | required | i = 2 |
| `moran_r_2_n_10` | 0.50048876 | ±1e-8 | required | |
| `moran_deleterious_r_0_9_n_20` | 0.015378140 | ±1e-9 | required | |
| `moran_neutral_limit_is_i_over_n` | 0.05 | ±1e-9 | required | r = 1 ± 1e-12, N = 20, i = 1 |
| `moran_neutral_absorption_time_n_20` | 70.954793 | ±1e-6 | required | events; closed form = tridiagonal solve |
| `moran_monte_carlo_matches_exact_rho` | 0.10678148 | ±4σ | target | 200 000 seeded runs, r = 1.1, N = 20 |
| `moran_monte_carlo_neutral_absorption_time` | 70.954793 | ±4σ | target | 200 000 seeded runs |

## Scenarios to Demonstrate

- Single advantageous mutant in 20: fixes ~10.7% of the time
- Neutral mutant: fixes exactly 1/N of the time
- Deleterious mutant: rare fixation by drift