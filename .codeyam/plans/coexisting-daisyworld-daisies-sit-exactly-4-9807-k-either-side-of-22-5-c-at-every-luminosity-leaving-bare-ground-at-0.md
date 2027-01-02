---
title: "Coexisting Daisyworld daisies sit exactly 4.9807 K either side of 22.5 °C at every luminosity, leaving bare ground at γ/β = 0.326443, and the planet cools from 23.223 °C to 21.043 °C as its sun brightens"
mode: backend
createdAt: "2027-01-02T06:08:01Z"
source: manual
---

## Summary

The Daisyworld model (`crates/simbiguity-life/src/daisyworld.rs`) is checked for its bare-planet temperature, its growth parabola, and, in `daisies_hold_temperature_steady` (`crates/simbiguity-life/src/tests.rs`), for holding planetary temperature **within 5 K** across the black-and-white coexistence band. That band check would still pass with a wrong insulation term, a swapped albedo, or an equilibrium that drifts with luminosity.

Watson & Lovelock's model has an exact coexistence steady state. With both species present and no mutation, each obeys x·β(T_i) = γ. So β(T_b) = β(T_w), and on the symmetric parabola **T_b + T_w = 2·T_opt**. The local-temperature law T_i⁴ = T_e⁴ + q′(A_p − A_i) gives **T_b⁴ − T_w⁴ = q′(A_w − A_b)**. Those two equations fix both daisy temperatures **independent of luminosity**. Then the bare fertile fraction is **x = γ/β(T_b)**, also independent of luminosity.

For the classic planet (`Daisyworld::classic()`: A_b = 0.25, A_w = 0.75, A_g = 0.5, q′ = 2.06e9 K⁴, T_opt = 22.5 °C, half-width 17.5 °C, γ = 0.3, S = 917 W/m², p = 1):

- T_b − T_opt = T_opt − T_w = d with 8T_opt³d + 8T_opt·d³ = q′/2, so **d = 4.98070 K**: T_b = **27.4807 °C**, T_w = **17.5193 °C**
- β = 1 − (d/17.5)² = 0.918996, so bare ground **x = 0.326443** at every coexisting luminosity
- The two linear relations T_e⁴ = S·L·(1 − A_p)/σ and T_e⁴ = T_b⁴ − q′(A_p − A_b) then give the planet:

| L | black cover | white cover | planet T_e (°C) |
|---|---|---|---|
| 0.9 | 0.396970 | 0.276587 | **23.2230** |
| 1.0 | 0.275474 | 0.398083 | **22.0138** |
| 1.1 | 0.178962 | 0.494595 | **21.0426** |

The planet gets **cooler** as its sun brightens (−2.18 K from L = 0.9 to 1.1). That over-regulation is the classic Daisyworld result, and no test shows it today.

## Investigation

- **Values** come from a scratch python3 check. It solved the quartic for d by bisection and the 2×2 linear system for A_p and T_e⁴. A separate RK4 integration of the full model from 1% seeds of each species (h = 0.05, 2000 time units) converged to the same covers, x = 0.3264430818705 and T_e to 1e-12 at all three luminosities, so the equilibrium is stable and reachable.
- **The API reaches it directly.** `set_luminosity` plus `relax_to_equilibrium(min_seed, duration)` integrates with RK4 (`integrate_rk4`, `crates/simbiguity-life/src/daisyworld/solver.rs`). `coverage()`, `bare_ground()`, `local_temperature_c(i)` and `planet_temperature_c()` read the state. The seeding step only raises species below `min_seed` before integration; it does not bias the equilibrium.
- **1000 time units is enough.** The same python RK4 run stopped at t = 1000 already matched the closed form to 1e-12 at all three luminosities, so a 1e-6 tolerance on covers leaves wide margin.
- **Not already covered.** No test in `crates/simbiguity-life` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a coexistence cover, a bare-ground fraction or a daisy local temperature. `.codeyam/plans/completed/daisyworld-a-planet-whose-life-keeps-its-own-temperature-steady.md` set the 5 K band only.

## Key Decisions

