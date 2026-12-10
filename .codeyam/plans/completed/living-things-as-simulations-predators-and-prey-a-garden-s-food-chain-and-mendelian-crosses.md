---
title: "Living things as simulations: predators and prey, a garden's food chain, and Mendelian crosses"
mode: ui
createdAt: "2026-12-10T13:18:27Z"
source: manual
---

## Summary

Living things become simbiguity simulations: populations that rise and fall together, and inheritance that follows Mendel's rules. A new engine, `simbiguity-life`, models predators and prey (Lotka–Volterra, with logistic growth and a third species for a garden food chain), and crosses plants with seeded Mendelian genetics: dominant and recessive alleles, Punnett-square expectations, and seeded offspring that scatter around them as real crosses do. The House of Ambiguity's Conservatory needs both. In "the predator garden", the player balances aphids, ladybirds and birds so the garden survives a season, and more than one balance works. In "the breeding vines", the player cross-pollinates flowers to raise a blue bloom hidden behind a recessive allele. Both are iterative by nature: each season or cross is an attempt, and the populations and offspring counts show whether the player is getting closer. Mendel's own counts give the engine a historical test.

## Key Decisions

- **One engine crate, two modules.** `simbiguity-life` is `#![no_std]` with `alloc` and depends on `simbiguity-core` (for `Simulation`, `Snapshot` and `Rng`) and `simbiguity-math`. It is registered as an Engine-layer crate and exposed through the facade under a `life` feature.
- **Populations integrate deterministically.**
  - Classic RK4 with a fixed step, implemented in the crate, since `simbiguity-math` has no ODE helper.
  - The two-species model conserves its Lotka–Volterra invariant, and the tests use that to catch integration error.
  - The garden model adds logistic growth with a carrying capacity for the prey, and a top predator. A population that falls below one individual is extinct and stays at zero, so a garden can really fail.
  - Parameters for the garden species (aphid growth, ladybird appetite) come from cited ecology sources, with honest "illustrative" labels where field values vary widely.
- **Genetics is exact where it can be, seeded where nature is random.**
  - Expected ratios come from enumerating the Punnett square exactly, as rationals, with no sampling.
  - Actual offspring are drawn with the seeded `Rng`, so a cross of 20 plants scatters around 3:1 as Mendel's did, and the same seed gives the same plants.
  - Genes can be dominant/recessive or incompletely dominant (pink snapdragons), and independent genes assort independently. Linkage is out of scope and stated as such.
- **Chi-squared is the engine's own judge.** A `chi_squared` against expected ratios lets a puzzle ask "is this 3:1?" honestly, and lets the notes show why Mendel's 5474:1850 is a 3:1 ratio.
- **No answer keys.** The engine simulates and measures. A puzzle decides what a surviving garden or a blue bloom means.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-life/src/lib.rs`
**New file**: `crates/simbiguity-life/src/populations.rs`
**New file**: `crates/simbiguity-life/src/garden.rs`
**New file**: `crates/simbiguity-life/src/genetics.rs`
**New file**: `crates/simbiguity-life/src/stats.rs`
**New file**: `crates/simbiguity-life/src/error.rs`

- `LotkaVolterra` and `Garden` implement `Simulation` and `Snapshot`.
- `Genotype`, `Gene`, `Dominance`, `cross`, `expected_ratios` and `offspring(seed, n)` live in the genetics module.
- `chi_squared` lives in the stats module.
- Invalid parameters (negative rates, a carrying capacity ≤ 0) return `LifeError`.

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `.codeyam/editor.json`

Add the workspace member, the facade feature, `Layer::Engine` registration, and a `testPartitions` entry. The last new crate was blocked at push without one.

### 3. Bridge and demo

**New file**: `crates/simbiguity-life-wasm/src/lib.rs`
**New file**: `site/demos/life/index.html` (with `demo.js`, `state.js`, `readouts.js` and their tests, following `site/demos/flocks/`)
**File**: `site/docs/browser-api.md`

Two panels:

- **A garden:** sliders for each species, a season run as a chart of all three populations over time, and a phase-plane view for two species.
- **A cross:** pick two parents, see the Punnett square, grow 20 or 1000 offspring, and compare counts with the expected ratio.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

An Unreleased **Added** entry, and a model card. It states the models' simplifications: well-mixed populations, no seasons in the classic model, independent assortment only. It cites the Wikipedia pages for the Lotka–Volterra equations and Mendelian inheritance, and Mendel's 1866 paper (open via the Electronic Scholarly Publishing Project's translation).

## Reused existing code

- `Simulation`, `Snapshot` and `Rng` in `crates/simbiguity-core/src/rng.rs` and the core crate
- The engine crate layout, wasm bridge and demo structure of `crates/simbiguity-flocks/src/lib.rs` and `site/demos/flocks/demo.js`, and charts from `simbiguity-plot`
- Nothing equivalent exists: no population, ODE integrator, genetics or chi-squared code anywhere in `crates/` (searched for lotka, logistic, mendel, punnett and rk4).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `equilibrium_stays_put` | 0 | ±1e-9 | required | α = 1.1, β = 0.4, δ = 0.1, γ = 0.4 started at (4, 2.75): drift over 100 time units |
| `small_cycles_have_the_textbook_period` | 9.472 | ±1% | required | 2π/√(αγ) for a small orbit around that equilibrium |
| `invariant_is_conserved` | ≤ 1e-6 | — | required | relative drift of the Lotka–Volterra invariant over 10 cycles |
| `extinct_stays_extinct` | 0 | exact | required | a population driven below 1 stays at 0 |
| `monohybrid_cross_expects_three_to_one` | 0.75 | exact | required | Aa × Aa, dominant phenotype fraction |
| `dihybrid_cross_expects_nine_three_three_one` | 1 | exact | required | AaBb × AaBb gives 9/16, 3/16, 3/16, 1/16 |
| `incomplete_dominance_gives_pink` | 0.5 | exact | required | Rr × Rr, intermediate phenotype fraction |
| `seeded_offspring_scatter_near_the_expectation` | 0.75 | ±0.02 | required | dominant fraction in 10 000 seeded Aa × Aa offspring |
| `mendels_peas_fit_three_to_one` | 0.263 | ±0.01 | required | χ² of 5474 round : 1850 wrinkled against 3:1 |
| `same_seed_same_offspring` | 1 | exact | required | identical offspring lists for the same seed |

## Scenarios to Demonstrate

- A predator–prey cycle with its chart and phase-plane loop
- A garden balanced to last a season, then the same garden tipped into collapse
- A cross of two blue-carrying pinks giving a few blue blooms among 20 offspring
- Mendel's counts beside the expected 3:1, with the χ² shown