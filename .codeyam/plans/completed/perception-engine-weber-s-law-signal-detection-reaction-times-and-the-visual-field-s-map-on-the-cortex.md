---
title: "Perception engine: Weber's law, signal detection, reaction times and the visual field's map on the cortex"
mode: ui
createdAt: "2026-12-10T13:23:41Z"
source: manual
---

## Summary

A new engine, `simbiguity-perception`, simulates a perceiving observer: how much a stimulus must change before it is noticed (Weber and Fechner), how sensitivity is separated from caution (signal detection theory), how long a decision takes (Donders's subtraction method and Hick's law), how a staircase homes in on a threshold, and how the visual field maps onto the visual cortex (retinotopy with cortical magnification). These are the classic experiments of psychology, and they are the "tasks" behind brain recordings: the Universal Brain Model's benchmark spans vision, audition, motor and executive-function tasks built on exactly these paradigms. In the House of Ambiguity it drives "The wounded map" (Mira's brother's blind patch placed on the cortex, after Gordon Holmes's 1918 map), "The quickest hand" and "Weighing a feeling", from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`.

## Key Decisions

- **A model observer, not a person.** The engine simulates responses of an observer with stated parameters (Weber fraction, d′, criterion, reaction-time distribution), so a puzzle's answer is checked against the model, and a player's own responses can be analysed with the same tools.
- **Modules:**
  - `weber`: just-noticeable differences, Fechner's logarithmic scale, Stevens's power law with cited exponents.
  - `detection`: d′ and criterion from hit and false-alarm rates, ROC curves, two-alternative forced choice; the inverse normal CDF (Acklam or Wichura AS241) implemented here, since `simbiguity-math` has none.
  - `psychometric`: cumulative-normal and Weibull psychometric functions; Levitt's up-down staircases.
  - `reaction`: simple and choice reaction times as an ex-Gaussian distribution with seeded sampling; Donders's subtraction; Hick's law.
  - `retinotopy`: the visual field to V1 map by the complex-log model with Horton & Hoyt's cortical magnification (17.3/(E + 0.75) mm per degree), lesion to scotoma and back, and the blind spot.
- **Implements `Simulation`** only for staircases and sampled trials (a trial is one step); the rest are pure functions. A crate-level note in `NOT_STEPPED` is not needed.
- **Errors:** `PerceptionError` for rates outside (0, 1), non-positive intensities or eccentricities outside the modelled field.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-perception/src/lib.rs`
**New file**: `crates/simbiguity-perception/src/weber.rs`
**New file**: `crates/simbiguity-perception/src/detection.rs`
**New file**: `crates/simbiguity-perception/src/psychometric.rs`
**New file**: `crates/simbiguity-perception/src/reaction.rs`
**New file**: `crates/simbiguity-perception/src/retinotopy.rs`
**New file**: `crates/simbiguity-perception/src/error.rs`
**New file**: `crates/simbiguity-perception/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Workspace member, `perception` umbrella feature, `Layer::Engine`, layer-table row, `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-perception-wasm/src/lib.rs`
**New file**: `site/demos/perception/index.html` (with `demo.js`, `state.js` and tests)

The visitor is the observer. Which of two grey patches is lighter, with a staircase converging on their own threshold. A reaction-time test, simple then choice, with the subtraction done for them. A visual-field map: click a lesion on the cortex and see the blind patch in the visual field, or draw a blind patch and find which lesions explain it.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: equal-variance Gaussian signal detection; reaction times independent across trials; retinotopy for V1 only, idealised and symmetric between hemispheres. References: Macmillan & Creelman, *Detection Theory* (2005), "Weber–Fechner law" (https://en.wikipedia.org/wiki/Weber%E2%80%93Fechner_law), Levitt 1971 (https://doi.org/10.1121/1.1912375), Horton & Hoyt 1991 (https://doi.org/10.1001/archopht.1991.01080060080030), Donders 1868 via "Mental chronometry" (https://en.wikipedia.org/wiki/Mental_chronometry).

## Reused existing code

- `Simulation` and `Rng` from `crates/simbiguity-core/src/simulation.rs` and `crates/simbiguity-core/src/rng.rs`
- `exp`, `ln`, `sqrt` from `crates/simbiguity-math/src/float.rs`
- Nothing equivalent exists: no detection-theory, psychometric, reaction-time or retinotopy code in `crates/` (searched for d_prime, psychometric, staircase, weber, retinotop, inverse normal). The house's bench notebook can store a player's trials and pass them here.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `inverse_normal_accuracy` | ≤ 1e-9 | — | required | max error against tabulated quantiles |
| `d_prime_from_rates` | 2.000 | ±0.002 | required | hits 0.8413, false alarms 0.1587 |
| `unbiased_criterion_is_zero` | 0 | ±1e-6 | required | same rates |
| `hick_three_choices` | 0.5 s | ±1e-12 | required | a 0.2 s, b 0.15 s/bit, n 3: a + b·log₂(n + 1) |
| `weber_jnd` | 2 g | ±1e-12 | required | Weber fraction 0.02 at 100 g |
| `cortical_distance_central_ten_degrees` | 46.06 mm | ±0.05 | required | 17.3·ln((10 + 0.75)/0.75) |
| `two_down_one_up_converges` | 0.707 | ±0.02 | target | Levitt staircase on a model observer, seeded, 2000 trials |
| `donders_subtraction` | 80 ms | ±5 | target | model simple 200 ms, choice 280 ms, 200 trials each |
| `same_seed_same_trials` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- A cautious observer and a bold observer with the same d′ and different hit rates
- A staircase converging, trial by trial
- A lesion in the left occipital pole and the matching right-side blind patch near the centre
- Two lesions that produce the same blind patch