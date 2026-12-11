---
title: "Bioelectric engine: EEG, MEG and ECG from current dipoles in a body, and why the inverse problem has no unique answer"
mode: ui
createdAt: "2026-12-10T13:23:37Z"
source: manual
---

## Summary

A new engine, `simbiguity-bioelectric`, computes what electrodes and magnetometers outside a body see when currents flow inside it. Current dipoles sit in a conducting medium (infinite, a sphere, or nested spherical shells for brain, skull and scalp), and the engine gives scalp potentials (EEG), magnetic fields outside the head (MEG, by the Sarvas formula), and limb-lead voltages for the heart (ECG and Einthoven's triangle). It also exposes the lead field and the inverse problem, including its core truth: Helmholtz showed in 1853 that readings outside a conductor never uniquely fix the sources inside. That is the most "ambiguity house" fact in neuroscience, and it is what Meta FAIR's Universal Brain Model works around by learning from 113,000 hours of data. House consumers, from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`: "Three leads of a heart", "The silent source" and "A letter from Jena".

## Key Decisions

- **A calculator engine, like optics.** Given sources and a conductor, it returns fields. It holds no time state, so it is listed in `NOT_STEPPED` with that reason. Time-varying sources come from the caller (for example `simbiguity-neurons` currents, passed as plain numbers by game code).
- **Forward models, in order of realism:**
  - dipole in an infinite homogeneous conductor, V = p·r̂ / (4πσr²)
  - dipole in a homogeneous sphere (closed form)
  - dipole in concentric shells (brain, CSF, skull, scalp) by the Legendre series, truncated by a stated tolerance
  - MEG by Sarvas (1987), which shows why a radial dipole, or any dipole at the centre, is invisible outside a sphere
- **Heart as a single rotating dipole in a torso conductor**, with limb leads I, II, III and augmented leads, and lead-swap mistakes as a first-class operation.
- **Lead field matrix and inverse:** minimum-norm and weighted minimum-norm estimates, and an explicit null-space function that returns a non-zero source invisible to every sensor. This makes non-uniqueness something a learner can hold.
- **Units:** A·m for dipole moment (nA·m typical), S/m for conductivity, metres, volts and teslas. Default conductivities are cited (scalp and brain 0.33 S/m, skull about 1/40–1/80 of that).
- **Reference choice is explicit:** single electrode, linked ears or average reference, since an EEG voltage means nothing without one.
- **Errors:** `BioelectricError` for sources outside the conductor, sensors inside it, non-positive conductivities, or mismatched shell radii.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-bioelectric/src/lib.rs`
**New file**: `crates/simbiguity-bioelectric/src/dipole.rs`
**New file**: `crates/simbiguity-bioelectric/src/sphere.rs` — homogeneous and multi-shell potentials
**New file**: `crates/simbiguity-bioelectric/src/meg.rs` — Sarvas field
**New file**: `crates/simbiguity-bioelectric/src/heart.rs` — torso, limb leads, Einthoven, axis
**New file**: `crates/simbiguity-bioelectric/src/leadfield.rs` — lead field, references, minimum norm, null space
**New file**: `crates/simbiguity-bioelectric/src/montage.rs` — a cited 10–20 electrode layout on the sphere
**New file**: `crates/simbiguity-bioelectric/src/error.rs`
**New file**: `crates/simbiguity-bioelectric/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs` (`LAYER_TABLE` as `Layer::Engine`; `NOT_STEPPED` with the reason "a calculator: fields from given sources")
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

### 3. Bridge and demo

**New file**: `crates/simbiguity-bioelectric-wasm/src/lib.rs`
**New file**: `site/demos/bioelectric/index.html` (with `demo.js`, `state.js` and tests)

Three views. A head: drag a dipole, rotate it, and watch the scalp map and the MEG map; point it radially and watch the MEG map go blank. A heart: rotate the heart's axis and see leads I, II and III, and swap two arm leads to see what a mislabelled recording looks like. The silent source: add the null-space source to any configuration, and every sensor reading stays exactly the same.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: quasi-static (no wave propagation), piecewise homogeneous isotropic conductors, spherical heads, point dipoles. References: Sarvas 1987 (https://doi.org/10.1088/0031-9155/32/1/004), Malmivuo & Plonsey, *Bioelectromagnetism* (open online, https://www.bem.fi/book/), "Einthoven's triangle" (https://en.wikipedia.org/wiki/Einthoven%27s_triangle), Helmholtz 1853 on the inverse problem (via Malmivuo & Plonsey ch. 7).

## Reused existing code

- `Vec3` from `crates/simbiguity-math/src/vec.rs`, `DenseMatrix` and `lu_solve` from `crates/simbiguity-math/src/linsolve.rs`
- `sqrt`, `sin_cos` from `crates/simbiguity-math/src/float.rs`
- Calculator-engine precedent: `crates/simbiguity-optics/src/lib.rs` and its `NOT_STEPPED` entry in `xtask/src/architecture_tests.rs`
- Nothing equivalent exists: no volume-conductor, dipole-field or lead-field code in `crates/` (searched for dipole, eeg, sarvas, lead field, einthoven). Circuits' MNA solves networks, not continuous conductors.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dipole_in_infinite_medium` | 0.4921 µV | ±0.1% | required | 10 nA·m, σ 0.33 S/m, 7 cm along the axis |
| `central_dipole_surface_is_three_times_infinite` | 3.0 | ±1e-9 | required | ratio of sphere-surface to infinite-medium potential |
| `equal_shells_match_one_sphere` | 0 | ±1e-6 relative | required | four shells with one conductivity equal the homogeneous sphere |
| `radial_dipole_is_invisible_to_meg` | 0 T | ≤ 1e-12 relative | required | Sarvas field over a tangential dipole's field |
| `central_dipole_is_invisible_to_meg` | 0 T | ≤ 1e-12 relative | required | any orientation at the centre |
| `einthoven_law` | 0 | ±1e-12 | required | I + III − II for any heart axis |
| `arm_swap_inverts_lead_one` | −1 | exact | required | ratio of Lead I after swapping LA and RA |
| `null_space_source_is_silent` | ≤ 1e-9 | — | required | sensor readings of a unit-norm null-space source, 32 electrodes |
| `min_norm_finds_a_shallow_source` | ≤ 10 mm | — | target | localisation error, one shallow tangential dipole, no noise |

## Scenarios to Demonstrate

- One dipole under the scalp: the two-pole scalp map, then rotated radial: EEG still sees it, MEG does not
- A heart rotating from left axis to right axis, leads I, II and III changing sign in turn
- A mislabelled ECG caught by Einthoven's law
- Two different hidden arrangements in the glass globe with identical readings