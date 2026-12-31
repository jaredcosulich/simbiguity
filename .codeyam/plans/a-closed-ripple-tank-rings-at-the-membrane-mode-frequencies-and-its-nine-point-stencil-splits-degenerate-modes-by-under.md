---
title: "A closed ripple tank rings at the membrane mode frequencies and its nine-point stencil splits degenerate modes by under 0.05%"
mode: backend
createdAt: "2026-12-31T07:42:20Z"
source: manual
---

## Summary

The ripple tank (`crates/simbiguity-waves/src/tank.rs`) solves the 2D wave equation `∂²u/∂t² = c²∇²u` with leapfrog and a **nine-point isotropic Laplacian**. Its module docs explain why: the five-point stencil lets waves run faster along the diagonals and stretches Young's fringes by ~6%, while the nine-point stencil's leading error "is the same in every direction". Today two things are tested. `double_slit_fringe_spacing` checks fringe spacing, and `crates/simbiguity-waves/src/tank_sponge_tests.rs` checks that the sponge absorbs. Neither checks that the stencil is isotropic, and nothing checks the tank's own standing waves. A closed rectangular tank of water has exact normal modes, `f_mn = (c/2)·sqrt((m/Lx)² + (n/Ly)²)` (Rayleigh, *The Theory of Sound*, vol. 1 §194, the rectangular membrane; Morse & Ingard, *Theoretical Acoustics*, 1968, §9.2). In a **square** tank, the modes `(7,1)` and `(5,5)` share one continuum frequency, because `7² + 1² = 5² + 5² = 50`. Their wavevectors point in different directions, so the gap between their two frequencies on the grid measures the stencil's anisotropy directly. This plan adds both checks.

## Investigation

- `TankParams { width, height, spacing, wave_speed, dt, absorbing_width }`: `absorbing_width = 0.0` makes the border a reflecting wall (`crates/simbiguity-waves/src/tank_params.rs`). Wall cells hold `u = 0` (a Dirichlet boundary), so the continuum comparison is the fixed-edge membrane. The first implementation step confirms which cell rows are held at zero, so the effective `Lx`, `Ly` (likely `(nx − 1)·h`) is read from the code, not guessed.
- `drop_impulse` (raised-cosine bump, from rest) exists. There is no public field setter. Exciting one pure mode needs a crate-private test helper, `Tank::set_field_for_test` or a `#[cfg(test)]` seam, that sets `cur` and `prev` from a mode shape.
- The discrete dispersion relation of this scheme is exact and closed-form. The nine-point eigenvalue for `sin(kx·x)·sin(ky·y)` is `h²λ = ⅔(2cos a + 2cos b) + ⅙·4·cos a·cos b − 10/3` (a = kx·h, b = ky·h), and leapfrog gives `sin²(ω·dt/2) = −C²·h²λ/4`. Worked numbers at `c = 1 m/s`, `h = 0.01 m`, `C = 0.5`:
  - 1.0 × 0.8 m tank: `f_11 = 0.80039 Hz` (discrete 0.80033), `f_21 = 1.17925` (1.17905), `f_32 = 1.95256` (1.95164). Relative discrete error ≤ 4.7e-4.
  - 0.35 m square, ~9.9 cells per wavelength: the continuum `f = 10.1015 Hz`. Nine-point: `f_71 = 9.9737`, `f_55 = 9.9747`, a split of **0.010%**. The five-point stencil would split them by **0.777%**.

## Key Decisions

- **Two layers of truth.** (1) The continuum `f_mn` is a genuine analytic answer, so it is `required` within a tolerance the dispersion error allows. (2) The scheme's own discrete dispersion relation is checked to 1e-4. That shows the code implements the stencil it documents, and a wrong coefficient shows up immediately.
- **Measure frequency by projection.** Project the field on the mode shape every step, then fit the period from zero crossings over ≥ 100 periods. That gives better than 1e-5 relative resolution, with no FFT dependency.
- **Broadband check too.** One `drop_impulse` run in the 1.0 × 0.8 m tank must show spectral peaks (from the mode projections) at the first modes. A real excitation, not only an exact eigenvector, rings at the right notes.
- **Anisotropy as a degenerate-pair split**, not a ring-front timing. A front's arrival cannot be timed to 0.01%. A frequency split can.
- The leapfrog scheme has no damping, so the tests also hold the discrete energy of a closed tank constant. This guards against a sponge leaking in when `absorbing_width = 0`.

