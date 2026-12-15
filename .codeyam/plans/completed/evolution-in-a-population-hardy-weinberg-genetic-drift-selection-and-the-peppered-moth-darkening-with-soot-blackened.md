---
title: "Evolution in a population: Hardy-Weinberg, genetic drift, selection and the peppered moth darkening with soot-blackened bark"
mode: ui
createdAt: "2026-12-15T13:51:33Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

Simbiguity can cross two pea plants (`simbiguity-life` genetics: Punnett squares, seeded offspring, χ² against Mendel's counts) and can run predator-prey waves across a landscape (`simbiguity-life` spatial), but it cannot show what happens to an allele in a *population* over many generations. This plan adds a new Layer-3 engine, **`simbiguity-evolution`**: Hardy-Weinberg equilibrium, Wright-Fisher genetic drift (a neutral new mutant fixes with probability 1/2N and, when it does, takes about 4N generations), natural selection (Kimura's fixation probability, ≈ 2s for small s), mutation-selection balance, and spatial clines (a 1D chain of demes linked by migration). Its showcase is the textbook case, the **peppered moth (*Biston betularia*)**: moth morphs are eaten by birds at a rate set by how well their wing reflectance matches the bark they rest on, so selection is not a dial but an outcome of camouflage. In a 3D woodland (`site/demos/evolution/`, `simbiguity-render` + `WebGL2Executor`) the user drags a soot slider or a year timeline (1800 → 2020). The bark loses its pale lichen and darkens, light *typica* moths start to stand out and get eaten, and dark *carbonaria* spread. The live allele-frequency chart sits next to the historical Manchester record, and after the Clean Air Act the trend reverses. A drift lab runs many replicate populations side by side, so the user can see 1/2N fixation and the 4N waiting time directly.

## Key Decisions

