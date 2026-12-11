---
title: "Hemodynamics engine: the delayed blood response behind fMRI, the balloon model and the arterial pulse"
mode: ui
createdAt: "2026-12-10T13:23:37Z"
source: manual
---

## Summary

A new engine, `simbiguity-hemodynamics`, simulates blood following activity: the slow, delayed rise in blood flow, volume and oxygen after neurons fire, and the pulse of pressure in the arteries. It covers the canonical hemodynamic response function, the Balloon–Windkessel model (Buxton 1998; Friston 2000) that turns neural activity into flow, volume, deoxyhaemoglobin and the BOLD signal, and Otto Frank's arterial windkessel (1899). This is what fMRI and fNIRS, two of the Universal Brain Model's five devices, actually measure, and it is why the paper reads fMRI windows "from 5 s after the stimulus". In the House of Ambiguity it drives "Mosso's balance": a table that tips toward a person's head seconds after they start to think (Angelo Mosso, 1880s), from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`. On its own it teaches convolution, delay and why a slow signal blurs fast events together.

## Key Decisions

- **One engine for blood flow responses,** separate from `simbiguity-fluids` (which solves flow fields) and `simbiguity-thermal`. These are lumped, few-variable ODE models whose meaning is physiological.
- **Three models:**
  - `Hrf`: the SPM canonical double-gamma (peak 6, undershoot 16, ratio 1/6) and a gamma-variate variant. Convolution with event and block designs, and deconvolution by least squares with a stated regulariser.
  - `Balloon`: the four-state Balloon–Windkessel model (flow-inducing signal s, flow f, volume v, deoxyhaemoglobin q) with Friston 2000's default parameters, the Grubb exponent α = 0.32, and the BOLD equation of Stephan et al. 2007 at a stated field strength.
  - `Windkessel`: two- and three-element arterial models (resistance, compliance, characteristic impedance) driven by a cardiac inflow wave, giving the pulse pressure.
- **Implements `Simulation`** with a fixed step (RK4 for the balloon and windkessel, documented step limit). The HRF helpers are pure functions.
- **Volumes in real units for the balance:** the engine reports a region's blood volume change in millilitres given its resting blood volume, so a game can turn it into mass and torque with `simbiguity-physics`. No dependency on physics.
- **Errors:** `HemodynamicsError` for non-positive time constants, volumes or steps.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-hemodynamics/src/lib.rs`
**New file**: `crates/simbiguity-hemodynamics/src/hrf.rs` — gamma functions, canonical HRF, convolution, deconvolution
**New file**: `crates/simbiguity-hemodynamics/src/balloon.rs`
**New file**: `crates/simbiguity-hemodynamics/src/windkessel.rs`
**New file**: `crates/simbiguity-hemodynamics/src/error.rs`
**New file**: `crates/simbiguity-hemodynamics/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Workspace member, `hemodynamics` umbrella feature, `Layer::Engine`, layer-table row, `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-hemodynamics-wasm/src/lib.rs`
**New file**: `site/demos/hemodynamics/index.html` (with `demo.js`, `state.js` and tests)

A timeline of events (clicks on a track) and the BOLD response drawn beneath, showing the 5 s delay and the undershoot. Two events 1 s apart merge into one bump; 10 s apart they separate. A balloon panel shows flow, volume and oxygen, and a pulse panel shows the arterial pressure wave with a stiffness slider.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: linear time-invariant HRF (the balloon model adds the main nonlinearity); one homogeneous region; no venous blooming or draining veins; windkessel has no wave reflections beyond the three-element impedance. References: Buxton, Wong & Frank 1998 (https://doi.org/10.1002/mrm.1910390602), Friston et al. 2000 (https://doi.org/10.1006/nimg.2000.0630), "Windkessel effect" (https://en.wikipedia.org/wiki/Windkessel_effect), Sandrone et al. 2014 on Mosso's balance (https://doi.org/10.1093/brain/awt091).

## Reused existing code

- `Simulation` and the fixed clock from `crates/simbiguity-core/src/simulation.rs` and `crates/simbiguity-core/src/clock.rs`
- `exp` and `ln` from `crates/simbiguity-math/src/float.rs`; `DenseMatrix` from `crates/simbiguity-math/src/mat.rs` and `lu_solve` from `crates/simbiguity-math/src/linsolve.rs` for deconvolution
- The RC analogy already taught in `site/demos/rc-charging/` (the two-element windkessel is the same circuit)
- Nothing equivalent exists: no HRF, balloon or windkessel code in `crates/` (searched for hrf, bold, balloon, windkessel, hemodynamic).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `canonical_hrf_integral` | 0.8333 | ±1e-3 | required | ∫ gamma(6) − gamma(16)/6 over 0–64 s = 1 − 1/6 |
| `canonical_hrf_peaks_near_five_seconds` | 5.0 s | ±0.3 | target | |
| `canonical_hrf_undershoot` | 15.5 s | ±1.0 | target | time of the minimum |
| `balloon_rests_at_zero_bold` | 0 | ±1e-12 | required | no input: f = v = q = 1 |
| `balloon_steady_volume_follows_grubb` | 1.1385 | ±1e-3 | required | sustained f = 1.5, α = 0.32: v = f^α |
| `linear_hrf_superposes` | 0 | ±1e-12 | required | response to two events minus the sum of each |
| `windkessel_diastolic_decay` | 1.5 s | ±0.5% | required | R 1 mmHg·s/mL, C 1.5 mL/mmHg: time to fall to 1/e |
| `same_inputs_same_response` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- One brief thought: nothing for 1–2 s, a peak near 5 s, a dip near 15 s
- Two events 1 s apart (one blurred bump) against 10 s apart (two)
- A sustained block: the plateau and the slow return
- A stiff artery against a compliant one: pulse pressure doubling