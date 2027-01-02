---
title: "Two Suns on a 1 AU, e = 0.6 orbit circle each other in the exact 2π√(a³/2GM) = 258.276 days, 1/√2 of a year, with a fixed apsidal line and a barycentre that never moves"
mode: backend
createdAt: "2027-01-02T07:39:52Z"
source: manual
---

## Summary

The N-body `System` (`crates/simbiguity-orbits/src/system.rs`, integrators in `crates/simbiguity-orbits/src/integrate.rs`) is checked on the Sun with planets (`nbody_earth_sidereal_period`, perihelion precession), on a massless particle near Jupiter (`crates/simbiguity-orbits/tests/hyperbolic_flyby.rs`), on restricted three-body Trojans and on Kozai cycles of a test planet. In every one of them the orbiting object is **far lighter than what it orbits**. Nothing checks two **equal masses on an eccentric orbit**, where each body pulls the other as hard as it is pulled. That regime exercises the mutual-acceleration pair loop with both bodies moving, the reduced-mass form of Kepler's third law, and momentum conservation of the barycentre. A missing reaction force, or a sum that uses one GM where it should use two, is invisible when one mass is a thousandth of the other and obvious here: it changes the period by a factor of √2.

For two point masses GM₁ and GM₂ the relative orbit is an exact Kepler ellipse with the **total** GM (Goldstein §3.2; Murray & Dermott §2.2):

- **T = 2π √(a³ / (GM₁ + GM₂))**, whatever the eccentricity
- the relative eccentricity vector **e = (v × h)/(GM₁ + GM₂) − r̂** is constant: no apsidal precession in pure Newtonian gravity
- the barycentre moves at constant velocity (here: stays at rest)
- for equal masses each body traces an ellipse half the size of the relative one, about the barycentre

For **two Suns** (GM = 1.32712440018e20 m³/s² each, `GM_SUN`) with relative semi-major axis **1 AU** and **e = 0.6**: **T = 258.27563 d**, exactly **1/√2 of a year** (a single Sun's test particle at 1 AU takes 365.2568 d). The stars close to **0.4 AU** apart at periapsis and open to **1.6 AU**, each passing **0.2 AU** from the barycentre.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped Yoshida's fourth-order triple jump (the default `Integrator::Yoshida4`, coefficients as in `integrate.rs`) from apoapsis with 1000 steps per orbit for ten orbits: period from successive periapsis passages **−3.0e-9 relative**, final |e| 0.59999997, apsidal line turned **2.1e-6 rad** in ten orbits, barycentre drift at round-off. At 500 steps per orbit the period error was −4.8e-8, at 2000 −1.9e-10: the expected fourth-order convergence.
- **The API reaches it.** `System::new(Integrator::Yoshida4)`, `add_body(GM_SUN, pos, vel)` twice, `try_step(Seconds(dt))`, `bodies()` for positions and velocities, `barycentre()`, and `osculating_elements(BodyId(1))`, which already returns the relative orbit's elements with `central.gm + b.gm`, so a, e and `Elements::longitude_of_periapsis()` are read directly (for a planar orbit the node is undefined, so use the longitude, not ω alone).
- **Not already covered.** No test in `crates/simbiguity-orbits` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a comparable-mass binary's period, the total-mass form of Kepler's third law, a fixed apsidal line for an eccentric two-body orbit, or barycentre conservation. The Kozai plan's binary star is a fixed perturber and the test pins only the planet's eccentricity.

## Key Decisions

- **The closed form is the target.** Expected values come from T = 2π√(a³/(2GM_SUN)), not from a finer run.
- **Start at apoapsis in the barycentre frame.** Stars at ∓0.8 AU on the x axis moving along ∓y at 10 530.48 m/s (each star carries half of the relative apoapsis speed √(2GM/a · (1 − e)/(1 + e)) = 21 060.96 m/s), so the barycentre starts at rest at the origin.
- **Periapsis passages from the sign change of r·v**, interpolated within the step, as the flyby harness does.
- **Fix the integrator, not the tolerance.** If the period misses by about √2, the pair loop is applying the force to only one body.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-orbits/tests/equal_mass_binary.rs` (new)

Helper `run_twin_suns(steps_per_orbit, orbits) -> BinaryTrace`: two `GM_SUN` bodies as above, Yoshida4, dt = T/1000, ten orbits, recording periapsis passage times, the minimum separation (parabolic vertex fit through the three samples bracketing each passage), each star's minimum distance from the origin, and the final osculating elements.

- `twin_suns_one_au_apart_orbit_in_one_over_root_two_years`: mean periapsis-to-periapsis time.
- `twin_suns_close_to_a_times_one_minus_e_at_periapsis`: fitted minimum separation.
- `each_twin_sun_swings_half_as_far_from_the_barycentre`: each star's fitted minimum distance from the origin.
- `twin_suns_apsidal_line_does_not_turn`: change in `longitude_of_periapsis()` after ten orbits.
- `twin_suns_eccentricity_stays_at_point_six`: final osculating e.
- `twin_suns_barycentre_stays_put`: |`barycentre().0`| after ten orbits.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-orbits/src/integrate.rs`, `crates/simbiguity-orbits/src/system.rs`

### 3. Capability text

**File**: `crates/simbiguity-orbits/capabilities/kepler-and-two-body.toml`

Add the comparable-mass binary (total-mass Kepler law, fixed apsides, barycentre) to `description` and the new tests to `proves`.

## Reused existing code

- `System::{new, add_body, try_step, bodies, barycentre, osculating_elements}` (`crates/simbiguity-orbits/src/system.rs`), `Integrator::Yoshida4` (`crates/simbiguity-orbits/src/integrate.rs`)
- `GM_SUN`, `AU`, `DAY` (`crates/simbiguity-orbits/src/constants.rs`), `period` (`crates/simbiguity-orbits/src/kepler.rs`)
- `parabolic_periapsis` (`crates/simbiguity-orbits/tests/common/flyby.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `twin_suns_one_au_apart_orbit_in_one_over_root_two_years` | 258.27563 d | ±1e-6 relative | required | 2π√(AU³/(2 GM_SUN)); scheme check −3.0e-9 |
| `twin_suns_close_to_a_times_one_minus_e_at_periapsis` | 0.400000 AU | ±1e-5 relative | required | a(1 − e) |
| `each_twin_sun_swings_half_as_far_from_the_barycentre` | 0.200000 AU | ±1e-5 relative | required | a(1 − e)/2, both stars |
| `twin_suns_apsidal_line_does_not_turn` | 0 rad | ≤ 1e-5 rad | required | ten orbits; scheme check 2.1e-6 |
| `twin_suns_eccentricity_stays_at_point_six` | 0.600000 | ±1e-6 | required | scheme check 0.59999997 |
| `twin_suns_barycentre_stays_put` | 0 m | ≤ 1 m | required | momentum conservation |

## Scenarios to Demonstrate

- The orbits demo with two Suns on a stretched orbit: they swing round each other every 258 days instead of a year, whip past 0.4 AU apart and drift out to 1.6 AU, always exactly opposite each other across a centre that never moves.