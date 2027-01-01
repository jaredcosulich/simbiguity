---
title: "A wall built from thermal-network cells follows the semi-infinite erf profile (0.520500 at eta = 0.5) and the Bi = 1 plane-wall series (centre 0.533859 at Fo = 1) to 1e-4"
mode: backend
createdAt: "2027-01-01T16:56:24Z"
source: manual
---

## Summary

`simbiguity-thermal` is checked against lumped and steady results:

- the tea cup's exponential (`tea_cools_to_forty_two_degrees_after_one_time_constant`)
- the lumped Stefan–Boltzmann block (`radiating_block_cools_as_the_lumped_stefan_boltzmann_solution`)
- the steady pin fin (`pin_fin_adiabatic_tip_heat_matches_tanh_ml`, `crates/simbiguity-thermal/src/fin.rs`)
- Fourier's law through a wall (`brick_wall_conducts_seven_hundred_twenty_watts`)

Nothing checks **transient conduction through a wall**, which is the case the heat network exists to resolve: a solid split into a chain of masses joined by `LinkKind::Conduction`. Two exact solutions cover it (Incropera, *Fundamentals of Heat and Mass Transfer*, §5.5 and §5.7). Both are stated in dimensionless form, so they hold for any catalog material.

1. **Semi-infinite solid with a sudden surface temperature.** θ = (T − T_s)/(T_i − T_s) = erf(η), with η = x / (2√(αt)):
   - **0.276326** at η = 0.25, **0.520500** at η = 0.5 and **0.842701** at η = 1.0
   - the surface heat flux is q″ = k(T_s − T_i)/√(παt)
2. **Plane wall with convection, Bi = hL/k = 1.** The full eigenfunction series uses ζₙ tan ζₙ = Bi, with ζ₁ = 0.860334 and C₁ = 1.119132.
   - centre θ₀: **0.950642**, **0.772526** and **0.533859** at Fo = αt/L² = 0.2, 0.5 and 1.0
   - surface θ_s: **0.643391**, **0.504522** and **0.348177** at the same Fo
   - energy fraction Q/Q₀: **0.318895** at Fo = 0.5 and **0.529603** at Fo = 1.0

This plan adds both checks, plus spatial convergence, on a chain built from `ThermalNetwork::add_mass`, `add_boundary` and `link`, stepped with `try_step`.

## Investigation

- **How to discretise, so the chain means one thing.** Use N equal cells of thickness Δx = L/N, each a mass of capacity ρcAΔx joined to its neighbours by `Conduction { thickness: Δx }`.
  - **Semi-infinite case:** the held surface is an `add_boundary` node linked to the first cell by a half-cell link (`thickness: Δx/2`). The far face is left adiabatic, because the last cell has no further link.
  - **Bi = 1 case:** the adiabatic face is the wall's centre plane. The exposed cell reaches the ambient boundary through `Conductance(1/(Δx/(2kA) + 1/(hA)))`, which is the half-cell conduction and the film in series.
  - The surface temperature is recovered from the same series split.
  - Centre θ₀ is read from the first cell. In a scratch reference it agreed with a quadratic extrapolation to x = 0 within 3e-5 at N = 100.
- **Time steps.** `try_step` is backward Euler, which is first order in dt. The tests hold the cell Fourier number at αΔt/Δx² = 0.25, so dt shrinks as Δx² and the combined error is second order in Δx. A scratch reference with exactly this discretisation (a banded backward-Euler solve, not the crate) gave:
  - erf-profile errors of 7.2e-5, 1.8e-5 and 4.5e-6 at N = 200, 400 and 800, each halving of Δx cutting the error by 4.0
  - a surface-flux error of 0.01% at N = 400
  - Bi = 1 errors of at most 2e-5 at N = 100

  The tolerances below are at least 4× those errors.
- **Semi-infinite window.** The test wall is long enough that the far face is not felt. Evaluating at Fo_L = αt/L² = 0.01 puts the far face at η = 5, where erfc is about 1.5e-12.
- **Energy.** Q/Q₀ = (stored energy at t=0 − `stored_energy()`) / (stored energy at t=0 − stored energy with every cell at T_∞). `ThermalNetwork::stored_energy` already exists.
- **Scale.** 400 masses is a tridiagonal system for the cached `SparseLu` (`crates/simbiguity-thermal/src/solver.rs`). At Fo_cell = 0.25 the semi-infinite run is 6,400 steps and the Bi = 1 run at N = 100 is 40,000 steps, so both stay fast unit tests.

## Key Decisions

