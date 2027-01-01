---
title: "A migration-selection cline across an environmental step is exactly Nagylaki's sqrt(3m/s) wide: 13.86 demes at m = 0.32, s = 0.005, with the closed-form profile"
mode: backend
createdAt: "2027-01-01T06:50:02Z"
source: manual
---

## Summary

The stepping-stone cline in `simbiguity-evolution` is checked only for how its width *scales*. `cline_width_scales_with_sigma_over_root_s` (`crates/simbiguity-evolution/tests/acceptance.rs`) pins that doubling σ doubles the width and that quartering s doubles it, each to ±5 %. Nothing checks the width itself. A cline that was uniformly 30 % too wide would pass.

For a symmetric environmental step the width has an exact closed form (Haldane 1948, *J. Genet.* 48:277; Nagylaki 1975, *Genetics* 80:595). Take allele frequency p(x) with dispersal variance σ² per generation and selection +s on one side of the step and −s on the other:

```text
∂p/∂t = (σ²/2)·p'' + s(x)·p(1 − p),   s(x) = +s for x < 0, −s for x > 0

First integral on x > 0 (p → 0 far away):
  (σ²/4)·p'² = s·∫₀ᵖ q(1 − q) dq = s·(p²/2 − p³/3)
At the step, p = 1/2 by symmetry:  p'(0)² = s / (3σ²)

Width w = 1 / max|p'| = 1 / |p'(0)| = σ·√(3/s)
```

In the engine, `Cline::step_environment` uses fitness `(1 + s, 1, 1 − s)` on the left and `(1 − s, 1, 1 + s)` on the right. That gives Δp = s·p(1 − p)/w̄ ≈ s·p(1 − p), and nearest-neighbour migration `m` gives σ² = m (`Cline::dispersal_sigma`). So the steady width is **w = √(3m/s) demes**:

- **m = 0.32, s = 0.005:** w = √192 = **13.856406 demes**.
- **m = 0.5, s = 0.002:** w = √750 = **27.386128 demes**.

The shape is closed-form too. Integrating the first integral gives x(p) = (σ/(2√s·√a))·[L(½) − L(p)], with a = ½, b = ⅓ and L(p) = ln|(√(a − bp) − √a)/(√(a − bp) + √a)|. So the frequency at a given distance from the step is known exactly.

This plan pins the absolute width and the profile, not just the scaling.

## Investigation

- **Discrete answer, computed while writing this plan.** The exact `Cline::step_generation` update was rerun in a scratch script (reflecting ends, migration then `deterministic_step`, 160 or 240 demes, start 0.9 / 0.1) to steady state. Results:
  - m = 0.32, s = 0.005, 160 demes, 6,000 generations: `cline_width()` = 13.870008, **+0.098 %** against √(3m/s). Still 13.870008 at 12,000 generations, so it has converged.
  - m = 0.5, s = 0.002, 240 demes, 15,000 generations: 27.392977, **+0.025 %**. Unchanged at 30,000.
  - The narrow cline the existing scaling test uses (m = 0.08, s = 0.02) gives 3.524866 against 3.464102 (+1.75 %). A 3.5-deme cline is not in the continuum limit. That is why this plan uses wide clines.
- **Profile, same runs.** At m = 0.32, s = 0.005 the first deme right of the step (deme 80, x = 0.5) reads 0.463951 against the closed form 0.464891 (−0.20 %). Deme 90 (x = 10.5) reads 0.091657 against 0.091799 (−0.15 %). At m = 0.5, s = 0.002: 0.481747 against 0.481993, and 0.219185 against 0.219305.
- **Where the width is measured.** `step_environment` splits at `num_demes / 2`, so the step sits between demes 79 and 80. `cline_width` takes 1/max|pᵢ − pᵢ₊₁|, and the largest difference is the pair straddling the step. That pair is centred on x = 0, where the continuum slope is largest. The p'' jump at the step is odd, so it cancels out of that centred difference.
- **Boundary reflection.** The tail decays as exp(−x·√(2s)/σ). That is a decay length of 5.66 demes for the first case and 11.2 for the second, against 80 and 120 demes from the step to each end. The reflecting ends do not reach the cline.

