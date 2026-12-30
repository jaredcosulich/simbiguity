---
title: "Trapped aurora electrons bounce with the dipole-theory period and the Boris pusher turns and drifts exactly"
mode: backend
createdAt: "2026-12-30T11:07:40Z"
source: manual
---

## Summary

An electron trapped in Earth's magnetic field should bounce between its northern and southern mirror points with the period dipole theory gives. That is about 2.6 s for a 5 keV electron on L = 4.5 with a 35° equatorial pitch angle. In a uniform field, the Boris pusher should also turn it by exactly `2·atan(ωΔt/2)` per step and drift it at exactly `E/B`. The aurora engine's tests check energy and the magnetic moment, but not the motion itself: no period, mirror latitude, gyration phase or drift speed. This plan adds those checks against the classic formulas.

## Investigation

- `crates/simbiguity-aurora/src/boris.rs`: `ChargedParticle::step_boris` (dipole field at the half-step position) and `step_boris_with_fields` (uniform E and B). `trace_mirror_or_precipitate` stops at the first sign change of `v_parallel` and returns `TrajectoryOutcome::Mirrored { max_lat_rad, .. }`. `gyrofrequency_rad_s` and `pitch_angle_rad` already exist.
- `crates/simbiguity-aurora/src/dipole.rs`: `DipoleField::earth`, `mirror_latitude_rad(pitch_eq_rad)` and `loss_cone_angle_rad`.
- `crates/simbiguity-aurora/tests/acceptance.rs`: `boris_integrator_conserves_kinetic_energy` (energy ≤ 1e-10, μ ≤ 1e-3) and `loss_cone_angle_matches_dipole_formula`. Nothing times a bounce, compares the traced mirror latitude with `mirror_latitude_rad`, or checks gyration phase or E×B drift.

## Key Decisions

- **References.** The bounce period uses `T_b = (4 L R_E / v)·(1.3802 − 0.3198 (y + √y))` with `y = sin α_eq` (Hamlin et al. 1961; Schulz & Lanzerotti 1974). That fit is within about 0.5% of the exact integral, so the test tolerance is 1.5%. The Boris rotation angle `2·atan(ωΔt/2)` and the E×B drift `v_d = E×B/B²` are exact properties of the algorithm, so they are checked to round-off.
- **Non-relativistic on purpose.** The pusher is non-relativistic and 5 keV gives γ ≈ 1.01. The reference uses the same non-relativistic speed, so the comparison is consistent. Relativity was declined before and stays out.
- **Measure, do not redefine.** The bounce period is the time between successive northward equatorial crossings, taken from the traced trajectory with the existing `phase_per_step` adaptive steps. The test does not add a new period helper to the library.

## Implementation

### 1. Uniform-field checks

**File**: `crates/simbiguity-aurora/tests/acceptance.rs`

Add `boris_uniform_field_turns_by_two_atan_half_omega_dt`. With B along z, E = 0 and ωΔt = 0.3, the angle of v⊥ advances by `2·atan(0.15)` per step. Add `boris_e_cross_b_drift_matches_e_over_b`. With E along x, the guiding-centre displacement over 50 numerical gyroperiods ÷ elapsed time equals `E×B/B²`. Use `step_boris_with_fields`.

### 2. Mirror latitude matches the dipole formula

**File**: `crates/simbiguity-aurora/tests/acceptance.rs`

Add `traced_mirror_latitude_matches_dipole_formula`: `trace_mirror_or_precipitate` from the equator at pitch angles 30°, 45° and 60° on L = 4.5. `max_lat_rad` must be within 0.2° of `DipoleField::mirror_latitude_rad`.

### 3. Bounce period

**File**: `crates/simbiguity-aurora/tests/acceptance.rs`

Add `trapped_electron_bounce_period_matches_dipole_theory`. Step a 5 keV electron with `step_boris` at `dt = 0.12/ω`, recomputed each step. Record times of northward equatorial crossings (z changes sign while v_z > 0) over three bounces and average the spacing. Repeat for pitch angles 35° and 60°. If a check fails, report the measured value against the reference and fix the pusher only when the miss is outside the formula's own error. A miss inside that error is a reference-precision question, so report it and do not widen the tolerance.

## Reused existing code

- `ChargedParticle::electron_at_equator`, `ChargedParticle::step_boris`, `ChargedParticle::step_boris_with_fields`, `ChargedParticle::trace_mirror_or_precipitate`, `ChargedParticle::gyrofrequency_rad_s` in `crates/simbiguity-aurora/src/boris.rs`
- `DipoleField::earth`, `DipoleField::mirror_latitude_rad` in `crates/simbiguity-aurora/src/dipole.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `boris_uniform_field_turns_by_two_atan_half_omega_dt` | 0.29777 rad | ±1e-12 | required | 2·atan(0.15) per step |
| `boris_e_cross_b_drift_matches_e_over_b` | 1.0 | ±1e-9 | required | measured drift ÷ E/B |
| `traced_mirror_latitude_matches_dipole_formula` | 0 deg | ±0.2 deg | target | traced minus analytic mirror latitude |
| `trapped_electron_bounce_period_matches_dipole_theory` | 2.61 s | ±1.5% | target | 5 keV, L = 4.5, α_eq = 35° |
| `trapped_electron_bounce_period_matches_dipole_theory` | 1.0 | ±1.5% | target | ratio to formula at α_eq = 60° |

## Scenarios to Demonstrate

- One trapped electron's bounce timeline beside the formula period
- A pitch-angle sweep showing traced and analytic mirror latitudes