- **Reference values come from the series, summed in the test.** The test sums the Bi = 1 series with 200 terms, solving the roots of ζ tan ζ = Bi by bisection, and checks that the table values come out to 1e-6. `simbiguity-math` has no `erf`, so the test sums the Maclaurin series erf(η) = (2/√π) Σ (−1)ⁿ η^{2n+1} / (n!(2n+1)) to 30 terms. For η ≤ 1.0 that converges well past 1e-12. The sum is checked against the three table values to 1e-6.
- **A real catalog material.** The chain is built from `materials::wall("brick", …)` and `heat_capacity_of_volume("brick", …)`. α is then derived from the same catalog numbers, so the dimensionless check also proves the helpers agree with each other.
- **A new test file.** `crates/simbiguity-thermal/src/network.rs` is already long, so the tests live in a new `crates/simbiguity-thermal/src/transient_conduction_tests.rs`, declared `#[cfg(test)] mod transient_conduction_tests;` in `lib.rs`. No production code should change. If a check fails, the defect is in the network or the helpers and is fixed there. The expectation is never changed.

## Implementation

### 1. Semi-infinite wall

**File**: `crates/simbiguity-thermal/src/transient_conduction_tests.rs`

- `erf_profile_matches_at_eta_0_25`, `erf_profile_matches_at_eta_0_5` and `erf_profile_matches_at_eta_1_0`: N = 400 brick cells, T_i = 293.15 K, boundary 373.15 K, run to Fo_L = 0.01. Each checks θ at its η, linearly interpolated between cell centres. One shared private driver runs the wall once per test.
- `sudden_surface_heat_flux_matches_k_delta_t_over_root_pi_alpha_t`: check the `flow` of the boundary link at the same time.
- `erf_profile_error_shrinks_at_second_order`: N = 200, 400 and 800 at a fixed Fo_cell. Check that each error ratio is ≥ 3.5.

### 2. Plane wall with convection

**File**: `crates/simbiguity-thermal/src/transient_conduction_tests.rs`

- `bi_one_wall_centre_at_fo_<Fo>` and `bi_one_wall_surface_at_fo_<Fo>`, for Fo = 0.2, 0.5 and 1.0 (suffixes `0_2`, `0_5`, `1_0`): N = 100 cells, Bi = 1.
- `bi_one_wall_energy_fraction_at_fo_0_5` and `bi_one_wall_energy_fraction_at_fo_1_0`: Q/Q₀ at those Fo.

### 3. Capability text

**File**: `crates/simbiguity-thermal/capabilities/conduction-through-walls-and-layers.toml`

Add the two transient results with their numbers, add Incropera §5.5 and §5.7 to `references`, and add `transient_conduction_tests` to `proves`.

## Reused existing code

- `ThermalNetwork::new`, `add_mass`, `add_boundary`, `link`, `try_step`, `temperature`, `flow`, `stored_energy` (`crates/simbiguity-thermal/src/network.rs`)
- `LinkKind::Conduction`, `LinkKind::Conductance` (`crates/simbiguity-thermal/src/laws.rs`)
- `wall`, `heat_capacity_of_volume` (`crates/simbiguity-thermal/src/materials.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `erf_profile_matches_at_eta_0_25` | 0.276326 | 1e-4 abs | required | θ; N = 400, Fo_cell = 0.25, Fo_L = 0.01 |
| `erf_profile_matches_at_eta_0_5` | 0.520500 | 1e-4 abs | required | θ |
| `erf_profile_matches_at_eta_1_0` | 0.842701 | 1e-4 abs | required | θ |
| `sudden_surface_heat_flux_matches_k_delta_t_over_root_pi_alpha_t` | 1.0 | 1e-3 rel | required | q″√(παt) / (kΔT) from the boundary link flow |
| `erf_profile_error_shrinks_at_second_order` | ≥ 3.5 | — | required | max-error ratio per Δx halving, N = 200 → 400 → 800 |
| `bi_one_wall_centre_at_fo_0_2` | 0.950642 | 1e-4 abs | required | θ₀; N = 100, Bi = 1 |
| `bi_one_wall_centre_at_fo_0_5` | 0.772526 | 1e-4 abs | required | θ₀ |
| `bi_one_wall_centre_at_fo_1_0` | 0.533859 | 1e-4 abs | required | θ₀; one-term C₁e^{−ζ₁²} = 0.533861 agrees within 1e-5 |
| `bi_one_wall_surface_at_fo_0_2` | 0.643391 | 1e-4 abs | required | θ_s |
| `bi_one_wall_surface_at_fo_0_5` | 0.504522 | 1e-4 abs | required | θ_s |
| `bi_one_wall_surface_at_fo_1_0` | 0.348177 | 1e-4 abs | required | θ_s |
| `bi_one_wall_energy_fraction_at_fo_0_5` | 0.318895 | 1e-4 abs | required | Q/Q₀ from `stored_energy` |
| `bi_one_wall_energy_fraction_at_fo_1_0` | 0.529603 | 1e-4 abs | required | Q/Q₀ |

## Scenarios to Demonstrate

- The thermal demo (`site/demos/thermal/`), unchanged, with the wall capability card now listing the erf and Bi = 1 transient checks and their numbers