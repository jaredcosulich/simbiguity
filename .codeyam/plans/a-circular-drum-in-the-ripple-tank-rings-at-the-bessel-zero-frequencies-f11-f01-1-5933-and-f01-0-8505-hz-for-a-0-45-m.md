---
title: "A circular drum in the ripple tank rings at the Bessel-zero frequencies: f11/f01 = 1.5933 and f01 = 0.8505 Hz for a 0.45 m drum"
mode: backend
createdAt: "2026-12-31T20:59:07Z"
source: manual
---

## Summary

The ripple tank (`crates/simbiguity-waves/src/tank.rs`) is checked against the fixed-edge *rectangular* membrane: `closed_tank_mode_11_matches_membrane_frequency` and its siblings in `crates/simbiguity-waves/src/tank_modes_tests.rs` pin `f_mn = (c/2)·√((m/Lx)² + (n/Ly)²)` to ±0.1%. Nothing checks a curved boundary, and a curved boundary is where a square-grid wave solver usually goes wrong. A circular drum is the textbook case. Its modes are Bessel functions, and its frequencies are the zeros `j_mn` of `J_m`, so the overtones are **not** whole-number multiples of the fundamental (Rayleigh, *The Theory of Sound*, vol. 1 §200; Morse & Ingard, *Theoretical Acoustics* §5.2): `f_mn = j_mn · c / (2π a)`. This plan builds a 0.45 m circular drum out of tank walls and shows it rings at those frequencies: `f01 = 0.85053 Hz`, `f11 = 1.35519 Hz`, `f21 = 1.81635 Hz`, `f02 = 1.95233 Hz` for `c = 1 m/s`, with the inharmonic ratio `f11/f01 = 1.59334`.

## Key Decisions

- **A circular wall, not a new solver.** `Tank::add_wall` already marks cells as walls and holds them at `u = 0` (Dirichlet). A new `Tank::add_circular_rim(cx, cy, radius)` marks every cell whose centre lies outside the circle as a wall. The leapfrog nine-point update is unchanged.
- **The ratio is the hard check, the absolute frequencies are the soft one.** A staircase boundary shifts the drum's effective radius by a fraction of a cell, and that moves every frequency by the same factor. The ratios `f11/f01` and `f02/f01` cancel that shift to first order, so they are pinned tighter and marked `required`. A drum whose overtone ratio came out 2.0 would be a harmonic string, not a drum. The absolute frequencies are `target` at ±0.5% with `h = a/90`.
- **If the staircase bias misses ±0.5%, fix the boundary, not the tolerance.** The fix is a better rim (cells marked by area fraction, or a Shortley–Weller style cut-cell weight at rim neighbours), never a wider band. The rectangular-mode tests must stay inside their existing ±0.1%.
- **Excite each family separately.** A centred `drop_impulse` excites only the axisymmetric `(0, n)` modes. An impulse at `r = 0.48a` excites `(1, n)` and `(2, n)` as well. Frequencies are read with the existing `spectral_peak_hz` from the field sampled at one off-centre probe cell. The `(1,1)` pair (cos/sin) is degenerate in the continuum. Report the split the nine-point stencil leaves on a square grid, which must be below 0.2%.

## Implementation

### 1. A circular rim

**File**: `crates/simbiguity-waves/src/tank.rs`

Add `Tank::add_circular_rim(cx, cy, radius) -> Result<(), WaveError>`. It marks the outside of a circle as wall cells, with the same zeroing `add_wall` does. It refuses a radius that does not fit in the tank (`WaveError::OutOfBounds`) or is not positive (`WaveError::InvalidParameter`). Unit tests: cell count inside the rim is within 1% of `π a²/h²`, and a radius that does not fit is refused.

### 2. Drum mode tests

**New file**: `crates/simbiguity-waves/src/tank_drum_tests.rs`, wired in `crates/simbiguity-waves/src/lib.rs` beside `tank_modes_tests`.

A 1.0 × 1.0 m closed tank, `h = 0.005 m`, `c = 1 m/s`, `C = 0.5`, rim radius `a = 0.45 m` centred. Run at least 40 periods of the lowest mode in each family, then read peaks with `spectral_peak_hz` from `tank_modes_helpers.rs` (reached through the same `#[path]` include the rectangular tests use). Tests are listed in Acceptance Values.

### 3. Demo preset

**File**: `crates/simbiguity-waves-wasm/src/lib.rs` (and the waves demo under `site/demos/waves/`)

Add a "Drum" tank preset that places the rim and an off-centre strike. Add a readout showing the measured `f11/f01` beside the Bessel value 1.593. The tank demo already draws walls, so no new rendering is needed.

## Reused existing code

- `Tank::add_wall`, `Tank::drop_impulse`, `Tank::walls`, `Tank::advance` (`crates/simbiguity-waves/src/tank.rs`)
- `spectral_peak_hz`, `closed_tank` (`crates/simbiguity-waves/src/tank_modes_helpers.rs`)
- `TankParams`, `TANK_CFL_LIMIT` (`crates/simbiguity-waves/src/tank_params.rs`)
- `closed_tank_mode_11_matches_membrane_frequency` in `crates/simbiguity-waves/src/tank_modes_tests.rs` as the pattern to follow

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `circular_drum_overtone_ratio_11_over_01` | 1.59334 | ±0.3% | required | `j11/j01 = 3.831706/2.404826` |
| `circular_drum_overtone_ratio_02_over_01` | 2.29542 | ±0.3% | required | `j02/j01 = 5.520078/2.404826` |
| `circular_drum_mode_01_frequency` | 0.85053 | ±0.5% | target | Hz; `2.404826·c/(2π·0.45)` |
| `circular_drum_mode_11_frequency` | 1.35519 | ±0.5% | target | Hz |
| `circular_drum_mode_21_frequency` | 1.81635 | ±0.5% | target | Hz |
| `circular_drum_mode_02_frequency` | 1.95233 | ±0.5% | target | Hz |
| `circular_drum_mode_11_degenerate_split` | ≤ 0.002 | — | target | relative split of the cos/sin (1,1) pair |

`closed_tank_mode_11_matches_membrane_frequency` and the other rectangular-mode tests keep their ±0.1%.

## Scenarios to Demonstrate

- The waves demo's new Drum preset struck off-centre, with the ring pattern showing a nodal diameter and the `f11/f01` readout at 1.593
- The same drum struck dead centre, ringing only the axisymmetric modes (no nodal diameters)
- The rectangular closed tank beside it, whose overtone ratio is the different value `f21/f11 = 1.473`