- **The closed-form steady state is the target.** The test computes d, x and T_e from the formulas above using the `CLASSIC_*` constants, not from another integration.
- **The model changes, not the expected value.** If a row misses, check `local_temp_k`, `planet_temp_fourth` (`crates/simbiguity-life/src/daisyworld/params.rs`) and the bare-ground term in the RK4 right-hand side before touching a tolerance.
- **No existing check loosens.** `daisies_hold_temperature_steady` keeps its 5 K band.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-life/tests/daisyworld_steady_state.rs` (new)

Helper `coexistence(l) -> (d, x, a_b, a_w, t_e_c)` implements the closed form. Each test starts from `Daisyworld::classic()`, sets the luminosity, and calls `relax_to_equilibrium(0.01, 1000.0)`.

- `coexisting_daisies_sit_the_exact_half_gap_either_side_of_the_optimum`: `local_temperature_c(0)` and `(1)` at L = 1.0.
- `bare_ground_is_gamma_over_beta_at_every_coexisting_luminosity`: `bare_ground()` at L = 0.9, 1.0, 1.1.
- `daisy_temperatures_do_not_move_with_luminosity`: T_b and T_w at L = 0.9 and 1.1 differ by less than 1e-6 K.
- `coexistence_covers_match_the_exact_steady_state`: black and white covers at L = 1.0.
- `planet_temperature_matches_the_exact_steady_state_at_unit_luminosity`
- `a_brighter_sun_cools_the_coexisting_planet`: T_e(1.1) − T_e(0.9).

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-life/src/daisyworld.rs`, `crates/simbiguity-life/src/daisyworld/params.rs`, `crates/simbiguity-life/src/daisyworld/solver.rs`

### 3. Capability text

**File**: `crates/simbiguity-life/capabilities/daisyworld-planetary-climate-regulation-watson-lovelock-1983.toml`

Add the exact coexistence state and the over-regulation to `description`, and the new tests to `proves`.

## Reused existing code

- `Daisyworld::{classic, set_luminosity, relax_to_equilibrium, coverage, bare_ground, local_temperature_c, planet_temperature_c}` (`crates/simbiguity-life/src/daisyworld.rs`)
- `CLASSIC_BLACK_ALBEDO`, `CLASSIC_WHITE_ALBEDO`, `CLASSIC_GROUND_ALBEDO`, `CLASSIC_INSULATION`, `CLASSIC_OPTIMUM_TEMP_C`, `CLASSIC_TOLERANCE_HALF_WIDTH_C`, `CLASSIC_DEATH_RATE`, `CLASSIC_SOLAR_FLUX`, `STEFAN_BOLTZMANN`, `ZERO_CELSIUS` (`crates/simbiguity-life/src/daisyworld/params.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `coexisting_daisies_sit_the_exact_half_gap_either_side_of_the_optimum` | 27.4807 °C and 17.5193 °C | ±1e-4 K | required | T_opt ± d, d = 4.98070 K |
| `bare_ground_is_gamma_over_beta_at_every_coexisting_luminosity` | 0.326443 | ±1e-6 | required | γ/β(T_opt + d), same at L = 0.9, 1.0, 1.1 |
| `daisy_temperatures_do_not_move_with_luminosity` | 0 K | ≤ 1e-6 K | required | L = 0.9 vs 1.1 |
| `coexistence_covers_match_the_exact_steady_state` | 0.275474 black, 0.398083 white | ±1e-6 | required | L = 1.0 |
| `planet_temperature_matches_the_exact_steady_state_at_unit_luminosity` | 22.0138 °C | ±1e-4 K | required | L = 1.0 |
| `a_brighter_sun_cools_the_coexisting_planet` | −2.1804 K | ±1e-4 K | required | 21.0426 − 23.2230 °C |

## Scenarios to Demonstrate

- The Daisyworld demo stepping its sun from L = 0.9 to 1.1: white daisies spread from 28% to 49% while the planet's temperature readout *falls* from 23.2 °C to 21.0 °C, and the bare-ground readout stays at 32.6%.