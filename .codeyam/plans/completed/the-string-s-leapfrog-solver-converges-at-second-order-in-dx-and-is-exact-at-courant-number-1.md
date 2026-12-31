---
title: "The string's leapfrog solver converges at second order in dx and is exact at Courant number 1"
mode: backend
createdAt: "2026-12-30T21:03:21Z"
source: manual
---

## Summary

The vibrating-string and organ-pipe demos step their 1D medium with the explicit leapfrog scheme in `Line` (`crates/simbiguity-waves/src/line.rs`). The tests check the CFL refusal, pulse speed, reflections and the fundamental at the audio grid, where the Courant number is pushed as close to 1 as possible. Nothing checks the scheme's **numerical dispersion**. For the second-order centred scheme, a standing mode with wavenumber k on spacing dx at Courant number C = c·dt/dx oscillates at ω_num = (2/dt)·asin(C·sin(k·dx/2)). Its relative frequency error is −(1 − C²)(k·dx)²/24 + O(dx⁴): **second-order convergence in dx at fixed C < 1, and exact at C = 1** (the "magic time step", Strikwerda, *Finite Difference Schemes and PDEs*, §5; Trefethen, *Finite Difference and Spectral Methods*, ch. 5). This plan pins both properties, so a string that is detuned because a demo chose a coarse grid or C < 1 is caught by a number.

## Key Decisions

- **Pure-mode initial data, frequency from zero crossings.** Initialise the line to the mode-n shape sin(nπx/L) with the matching leapfrog previous step, so only one mode rings, and measure the period from interpolated upward zero crossings at a point off the nodes over at least 20 periods. This isolates dispersion from mode mixing.
- **The observed order is the log2 ratio of errors at N = 16, 32, 64 segments at C = 0.5.** It must land near 2. The error at one resolution must also match the closed-form ω_num above, which checks the scheme itself, not just its order.
- **Ideal string only** (zero damping, zero stiffness). Stiffness changes the dispersion relation on purpose and is already covered by `stiffness_makes_high_harmonics_sharp`.

## Implementation

### 1. Dispersion tests

**New file**: `crates/simbiguity-waves/src/line_dispersion_tests.rs` (wired as a `#[cfg(test)]` module from `line.rs`, matching how `tank_sponge_tests.rs` hangs off `tank.rs`)

- `leapfrog_mode_frequency_matches_discrete_dispersion`: N = 32, C = 0.5, mode 1 and mode 4. The measured ω matches (2/dt)·asin(C·sin(k·dx/2)).
- `leapfrog_converges_at_second_order_in_dx`: errors against the exact nπc/L at N = 16, 32, 64, C = 0.5. Observed order log2(e₁₆/e₃₂) and log2(e₃₂/e₆₄).
- `leapfrog_is_exact_at_courant_one`: N = 32, C = 1. The relative error is at round-off level.

### 2. Expose the discrete frequency

**File**: `crates/simbiguity-waves/src/string.rs`

Add `WaveString::discrete_harmonic(n)` beside `harmonic(n)`, returning the leapfrog frequency for the string's grid, so the string demo can show "grid detuning: x cents" next to the ideal pitch. Unit-test that it equals `harmonic(n)` at C = 1.

## Reused existing code

- `Line`, `LineParams`, `Line::courant`, `Line::advance`, `Line::sample` from `crates/simbiguity-waves/src/line.rs`
- `WaveString::harmonic` from `crates/simbiguity-waves/src/string.rs`
- Zero-crossing interpolation pattern from `hinged_rod_pendulum_period` in `crates/simbiguity-physics/src/joints_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `leapfrog_converges_at_second_order_in_dx` | 2.0 | ±0.1 | required | observed order, C = 0.5, N = 16→32→64 |
| `leapfrog_mode_frequency_matches_discrete_dispersion` | 0 | 1e-3 | required | relative gap between measured ω and (2/dt)·asin(C·sin(k·dx/2)) |
| `leapfrog_is_exact_at_courant_one` | 0 | 1e-9 | required | relative frequency error at C = 1 |
| `leapfrog_mode_frequency_matches_discrete_dispersion` | ≥ 20 | — | target | periods timed per measurement |

## Scenarios to Demonstrate

- Waves demo string at the audio grid (C ≈ 1): the pitch readout matches n·c/2L, with grid detuning ≈ 0 cents.
- Same string on a deliberately coarse grid at C = 0.5: the readout shows the predicted flat detuning.