---
title: "Planet perihelia turn at the rates JPL measures in the n-body solar system"
mode: backend
createdAt: "2026-12-30T02:33:11Z"
source: manual
---

## Summary

The orbits engine integrates the real Solar System from JPL's J2000 elements. Its tests already pin the sidereal year, equal areas, energy drift and Pluto's resonance. None of them checks the slow turning of each orbit's perihelion that the other planets cause. That turning is the classic test of an n-body integrator, and the famous Mercury anomaly is defined against it. This plan checks the simulated secular rate of the longitude of perihelion `ϖ` for Mercury, Earth and Mars against the centennial rates already vendored in `JPL_J2000_PLANETS`, which are the fit to the JPL ephemeris. For Mercury, the general-relativity share is subtracted first, because the engine is Newtonian.

## Key Decisions

- **The reference is already in the tree.** `PlanetElementsJ2000::varpi_dot` (deg/century) is Standish & Williams' fit to the JPL ephemeris over 1800–2050. Its frame is the fixed J2000 ecliptic and equinox, so the rates are not polluted by general precession. A Newtonian n-body run should reproduce them, apart from the relativistic term.
- **Subtract GR for Mercury, explicitly.** Mercury's 1PN advance is 42.98″/century (0.01194°/cy), so its Newtonian target is `0.16048 − 0.01194 = 0.1485 °/cy`. For Earth (≈ 0.0011 °/cy) and Mars (≈ 0.0004 °/cy) the GR share is below 0.5% and is ignored. Adding a 1PN force is a separate plan and is declined here.
- **Fit a line, never difference two endpoints.** Osculating `ϖ` wobbles on synodic periods, especially for low-eccentricity Earth. Sample `osculating_elements(body).longitude_of_periapsis()` (heliocentric) every 10 days over 200 years and least-squares fit the unwrapped angle. The run length and step are to be confirmed at execution. A starting point is `dt = 0.5 d` with Yoshida4, which is ≈ 146k steps for 9 bodies and should take seconds in release.
- **±10% is a correctness tolerance, not a speed one.** Short-period residue in a 200-year fit is a few percent at most, so a miss beyond 10% means a wrong force, frame or element conversion.

## Implementation

### 1. Secular-precession acceptance test

**File**: `crates/simbiguity-orbits/tests/acceptance.rs`

Add `perihelion_precession_matches_jpl_rates`. Build `System::solar_system_j2000()`, step it for 200 years, sample `ϖ` for bodies 1 (Mercury), 3 (Earth) and 4 (Mars), and fit the slope in deg/century. Compare each slope with `Planet::record().varpi_dot`, minus the stated GR term for Mercury. If the test exceeds the default runtime budget, mark it the same way the existing multi-century tests in this file are marked.

### 2. A helper for the unwrapped linear fit (only if needed twice)

**File**: `crates/simbiguity-orbits/tests/acceptance.rs`

Keep it local to the test unless a second caller appears.

### 3. Fix whatever a red check exposes

If a rate misses, look at the heliocentric-vs-barycentric element conversion in `System::osculating_elements` and at `state_to_elements` in `crates/simbiguity-orbits/src/kepler.rs` before suspecting the integrator. Never widen the tolerance.

## Reused existing code

- `System::solar_system_j2000`, `System::osculating_elements` (`crates/simbiguity-orbits/src/presets.rs`, `crates/simbiguity-orbits/src/system.rs`)
- `Elements::longitude_of_periapsis`, `state_to_elements` in `crates/simbiguity-orbits/src/kepler.rs`
- `JPL_J2000_PLANETS` / `PlanetElementsJ2000::varpi_dot` in `crates/simbiguity-orbits/src/constants.rs`
- The step and unwrap pattern of `nbody_earth_sidereal_period` in `crates/simbiguity-orbits/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `perihelion_precession_matches_jpl_rates` | 0.1485 | ±10% | required | Mercury °/century, JPL 0.16048 minus GR 0.01194 |
| `perihelion_precession_matches_jpl_rates` | 0.3233 | ±10% | required | Earth–Moon barycentre °/century |
| `perihelion_precession_matches_jpl_rates` | 0.4439 | ±10% | required | Mars °/century |
| `perihelion_precession_matches_jpl_rates` | ≤ 60 | — | advisory | test wall time in seconds, release profile |

## Scenarios to Demonstrate

- A 200-year Solar System run with Mercury's perihelion advancing ≈ 0.30°
- Earth's noisy osculating `ϖ` with its fitted secular line
- Mars at the largest planetary-forced rate of the three