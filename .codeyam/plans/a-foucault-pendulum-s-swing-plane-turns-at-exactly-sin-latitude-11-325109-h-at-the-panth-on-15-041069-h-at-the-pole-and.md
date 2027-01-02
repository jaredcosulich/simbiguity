---
title: "A Foucault pendulum's swing plane turns at exactly Ω·sin(latitude): 11.325109°/h at the Panthéon, 15.041069°/h at the pole, and not at all on the equator"
mode: backend
createdAt: "2027-01-02T12:18:48Z"
source: manual
---

## Summary

simbiguity has pendulums (the hinged rod in `crates/simbiguity-physics/src/pendulum_tests.rs`, the double pendulum, the clock escapement) but nothing that swings on a rotating Earth, and no source in the workspace mentions Foucault. Add a Foucault pendulum: a full (nonlinear) spherical pendulum integrated in the Earth-fixed rotating frame, with the Coriolis and centrifugal terms from the Earth's rotation vector at a chosen latitude. The classic result is exact: the swing plane turns clockwise (northern hemisphere) at **Ω·sin φ**. With Ω = 7.2921159e-5 rad/s (the value `OMEGA_EARTH` already uses in `crates/simbiguity-hurricanes/src/balance.rs`), that is **11.325109°/h** at the Panthéon in Paris (φ = 48.8462°N, one full turn in 31.78777 h), **15.041069°/h** at the pole (one turn per sidereal day, 23.934469 h) and **0** on the equator (Foucault 1851; Goldstein, *Classical Mechanics*, §4.10).

## Key Decisions

- **Rotating frame, not inertial.** Integrating in the inertial frame would make the fixed swing plane trivially true; the point is that the rotating-frame equations (Coriolis + centrifugal) reproduce the precession without being told about it.
- **Fixed-step RK4 on the constrained spherical coordinates (θ from vertical, azimuth ψ)**, so the string-length constraint holds exactly and the test is fast: the Panthéon pendulum (L = 67 m, g = 9.80665 m/s², T₀ = 16.42317 s) at dt = 5 ms is 720 000 steps per simulated hour.
- **Start from rest in the rotating frame.** The exact linearised solution is then `x + iy = e^{−iΩz t}(c₁e^{iω′t} + c₂e^{−iω′t})` with `ω′ = √(ω₀² + Ωz²)`, a slightly elliptic orbit whose minor/major ratio is exactly `Ωz/ω′` (1.43514e-4 at Paris). That gives a second exact number to pin.
- **Small amplitude for the required rows.** A finite ellipse adds Airy's spherical-pendulum precession `(3/8)ω₀ab/L²`. At a = 0.1 m that is below 1e-6 of Ωz; at Foucault's 3 m swing it is about 0.08%, so the 3 m row is a target with a 0.2% tolerance.
- Keep it in `simbiguity-physics` as its own module with its own local constant. It must not depend on `simbiguity-hurricanes`.

## Implementation

### 1. Foucault pendulum module

**New file**: `crates/simbiguity-physics/src/foucault.rs`

`FoucaultPendulum { length, gravity, latitude_rad, omega_earth }` with `new(..) -> Result<_, PhysicsError>` (reject non-finite values, length ≤ 0, |latitude| > 90°), `release(amplitude_m, azimuth_rad)` starting from rest in the Earth frame, `step(dt)` (RK4), and readouts: `bob_position()`, `swing_plane_azimuth()` (the azimuth of the latest turning point, unwrapped), `ellipse_axis_ratio()`, `elapsed()`. Add `pub fn foucault_precession_rate(latitude_rad, omega) -> f64 = omega * sin(latitude)`.

### 2. Register the module

**File**: `crates/simbiguity-physics/src/lib.rs`

Add `pub mod foucault;` and re-export the type and the rate helper.

### 3. Acceptance tests

**New file**: `crates/simbiguity-physics/tests/foucault.rs`

Each test carries a `///` description comment. Measure the swing-plane azimuth at turning points over one simulated hour and fit the rate.

## Reused existing code

- `PhysicsError` from `crates/simbiguity-physics/src/error.rs`
- Local test style from `crates/simbiguity-physics/src/pendulum_tests.rs` (period extraction by turning points)
- `OMEGA_EARTH` value from `crates/simbiguity-hurricanes/src/balance.rs`: copied as a local constant, not imported.
- Nothing equivalent exists: `grep -ri foucault crates` is empty.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pantheon_small_swing_precesses_at_omega_sin_latitude` | 11.325109 | ±1e-5 relative | required | °/h, L = 67 m, a = 0.1 m, φ = 48.8462° |
| `polar_pendulum_turns_once_per_sidereal_day` | 15.041069 | ±1e-5 relative | required | °/h at φ = 90° |
| `equatorial_pendulum_does_not_precess` | 0 | ±1e-6 | required | °/h at φ = 0 |
| `southern_hemisphere_precesses_the_other_way` | -11.325109 | ±1e-5 relative | required | φ = −48.8462° |
| `released_from_rest_traces_an_ellipse_of_ratio_omega_z_over_omega_prime` | 1.43514e-4 | ±1% | required | minor/major, Paris |
| `foucault_3m_swing_precesses_at_pantheon_rate` | 11.325109 | ±0.2% | target | a = 3 m, Airy precession included |
| `foucault_one_hour_runs_fast` | ≤ 0.5 s | — | advisory | release build, 720 000 RK4 steps |

## Scenarios to Demonstrate

- Panthéon pendulum over one hour: swing plane turned 11.33°
- The same pendulum at the pole, the equator, and 48.85°S
- Large 3 m swing vs a 0.1 m swing (Airy's correction visible as a tiny extra rate)