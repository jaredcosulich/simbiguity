---
title: "A trapped 1 MeV proton at L = 4 drifts round the Earth in the exact grad-B period 2πqB₀R_E²/(3LW) = 663.08 s, westward"
mode: backend
createdAt: "2027-01-02T03:09:42Z"
source: manual
---

## Summary

The aurora engine's Boris pusher (`ChargedParticle::step_boris`, `crates/simbiguity-aurora/src/boris.rs`) in the Earth dipole (`DipoleField`, `crates/simbiguity-aurora/src/dipole.rs`) is checked for gyration, E×B drift, mirror latitude, loss cone and bounce period (`crates/simbiguity-aurora/tests/acceptance.rs`). All of those are motions *along* or *around* a field line. Nothing checks the third adiabatic motion: the slow azimuthal gradient-curvature drift that carries trapped particles right round the Earth and builds the ring current. A pusher that gyrates and bounces correctly can still drift at the wrong rate if its midpoint field sampling is biased across the gyro-orbit.

For an equatorially mirroring particle (pitch angle 90°) in a dipole, the drift is pure grad-B. With B = B₀/L³ on the equator and ∇B = −3B/r, the guiding-centre drift rate is ω_d = 3 m v² L / (2 q B₀ R_E²), so the drift period is

T_d = 2π q B₀ R_E² / (3 L W),  W = ½ m v²

(Hamlin et al. 1961; Schulz & Lanzerotti 1974, §1.4; the α = 90° limit of the familiar T_d ∝ 1/(0.35 + 0.15 sin α) fit). With the engine's constants (B₀ = 3.12e-5 T, R_E = 6 371 km, proton mass 1.67262e-27 kg):

- a **1 MeV proton at L = 4** drifts round in **663.08 s**
- the same proton at **L = 3** takes **884.11 s** (T_d ∝ 1/L)
- a **2 MeV proton at L = 4** takes **331.54 s** (T_d ∝ 1/W)
- protons drift **westward** (longitude decreasing about the +z north axis), negative charges eastward

## Investigation

- **Why protons, not electrons.** The pusher is non-relativistic and the formula above is its matching non-relativistic limit. An electron's drift period is ~10⁹ gyro-periods, far too many fixed steps. A 1 MeV proton at L = 4 has gyro-period 2πm/(qB) = 0.1346 s, so one drift orbit is ~4 930 gyrations. At 40 steps per gyration that is ~200 k steps per revolution, cheap in release.
- **Finite-Larmor size.** ρ/r = 0.0116 at L = 4 and 0.0065 at L = 3 for 1 MeV, 0.0164 for 2 MeV. The guiding-centre corrections are O((ρ/r)²) ≈ 1e-4 to 3e-4, well inside the bands below. L = 6 was rejected because ρ/r = 0.026 makes the correction comparable to a tight band.
- **Launch.** `ChargedParticle::custom_at_equator` at longitude 0 with pitch π/2, `charge_over_mass = +e/m_p`, `mass_kg = m_p`. The velocity is then radial, which puts the guiding centre on the same L-shell to first order (the reasoning in the `electron_at_equator` comment).
- **Measuring the rate.** The particle's longitude wobbles by ±ρ/r about the guiding centre every gyration, so a single "back to longitude 0" crossing carries up to ~1 s of timing jitter (0.2%). The test instead takes the least-squares slope of unwrapped longitude against time over two full drift revolutions, sampled every step; the gyro wobble averages out. T_d = 2π / |slope|.
- **Values were computed** in a scratch python3 check from the constants in `crates/simbiguity-aurora/src/dipole.rs` (`EARTH_EQUATORIAL_B0_T`, `EARTH_RADIUS_M`, `ELEMENTARY_CHARGE_C`).

## Key Decisions

- **The pusher changes, not the expected value.** T_d is computed in the test from the formula. If a required row misses, check where `step_boris` samples B (the half-step position) and the Cayley rotation before touching any band.
- **Direction is part of the claim.** A drift of the right speed in the wrong sense would mean a sign error in `charge_over_mass` handling or the dipole orientation. The sign row flips the charge and expects the opposite sense.
- **No existing check loosens.** `trapped_electron_bounce_period_matches_dipole_theory`, `loss_cone_angle_matches_dipole_formula`, `boris_e_cross_b_drift_matches_e_over_b` and the `aurora_curtain_256_rays_step` budget keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-aurora/tests/drift_period.rs` (new)

Helper `measure_drift_period_s(dipole, l_shell, energy_kev, charge_sign, steps_per_gyro, revolutions) -> (period_s, sense)`: build the particle with `custom_at_equator`, step with `step_boris` at dt = T_g / `steps_per_gyro` (T_g from `gyrofrequency_rad_s` at launch), unwrap `atan2(y, x)`, fit the slope over `revolutions` revolutions.

- `proton_drift_period_at_l4_matches_grad_b_theory`: 1 MeV, L = 4, 40 steps/gyro, 2 revolutions.
- `proton_drift_period_scales_inversely_with_l`: 1 MeV, L = 3.
- `proton_drift_period_scales_inversely_with_energy`: 2 MeV, L = 4.
- `proton_drifts_west_and_negative_charge_drifts_east`: the longitude slope for +e/m_p must be negative, and its ratio to the slope for −e/m_p must be −1 (mirror symmetry of the drift under charge reversal).
- `drift_period_error_shrinks_with_finer_steps`: |error| at 20 steps/gyro vs 40 steps/gyro.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-aurora/src/boris.rs`

Check the drift-kick-drift midpoint sampling in `step_boris` and that `custom_at_equator` launches with the requested pitch and speed.

### 3. Capability text

**File**: `crates/simbiguity-aurora/capabilities/dipole-magnetic-field-and-boris-trapping.toml`

Add the equatorial drift period T_d = 2π q B₀ R_E² / (3 L W) (663.08 s for a 1 MeV proton at L = 4) to `description` and the new tests to `proves`.

## Reused existing code

- `ChargedParticle::{custom_at_equator, step_boris, gyrofrequency_rad_s, speed_m_s}` (`crates/simbiguity-aurora/src/boris.rs`)
- `DipoleField::earth`, `EARTH_EQUATORIAL_B0_T`, `EARTH_RADIUS_M`, `ELEMENTARY_CHARGE_C` (`crates/simbiguity-aurora/src/dipole.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `proton_drift_period_at_l4_matches_grad_b_theory` | 663.08 s | ±0.5% | required | 1 MeV proton, pitch 90°, L = 4; T_d = 2πqB₀R_E²/(3LW) |
| `proton_drift_period_scales_inversely_with_l` | 884.11 s | ±0.5% | required | same proton at L = 3 |
| `proton_drift_period_scales_inversely_with_energy` | 331.54 s | ±0.5% | required | 2 MeV proton at L = 4 |
| `proton_drifts_west_and_negative_charge_drifts_east` | −1.000 | ±1e-3 | required | (dλ/dt for +e) / (dλ/dt for −e) at proton mass, L = 4, 1 MeV; the +e slope must itself be negative (westward) |
| `drift_period_error_shrinks_with_finer_steps` | 1.0 | ≤ 1.0 | target | error(40 steps/gyro) / error(20 steps/gyro); must not grow |

## Scenarios to Demonstrate

- The aurora demo's trapped-particle view with a 1 MeV proton on L = 4: the proton gyrating, bouncing at the equator, and creeping westward round the Earth, with a readout of the measured drift period beside the 663 s theory value