## Key Decisions

- **Absolute width is `required` at ±1 %.** A cline of the wrong width is plainly wrong population genetics, and the discrete model lands within 0.1 %. The tight band is `target`.
- **Wide clines only.** The pinned cases sit at w ≈ 14 and ≈ 27 demes, where the discrete chain is a good stand-in for the continuum. The existing 3.5-deme scaling test stays as it is.
- **The reference formula ships with the engine.** Add `cline::step_cline_width(migration, s) -> f64` (√(3m/s)) and `cline::step_cline_frequency(migration, s, x) -> f64` (the closed-form profile, solved by bisection on x(p)). The demo and the tests then read the same reference.
- **No existing expectations change.**

## Implementation

### 1. Reference formulas

**File**: `crates/simbiguity-evolution/src/cline.rs`

Add `step_cline_width` and `step_cline_frequency` as free functions beside `Cline::step_environment`, with doc comments that carry the derivation above. Unit tests go in the module's `#[cfg(test)]` block: width at m = 0.32, s = 0.005 is 13.856406, frequency at x = 0 is exactly 0.5, the profile is odd about ½, and invalid inputs (s ≤ 0, m outside [0, 0.5]) are refused.

### 2. Acceptance tests

**File**: `crates/simbiguity-evolution/tests/acceptance.rs`

Add the tests in Acceptance Values. Each builds `Cline::step_environment(n, m, s, None, 1)`, runs `step_generations` to the counts above, and compares `cline_width()` and `cline_frequency(deme)` against the new reference functions.

### 3. Capability card

**File**: `crates/simbiguity-evolution/capabilities/spatial-stepping-stone-clines.toml`

Add the √3·σ/√s width and the closed-form profile to `proves` and the references.

### 4. Demo readout

**Files**: `site/demos/evolution/`

The city-to-countryside cline panel shows "width 13.9 demes (theory √(3m/s) = 13.86)" beside the chart, using a new bridge export of `step_cline_width`.

## Reused existing code

- `Cline::step_environment`, `Cline::step_generations`, `Cline::cline_width`, `Cline::cline_frequency`, `Cline::dispersal_sigma` (`crates/simbiguity-evolution/src/cline.rs`)
- `deterministic_step`, `Fitness::new` (`crates/simbiguity-evolution/src/selection.rs`)
- The existing scaling test `cline_width_scales_with_sigma_over_root_s` (`crates/simbiguity-evolution/tests/acceptance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `step_cline_width_matches_nagylaki` | 13.856406 | ±1% | required | demes; m = 0.32, s = 0.005, 160 demes, 6,000 generations (discrete 13.870008) |
| `step_cline_width_matches_nagylaki` | 13.856406 | ±0.2% | target | same run, tight band |
| `wide_step_cline_width_matches_nagylaki` | 27.386128 | ±0.1% | target | m = 0.5, s = 0.002, 240 demes, 15,000 generations (discrete 27.392977) |
| `step_cline_centre_frequency_matches_closed_form` | 0.464891 | ±0.5% | target | deme 80 (x = 0.5), m = 0.32, s = 0.005 (discrete 0.463951) |
| `step_cline_tail_frequency_matches_closed_form` | 0.091799 | ±0.5% | target | deme 90 (x = 10.5), same run (discrete 0.091657) |
| `step_cline_is_symmetric_about_one_half` | 0 | 1e-12 | target | max \|p(79 − k) + p(80 + k) − 1\|, k = 0..79 |
| `step_cline_width_reference_formula` | 13.856406 | ±1e-9 | target | `step_cline_width(0.32, 0.005)` |

## Scenarios to Demonstrate

- The evolution demo's city-to-countryside cline at m = 0.32, s = 0.005, with its measured width (13.87 demes) beside Nagylaki's 13.86
- The same cline with the closed-form profile drawn as a dashed curve over the deme frequencies, overlapping to within a line width
- Raising migration to 0.5 and weakening selection to 0.002, so the cline widens to about 27 demes while the formula tracks it