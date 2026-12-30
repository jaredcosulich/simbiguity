---
title: "The ripple tank's sponge edges reflect less than 1% of a wave's energy"
mode: backend
createdAt: "2026-12-30T04:45:17Z"
source: manual
---

## Summary

The ripple tank's absorbing edges are supposed to swallow waves so the tank looks like a window onto open water, but nothing measures how much they reflect. The module doc in `crates/simbiguity-waves/src/tank.rs` claims the graded sponge "reflects well under a percent at the widths used here", and `build_sponge` claims `σmax = 10·c/w` "absorbs all but about a thousandth of a wave's amplitude on its round trip". No test in `tank::tests` checks either claim. The double-slit fringe test would still pass with a sponge reflecting 10%, because a reflection only adds a weak standing pattern. This plan measures the reflected energy directly and pins it below 1%.

## Key Decisions

- **Measure reflection by subtracting a reference run.** Run the same source in two tanks: the test tank with its sponge, and a reference tank enlarged on the side under test, so nothing comes back from that side within the measurement window. Probe cells in front of the sponge record `u(t)` in both. The reflected signal is the difference. The reflected energy fraction is `Σ(u_test − u_ref)² / Σ u_ref²` over the window after the incident pulse has passed the probe.
- **A pulse, not a steady drive.** A smooth line pulse (normal incidence) and a `drop_impulse` ring (every angle at once) keep the incident and reflected packets separated in time, so the ratio is clean.
- **Geometry follows the shipped tanks.** The sponge is `SPONGE_WAVELENGTHS = 5.0` wavelengths deep at 10 cells per wavelength, the `DoubleSlit` defaults. Also run a 2-wavelength sponge, to report how reflection grows as the layer thins. The exact sizes are to be confirmed at execution: the reference tank must be large enough that its own far-edge echo arrives after the window closes.
- **If reflection is over 1%, fix the sponge, never the bound.** The options are the σ profile (quadratic to cubic), `σmax`, or the damping update in `Tank::advance`. The double-slit fringe spacing test must stay green.

## Implementation

### 1. Sponge reflection tests

**New file**: `crates/simbiguity-waves/src/tank_sponge_tests.rs`, registered as `#[cfg(test)] mod tank_sponge_tests;` in `crates/simbiguity-waves/src/lib.rs` (`tank.rs` is already 884 lines)

- `sponge_reflects_under_one_percent_at_normal_incidence`: a narrow straight pulse launched toward one sponge edge, with the probe line 1.5 wavelengths in front of the sponge.
- `sponge_reflects_under_one_percent_for_a_ring`: a `drop_impulse` ring at the tank centre. The probe ring is about 1 wavelength inside the sponge on every side, so it covers oblique incidence up to the corners.
- `thin_sponge_reflects_more_than_thick`: the 2-wavelength sponge reflects more than the 5-wavelength one. This shows the measurement is sensitive.

### 2. Fix the sponge if a check is red

**File**: `crates/simbiguity-waves/src/tank.rs`

Adjust `build_sponge` or the loss term in `advance`, then correct the module doc to the measured number.

## Reused existing code

- `Tank::new`, `TankParams`, `Tank::drop_impulse`, `Tank::advance`, `Tank::field`, `Tank::cell_at` in `crates/simbiguity-waves/src/tank.rs`
- `DoubleSlit::build` for the shipped sponge width (`SPONGE_WAVELENGTHS`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sponge_reflects_under_one_percent_at_normal_incidence` | ≤ 0.01 | — | required | reflected / incident energy, 5 λ sponge, 10 cells/λ |
| `sponge_reflects_under_one_percent_for_a_ring` | ≤ 0.01 | — | target | all incidence angles at once |
| `thin_sponge_reflects_more_than_thick` | ≥ 2 | — | target | reflection ratio, 2 λ sponge / 5 λ sponge |

## Scenarios to Demonstrate

- A straight pulse entering the sponge, with the difference trace against the reference tank
- A ring from a central drop fading into all four edges
- The thin 2-wavelength sponge, where the echo is visible