---
title: "A 10 km/s Jupiter flyby at 5 R_J turns by the exact hyperbola angle 2·asin(1/e) = 103.22° in the N-body integrator"
mode: backend
createdAt: "2027-01-02T03:09:29Z"
source: manual
---

## Summary

The orbits engine's N-body `System` (`crates/simbiguity-orbits/src/system.rs`, integrators in `crates/simbiguity-orbits/src/integrate.rs`) is checked on bound orbits only: Kepler's third law, equal areas, Hohmann arrival, Trojans, Kozai cycles and perihelion precession (`crates/simbiguity-orbits/tests/`). The only unbound check is `propagate_universal_elliptic_and_hyperbolic` (`crates/simbiguity-orbits/src/tests.rs`). It runs the analytic universal-variable propagator, not the integrator, and it only asserts the call succeeds. Nothing checks that the stepped integrator gets a gravity-assist flyby right, though that is the whole of how Voyager, Cassini and every "slingshot" demo work.

A test particle passing a point mass μ with speed at infinity v∞ and periapsis r_p follows a hyperbola with

e = 1 + r_p v∞² / μ,  deflection δ = 2 asin(1/e),  periapsis speed v_p = √(v∞² + 2μ/r_p)

(Bate, Mueller & White, *Fundamentals of Astrodynamics*, §1.8 and §8.3; Curtis, *Orbital Mechanics for Engineering Students*, §2.9). For a Jupiter flyby (μ = `GM_JUPITER` = 1.2671276e17 m³/s²) at v∞ = 10 km/s and r_p = 5 R_J = 3.49555e8 m:

- e = **1.275864**, and the asymptotic deflection is **δ = 103.2164°**
- periapsis speed **v_p = 28 722.72 m/s**
- impact parameter b = r_p √(1 + 2μ/(r_p v∞²)) = 14.361 R_J
- the heliocentric speed change such a flyby can give is 2v∞/e = 15.68 km/s

## Investigation

- **Values** were computed in a scratch python3 check from `GM_JUPITER` and `RADIUS_JUPITER` in `crates/simbiguity-orbits/src/constants.rs`.
- **Finite start radius.** A run cannot start at infinity. The test launches on the exact inbound hyperbola at r₀ = 100 r_p and stops at r₀ outbound. On the conic, true anomaly ν₀ = acos((p/r₀ − 1)/e) with p = (μ/v∞²)(e² − 1). The velocity turns by 2(ν₀ − γ₀) between the two points, where tan γ₀ = e sin ν₀ / (1 + e cos ν₀). That is **103.1608°** at r₀ = 100 r_p, 0.056° short of the asymptotic δ. The test computes both from the formulas and asserts the finite-radius turn, so no "far enough away" approximation enters the band.
- **Launch state.** Perifocal position r₀(cos ν, sin ν, 0) and velocity √(μ/p)(−sin ν, e + cos ν, 0) at ν = −ν₀, with the planet a single `add_body` at the origin at rest and the particle added by `add_test_particle`. The speed there is 10 356.16 m/s.
- **Cost.** The flight from −ν₀ to +ν₀ takes about 2r₀/v∞ ≈ 7.0e6 s. At dt = 20 s that is ~350 k Yoshida-4 steps for one body and one particle. The step near periapsis is 20 s × 28.7 km/s = 574 km, ~0.16% of r_p, so a fourth-order method resolves it well. The periapsis distance comes from a parabola through the three samples around the minimum of |r|.
- **`osculating_elements` refuses e ≥ 1** (`crates/simbiguity-orbits/src/kepler.rs`, the `e >= 1.0` branch). The test computes e, r_p and the turn from the particle's state directly and does not depend on it.

## Key Decisions

- **The integrator changes, not the expected value.** Every expected number is computed in the test from the conic formulas. If a required row misses, check how `System` applies body gravity to test particles and the Yoshida triple-jump coefficients before touching a band.
- **Periapsis, speed and turn are separate rows.** A wrong periapsis with a right turn angle, or the reverse, points at different bugs: the force law's magnitude against its direction.
- **No existing check loosens.** `hohmann_earth_to_mars_dv`, `each_nbody_integrator_converges_at_its_order`, `yoshida_energy_drift_solar_system` and the `orbits_1000_particles_step` budget keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-orbits/tests/hyperbolic_flyby.rs` (new)

Helper `run_jupiter_flyby(integrator, dt_s) -> FlybyTrace` that records the particle's minimum distance, the speed at that minimum, and the inbound and outbound velocity vectors at r₀.

- `flyby_periapsis_is_five_jupiter_radii`: fitted r_min / r_p.
- `flyby_periapsis_speed_matches_vis_viva`: speed at r_min against √(v∞² + 2μ/r_p).
- `flyby_turns_the_velocity_by_the_conic_angle`: the angle between inbound and outbound velocity at r₀, against 2(ν₀ − γ₀).
- `flyby_returns_at_its_inbound_speed`: outbound speed at r₀ / inbound speed at r₀.
- `flyby_turn_error_shrinks_at_fourth_order`: the turn-angle error at dt = 80 s divided by the error at dt = 40 s.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-orbits/src/system.rs`, `crates/simbiguity-orbits/src/integrate.rs`

Check the test-particle acceleration (μ r / |r|³ from every body) and the Yoshida-4 substep weights.

### 3. Capability text

**File**: `crates/simbiguity-orbits/capabilities/symplectic-nbody.toml`

Add the hyperbolic flyby check (δ = 2 asin(1/e) = 103.22° for a 10 km/s Jupiter flyby at 5 R_J) to `description` and the new tests to `proves`.

## Reused existing code

- `System::{new, add_body, add_test_particle, test_particle, try_step}`, `Integrator::Yoshida4` (`crates/simbiguity-orbits/src/system.rs`, `crates/simbiguity-orbits/src/integrate.rs`)
- `GM_JUPITER`, `RADIUS_JUPITER` (`crates/simbiguity-orbits/src/constants.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flyby_periapsis_is_five_jupiter_radii` | 1.00000 | ±1e-5 | required | r_min / r_p, r_p = 5 R_J = 3.49555e8 m, Yoshida-4 at dt = 20 s |
| `flyby_periapsis_speed_matches_vis_viva` | 28722.72 m/s | ±1e-5 relative | required | √(v∞² + 2μ/r_p) |
| `flyby_turns_the_velocity_by_the_conic_angle` | 103.1608° | ±0.001° | required | 2(ν₀ − γ₀) at r₀ = 100 r_p; the asymptotic δ = 2 asin(1/e) = 103.2164° |
| `flyby_returns_at_its_inbound_speed` | 1.0 | ±1e-8 | required | outbound / inbound speed at r₀ (energy conservation through periapsis) |
| `flyby_turn_error_shrinks_at_fourth_order` | 16 | ≥ 8 | target | error(dt = 80 s) / error(dt = 40 s); fourth order gives 2⁴ |

## Scenarios to Demonstrate

- The orbits demo with a probe swinging past Jupiter at 10 km/s and 5 Jupiter radii: the hyperbolic path, its two asymptotes, and a readout of the measured turn beside 2 asin(1/e) = 103.2°