- **New engine crate, not an extension of `simbiguity-life`.** `simbiguity-life` models *individual* crosses and ecological population sizes. Population genetics (allele frequencies under drift, selection, mutation and migration) is its own concern, and its users (a game's breeding system, a classroom drift lab) should not have to take Daisyworld and the predator-prey solvers along with it. `simbiguity-life-wasm` has also just grown to ~122 KB. Considered: a `popgen` module in `simbiguity-life`. Rejected for one-concern-per-crate and bundle size. The two crates never depend on each other. A caller can turn a `simbiguity-life` Punnett expectation into starting genotype frequencies, or a spatial predator density into a predation rate, using plain numbers.
- **Exact, seeded Wright-Fisher.** Each generation draws the next allele count from Binomial(2N, p′), where p′ is the frequency after selection and mutation. `simbiguity-core::Rng` has no binomial sampler, so the crate writes one: inversion for small `2N·min(p,1−p)` and BTPE (Kachitvichyanukul & Schmeiser 1988) above that. It is documented and tested for mean and variance, and is bit-deterministic for a given seed. Many replicate lines are stepped in one flat `Vec<u32>`, so a drift lab of 10,000 lines is cheap. Considered: the diffusion approximation as the simulator. Rejected, because the learner should see discrete sampling noise. Diffusion results (Kimura) are kept as closed-form *reference* functions that the tests compare the simulation against.
- **Selection is diploid genotype fitness `w_AA, w_Aa, w_aa`,** with helpers for genic/additive selection (`1, 1+s, 1+2s`, which is the case Kimura's `u(p) = (1−e^{−4Nsp})/(1−e^{−4Ns})` assumes), dominant and recessive selection. Mutation is two-way (`μ`, `ν`).
- **The peppered moth is a camouflage-predation model, not a fixed s.** Each morph has a wing reflectance (pale *typica*, dark *carbonaria*, plus the intermediate *insularia* as an option). Bark lightness `L_bark` comes from the caller (the demo derives it from a soot index). Per-generation survival is `1 − m_max · (1 − exp(−(ΔL/σ)²/2))`, where ΔL is the reflectance contrast and σ is the predator's discrimination. That gives the genotype fitnesses each generation, with *carbonaria* dominant. When the bark is exactly halfway between the two morphs, s = 0. Haldane's (1924) estimate that *carbonaria* had ~1.5× fitness (s ≈ 1/3 against *typica*) is reproduced as a worked example.
- **Spatial clines: a stepping-stone chain of demes** with nearest-neighbour migration `m`, and the direction of selection set per deme (for example soot-darkened city demes next to clean rural demes). The cline's width scales as `σ/√s`, where `σ = √m` demes per generation (Haldane 1948; Slatkin 1973). Deterministic mode (infinite N) and drift mode (finite N per deme) share one stepper.
- **Usable alone or inside a game:** implements `Simulation` + `Snapshot` (fixed generation step, bit-exact save/restore), seeded via `Rng`, cheap queries (`allele_frequency(line)`, `fixed_count()`, `cline_frequency(deme)`), and plain numbers in and out. A realtime-budget test is marked `#[ignore = "realtime_budget"]` and listed in `crates/simbiguity-evolution/timing-inventory.toml`.
- **3D demo reuses existing building blocks.** Tree trunks come from `simbiguity-plants` `Plant` branch segments (birch and oak species already carry `bark_color`), turned into tubes with `Mesh::tube`. The bark albedo texture is baked in the bridge with `simbiguity-texture` `Noise::fbm`: pale foliose-lichen patches that blacken and disappear as soot rises. Moths are small instanced wing quads placed on the trunks. A moth that is eaten disappears with a short wing-flutter marker.

## Implementation

### 1. New engine `simbiguity-evolution`

**New file**: `crates/simbiguity-evolution/Cargo.toml` (new). Layer-3 `#![no_std]` + `alloc`, opt-in `std`, path dependencies only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-evolution/src/lib.rs` (new). Modules:
- `hardy_weinberg.rs`: genotype frequencies from p, one round of random mating, heterozygote deficit F, χ² HW test.
- `binomial.rs`: seeded inversion + BTPE binomial sampler.
- `wright_fisher.rs`: `Population { n, lines, fitness, mutation }`, multi-line stepping, fixation/loss bookkeeping, conditional fixation times.
- `selection.rs`: deterministic recursion Δp, plus the Kimura `fixation_probability(n, s, p)` and `mean_fixation_time_neutral(n, p)` reference functions.
- `balance.rs`: mutation-selection equilibrium `q̂ = √(μ/s)` (recessive) and `μ/(hs)` (partially dominant).
- `camouflage.rs`: `MothMorph`, `predation_survival(bark_lightness, morph, predator)`, `PepperedMoth` simulation.
- `cline.rs`: stepping-stone demes, migration + selection, `cline_width()`.
- `error.rs`: `EvolutionError`.

**New file**: `crates/simbiguity-evolution/tests/acceptance.rs` (new). Pins every Acceptance Value below. Every `#[test]` carries a learner-facing `///` description.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`. Add `("simbiguity-evolution", Layer::Engine)` to `LAYER_TABLE`.

The same checklist as the most recent engines (glaciers, `git show --stat 20e4d48d`, with the per-entry split from 943a5b9d):
- `ARCHITECTURE.md` (layer diagram + engine and bridge rows of the table)
- `crates/simbiguity/Cargo.toml` (`evolution` feature, optional dependency, `std` pass-through)
- `crates/simbiguity/src/lib.rs` (re-export + prelude types)
- `crates/simbiguity-evolution/capabilities/*.toml` (new; one per capability: drift, selection/Kimura, mutation-selection balance, peppered-moth camouflage, clines)
- `crates/simbiguity-evolution/timing-inventory.toml` (new)
- `api/simbiguity-evolution.txt` and `api/simbiguity-evolution-wasm.txt` (new, `cargo run -p xtask -- public-api`)
- `changelog.d/evolution.md` (new) and `cargo run -p xtask -- changelog`
- `repo-rules/src/realtime_budget_gate_tests.rs` (crate list)
- `repo-rules/src/check_budgets_tests.rs` (bundle list)
- `scripts/build-site.sh` (bridges list)
- `site/pkg-budget/simbiguity_evolution_wasm.txt` (new)
- `docs/wasm-size-report.md`
- `site/docs/browser-api.md` (new section)

The workspace `Cargo.toml` already globs `crates/*`.

### 3. WASM bridge `simbiguity-evolution-wasm`

**New file**: `crates/simbiguity-evolution-wasm/Cargo.toml` (new). Depends on `simbiguity-evolution`, `simbiguity-core`, `simbiguity-math`, `simbiguity-render`, `simbiguity-plants` (trunk skeletons) and `simbiguity-texture` (bark noise).

**New file**: `crates/simbiguity-evolution-wasm/src/lib.rs` (new). C ABI `evolution_*`: `evolution_new`, `evolution_set_soot`, `evolution_set_year`, `evolution_set_predation`, `evolution_advance`, `evolution_orbit`/`evolution_zoom`, `evolution_encode`, mesh/texture pointer exports in the glaciers pattern, `evolution_readouts`, `evolution_series_ptr` (allele-frequency history plus drift-lab lines for the chart), `evolution_fingerprint`. Submodules: `scene.rs`, `woodland.rs` (trunks + moth instances), `textures.rs` (lichen→soot bark bake), `presets.rs`, `readouts.rs`, `tests.rs` (native unit tests).

### 4. Woodland showcase

**New file**: `site/demos/evolution/index.html` (new), with `demo.js`, `controller.js`, `controls.js`, `state.js`, `readouts.js`, `allele-chart.js` (each with a `.test.js`), `demo.toml`, `thumb.png`. Also an entry in `site/demos/manifest.json`, `site/js/engines/evolution.js` + generated `evolution.exports.js` (`cargo run -p xtask -- exports`) + `evolution.test.js`, `site/js/evolution-bridge.js` + test, and `site/integration/evolution-wasm.test.js`.

Presets:
- **1848: clean lichen woods**
- **Industrial Manchester 1848 → 1895**
- **Clean Air Act 1956 → 2000 recovery**
- **Drift lab (N = 10 / 50 / 500)**
- **City-to-countryside cline**

Controls: soot or year, population size N, predation strength, and dominance of *carbonaria*. The historical points (Manchester ~1% *carbonaria* in 1848, ~98% by 1895; decline below 10% by the early 2000s, Cook 2003) are drawn on the chart as cited reference markers, not as fitted data.

## Reused existing code

- `Simulation`, `Snapshot`, `Seconds` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` (`next_f64`, `next_u64`) from `crates/simbiguity-core/src/rng.rs` (the binomial sampler is built on it)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `exp`, `ln`, `sqrt`, `powf` from `crates/simbiguity-math/src/float.rs`; `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Plant`, `BranchSegment`, `Species`, `SpeciesKind` (`bark_color`) from `crates/simbiguity-plants/src/colonisation.rs` and `crates/simbiguity-plants/src/species.rs` (bridge only: trunk skeletons)
- `Noise` (`fbm`, `warped`) from `crates/simbiguity-texture/src/noise.rs` (bridge only: lichen/soot bark albedo)
- `Mesh::tube`, `Scene`, `Material`, `OrbitCamera`, `Look`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js`; `bindOrbitZoom` from `site/js/orbit-input.js`
- Pattern to copy: `crates/simbiguity-glaciers-wasm/src/` (`scene.rs`, `textures.rs`, `presets.rs`, `readouts.rs`) and `site/demos/glaciers/`
- Existing-implementation survey: `crates/simbiguity-life/src/genetics.rs` does individual Mendelian crosses and `crates/simbiguity-life/src/stats.rs` has `chi_squared`. `crates/simbiguity-life/src/spatial.rs` (from 47d63823) has predator-prey reaction-diffusion and `crates/simbiguity-life/src/populations.rs` has Lotka-Volterra. `simbiguity-epidemics` is SIR on networks, `simbiguity-learn` is ML, `simbiguity-stigmergy` is ant trails. None of them models allele frequencies, drift, fixation, selection coefficients, mutation-selection balance or clines. Nothing equivalent exists. Engine crates cannot share code with each other, so the small χ² helper is written again in `hardy_weinberg.rs`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hardy_weinberg_after_one_generation` | 0.5 | ±1e-15 | required | heterozygote frequency after one random-mating round from 50% AA / 50% aa (p = 0.5 → 0.25 : 0.5 : 0.25) |
| `binomial_sampler_mean_and_variance` | 60 | ±0.5 | required | mean of 100,000 seeded Binomial(200, 0.3) draws; variance 42 ± 1.5 asserted alongside |
| `neutral_fixation_probability_is_one_over_2n` | 0.01 | ±0.002 | required | N = 50 diploids, a single new neutral mutant (p₀ = 1/2N), 20,000 seeded lines |
| `neutral_fixation_time_near_4n` | 200 | ±10% | target | mean generations to fixation, given fixation, N = 50 (Kimura & Ohta 1969: ≈ 4N) |
| `kimura_fixation_probability_formula` | 0.0951626 | ±1e-6 | required | `(1−e^{−4Nsp})/(1−e^{−4Ns})`, N = 100, s = 0.05, p = 1/200 |
| `kimura_small_s_approaches_2s` | 0.0198013 | ±1e-6 | required | N = 500, s = 0.01, p = 1/1000; within 1% of 2s = 0.02 |
| `simulated_fixation_matches_kimura` | 0.0951626 | ±0.008 | target | Wright-Fisher genic selection, N = 100, s = 0.05, 20,000 lines |
| `mutation_selection_balance_recessive` | 0.01 | ±2% | required | deterministic recursion converges to `√(μ/s)`, μ = 1e-5, s = 0.1 |
| `haldane_peppered_moth_sweep_generations` | 45 | exact | required | dominant *carbonaria*, *typica* fitness 2/3 (s = 1/3): melanic phenotype 1% → 99% (Haldane 1924) |
| `equal_contrast_gives_neutral_selection` | 0 | ±1e-12 | required | bark lightness halfway between the morph reflectances → s = 0 |
| `soot_reverses_sign_of_selection` | > 0 | — | required | s against *typica* on sooty bark (L = 0.08) and s against *carbonaria* on lichen bark (L = 0.45) are both positive |
| `cline_width_scales_with_sigma_over_root_s` | 2.0 | ±5% | target | width ratio when σ doubles at fixed s; quartering s also doubles the width |
| `evolution_deterministic_replay` | 0 | — | required | bit-exact snapshot restore and replay hash difference |
| `wright_fisher_10000_lines_generation` | <= 2 ms | — | advisory | one generation of 10,000 lines at N = 500, `#[ignore = "realtime_budget"]` |
| `moth_woodland_frame_encode` | <= 16.7 ms | — | advisory | bridge scene encode with 400 moths, `#[ignore = "realtime_budget"]` |

## Scenarios to Demonstrate

- **Clean lichen woods, 1848:** pale lichen-covered birch and oak trunks with almost invisible *typica* moths. The few dark *carbonaria* stand out and are picked off. The chart holds near 1% melanic.
- **Industrial revolution sweep:** dragging the year to 1895 blackens the bark with soot. Pale moths now glow against it and vanish to birds, and the *carbonaria* line climbs past the historical 98% marker in about 45 generations.
- **Clean Air Act recovery:** soot falls after 1956, lichen returns, and *carbonaria* declines toward the early-2000s reference markers.
- **Drift lab:** 200 neutral replicate lines at N = 10 versus N = 500. Small populations wander and fix or lose the allele quickly, about 1 in 2N new mutants fix, and the fixation-time histogram centres near 4N.
- **City-to-countryside cline:** a chain of demes from sooty city to clean countryside. *Carbonaria* frequency forms an S-shaped cline, which widens when migration is raised and sharpens when predation is raised.