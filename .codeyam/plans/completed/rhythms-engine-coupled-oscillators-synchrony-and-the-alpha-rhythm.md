---
title: "Rhythms engine: coupled oscillators, synchrony and the alpha rhythm"
mode: ui
createdAt: "2026-12-10T13:23:41Z"
source: manual
---

## Summary

A new engine, `simbiguity-rhythms`, simulates things that oscillate together: coupled phase oscillators (Kuramoto), two oscillators locking or beating (Adler), and neural populations whose excitation and inhibition produce brain rhythms (Wilson–Cowan, and the Jansen–Rit model of the alpha rhythm near 10 Hz). Synchrony is how EEG becomes visible at all: millions of neurons in step make a voltage on the scalp. It is also behind fireflies flashing together, applause falling into rhythm, and Huygens's two pendulum clocks that fell into step on one beam in 1665. In the House of Ambiguity it drives "Two clocks on one wall" (Thomas Hartley's clocks) and the rhythm in "A letter from Jena" (Berger's alpha waves), from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`. One of the Universal Brain Model's tutorial datasets records two people's brains at once (InterGenSynchrony), and the engine lets a learner see what "two brains in sync" could and could not mean.

## Key Decisions

- **Abstract oscillators, not mechanics.** Physical pendulums stay in `simbiguity-physics`. This engine models phase and population dynamics, the level at which synchrony is a law. A game can drive the house's clock puzzle with either and compare them.
- **Models:**
  - `PhaseNetwork`: N phase oscillators with natural frequencies, an all-to-all or matrix coupling, noise from a seeded `Rng`, and the order parameter r·e^{iψ}.
  - `Pair`: the two-oscillator case with its locking condition K ≥ |Δω| and locked phase φ* = asin(Δω/K); in-phase and anti-phase coupling.
  - `WilsonCowan`: excitatory–inhibitory populations with sigmoid gains.
  - `JansenRit`: the six-variable cortical column model with its 1995 parameters, giving an EEG-like output in millivolts.
- **Implements `Simulation`** with RK4 at a fixed step; stochastic terms by Euler–Maruyama with the seeded RNG.
- **Natural frequencies drawn from cited distributions** (Lorentzian or Gaussian) so the critical coupling has a closed form to test against.
- **Errors:** `RhythmsError` for empty networks, mismatched matrices or non-positive steps.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-rhythms/src/lib.rs`
**New file**: `crates/simbiguity-rhythms/src/kuramoto.rs`
**New file**: `crates/simbiguity-rhythms/src/pair.rs`
**New file**: `crates/simbiguity-rhythms/src/wilson_cowan.rs`
**New file**: `crates/simbiguity-rhythms/src/jansen_rit.rs`
**New file**: `crates/simbiguity-rhythms/src/error.rs`
**New file**: `crates/simbiguity-rhythms/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Workspace member, `rhythms` umbrella feature, `Layer::Engine`, layer-table row, `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-rhythms-wasm/src/lib.rs`
**New file**: `site/demos/rhythms/index.html` (with `demo.js`, `state.js` and tests)

A ring of fireflies blinking at their own rates, with a coupling slider: below the critical value they flicker apart, above it they pulse together, and the order parameter is drawn as an arrow. A pair panel: two metronomes that lock or beat. A cortex panel: the Jansen–Rit output, with its 10 Hz rhythm and a slider for input that pushes it out of alpha.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: phase-only oscillators (amplitude ignored in Kuramoto), mean-field populations with no space, deterministic except for seeded noise. References: Strogatz 2000, "From Kuramoto to Crawford" (https://doi.org/10.1016/S0167-2789(00)00094-4), Jansen & Rit 1995 (https://doi.org/10.1007/BF00199471), Wilson & Cowan 1972 (https://doi.org/10.1016/S0006-3495(72)86068-5), "Kuramoto model" (https://en.wikipedia.org/wiki/Kuramoto_model).

## Reused existing code

- `Simulation`, the fixed clock and `Rng` from `crates/simbiguity-core/src/simulation.rs`, `crates/simbiguity-core/src/clock.rs`, `crates/simbiguity-core/src/rng.rs`
- `sin_cos`, `exp` from `crates/simbiguity-math/src/float.rs`; `fft_in_place` from `crates/simbiguity-math/src/fft.rs` for the peak-frequency test
- The plant sway oscillator in `crates/simbiguity-plants/src/oscillator.rs` is a single driven oscillator for animation, not coupled phase dynamics; nothing equivalent exists (searched for kuramoto, synchron, order parameter, wilson, jansen).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pair_locks_at_thirty_degrees` | 0.5236 rad | ±1e-3 | required | Δω 0.5, K 1: φ* = asin(0.5) |
| `pair_beats_when_too_weak` | 15.708 s | ±0.5% | required | Δω 0.5, K 0.3: T = 2π/√(Δω² − K²) |
| `kuramoto_below_critical_stays_incoherent` | ≤ 0.1 | — | target | Lorentzian γ 0.5 (K_c 1.0), K 0.5, N 2000 |
| `kuramoto_order_above_critical` | 0.7071 | ±0.03 | target | same network, K 2.0: r = √(1 − K_c/K) |
| `jansen_rit_makes_alpha` | 10 Hz | ±2 | target | 1995 parameters, peak of the output spectrum |
| `same_seed_same_rhythm` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- Fireflies below and above the critical coupling
- Two metronomes: locked in phase, locked in opposition, and beating
- The alpha rhythm, then input raised until it breaks up (as when Berger's subject opened their eyes)