## Implementation

### 1. Mode helpers

**File**: `crates/simbiguity-waves/src/tank_modes_tests.rs` (new test module, declared in `crates/simbiguity-waves/src/lib.rs` beside the existing `crates/simbiguity-waves/src/tank_sponge_tests.rs` module)

`continuum_mode_hz(m, n, lx, ly, c)`, `discrete_mode_hz(m, n, h, dt, c, lx, ly)`, `excite_mode(&mut Tank, m, n)`, `measure_mode_hz(&mut Tank, m, n, periods)`.

### 2. Tests

- `closed_tank_mode_11_matches_membrane_frequency`, `closed_tank_mode_21_matches_membrane_frequency`, `closed_tank_mode_32_matches_membrane_frequency`: modes (1,1), (2,1), (3,2) of the 1.0 × 0.8 m tank.
- `closed_tank_mode_32_matches_discrete_dispersion`: the same three modes against `discrete_mode_hz`.
- `nine_point_stencil_splits_degenerate_modes_by_under_0_05_percent`: (7,1) vs (5,5) in the 0.35 m square.
- `dropped_ripple_excites_the_lowest_mode`: projection spectra of an off-centre drop peak at `f_11` (and at `f_21`).
- `closed_tank_keeps_its_discrete_energy`: the discrete leapfrog energy drifts ≤ 1e-9 relative over 10⁴ steps.

### 3. Capability

**File**: `crates/simbiguity-waves/capabilities/` (ripple-tank capability TOML). Add the Rayleigh / Morse & Ingard references and list the tests in `proves`.

## Reused existing code

- `Tank`, `TankParams`, `drop_impulse`, `advance`, `field`, `walls` from `crates/simbiguity-waves/src/tank.rs` and `tank_params.rs`
- `TANK_CFL_LIMIT` from `crates/simbiguity-waves/src/tank_params.rs`
- The test-module layout of `crates/simbiguity-waves/src/tank_tests.rs` and `crates/simbiguity-waves/src/line_dispersion_tests.rs`, whose `leapfrog_mode_frequency_matches_discrete_dispersion` is the 1D analogue

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `closed_tank_mode_11_matches_membrane_frequency` | 0.80039 | ±0.1% | required | Hz; `f_mn = (c/2)·sqrt((m/Lx)²+(n/Ly)²)` (Rayleigh vol. 1 §194); 1.0 × 0.8 m, c = 1, h = 0.01, C = 0.5 |
| `closed_tank_mode_21_matches_membrane_frequency` | 1.17925 | ±0.1% | required | Hz |
| `closed_tank_mode_32_matches_membrane_frequency` | 1.95256 | ±0.1% | required | Hz |
| `closed_tank_mode_32_matches_discrete_dispersion` | 1.95164 | ±1e-4 relative | required | Hz; nine-point + leapfrog dispersion relation (the (1,1) 0.80033 and (2,1) 1.17905 Hz are asserted in the same test) |
| `nine_point_stencil_splits_degenerate_modes_by_under_0_05_percent` | ≤ 0.05 | — | required | % split of (7,1) vs (5,5), 0.35 m square, ~9.9 cells/λ; theory 0.010%, five-point would be 0.777% |
| `dropped_ripple_excites_the_lowest_mode` | 0.80039 | ±0.5% | target | Hz; projection-spectrum peak after a broadband drop |
| `closed_tank_keeps_its_discrete_energy` | 0 | ≤ 1e-9 | required | relative leapfrog energy drift over 10⁴ steps, absorbing_width = 0 |

The existing `double_slit_fringe_spacing` and sponge-reflection tests keep their tolerances unchanged.

## Scenarios to Demonstrate

- The ripple-tank demo with the sponge off and a single drop: the closed tank settles into standing-wave patterns, and a readout lists the measured lowest mode frequencies beside `f_mn`.
- A square tank showing the (7,1) and (5,5) patterns side by side, ringing at the same pitch.