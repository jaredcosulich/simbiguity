---
title: "A herd released at one point spreads with per-axis variance exactly 2·D·t = 10.000 at t = 10 on both the explicit and the ADI path, with half of it inside √(4Dt·ln 2) = 3.7233"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The spatial population engine (`crates/simbiguity-life/src/spatial.rs`, `crates/simbiguity-life/src/spatial/transport.rs`) is checked for mass conservation under diffusion (`populations_conserved_by_diffusion`), for the Fisher–KPP invasion speed `2√(rD)` (`fisher_invasion_wave_speed`) and for stiff ADI agreeing with fine explicit steps (`stiff_implicit_adi_diffusion_conserves_mass_and_beats_explicit_cfl`, all in `crates/simbiguity-life/tests/spatial_acceptance.rs`). Nothing checks **how fast a released herd spreads**. A diffusion coefficient applied per axis instead of per face, a missing factor of 2 in the face conductance, or an ADI sweep that uses `h/2` on one axis would conserve mass perfectly, still agree with its own explicit path only loosely, and leave every current test green.

Pure diffusion from a point release has an exact answer (the 2D heat kernel): the density is a Gaussian with

- per-axis variance **σ² = 2·D·t** and mean-square distance **⟨r²⟩ = 4·D·t**
- centre density **N / (4π·D·t)**
- the fraction inside radius R is **1 − exp(−R²/(4Dt))**, so half the herd is within **R½ = √(4Dt·ln 2)**

The variance law is stronger than a continuum approximation here: for any consistent, conservative, symmetric linear scheme (explicit 5-point, or the backward-Euler ADI sweeps in `apply_implicit_transport_substep`) the lattice second moment grows by exactly `2·D·h` per axis per step, so on a grid whose edges the herd never reaches the variance is **2Dt to rounding**, at any time step.

For N = 1, D = 0.5, t = 10 on a 257×257 grid of 0.25 cells released in the centre cell: **σ² = 10.000** per axis, **⟨r²⟩ = 20.000**, centre density **0.0159155**, **R½ = 3.72330** (half-mass fraction 0.5).

## Investigation

- **Values** come from a scratch python3 check. It stepped the same lattice schemes with zero-flux edges: explicit 5-point at dt = 0.02 for 500 steps gives per-axis variance 10.0000000000, ⟨r²⟩ 20.0000000000, centre density 0.0159085 (0.04% below the continuum 0.0159155), and a cell-centre half-mass fraction inside R½ of 0.499966. Lie-split backward-Euler sweeps at dt = 0.5 for 20 steps give variance 9.99999999999988 with mass 1 − 4e-15; their centre density is 4% high (0.01656), a real time-discretisation effect, so the centre-density row uses the explicit path only.
- **The grid edge is far away.** The half-width 32.1 is 10σ at t = 10, so the mass reflected by the zero-flux edge is ~e^{−50}.
- **Both transport paths are reachable.** `CFL_SAFETY = 0.75` in `spatial.rs`: with D = 0.5 and dx = 0.25, `4·D·h/dx²` is 0.64 at dt = 0.02 (explicit `apply_transport_substep`) and 16 at dt = 0.5 (implicit `adi_sweep_strided`).
- **Queries exist.** `release(x, z, species, n)` puts n/cell_area into one cell; `population_in_circle` sums cells whose centre lies inside the circle (the same rule the python check used); `species_slice` plus `HabitatGrid::cell_center` give the moments.
- **Not already covered.** No test in `crates/simbiguity-life` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a spreading variance, a heat-kernel peak or a half-mass radius. The only other life plan this round is the Daisyworld coexistence plan.

## Key Decisions

- **Closed form is the target.** Expected values come from 2Dt, 4Dt and N/(4πDt), never from another run of the engine.
- **The variance rows are near-exact on purpose.** The lattice identity makes 1e-9 relative honest; a scheme that misses it has a wrong coefficient, not a discretisation error.
- **Fix the transport, not the tolerance.** If a required row misses, check the face conductance scaling and the ADI `alpha = D·h/dx²` in `spatial.rs` / `transport.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-life/tests/spatial_diffusion_kernel.rs` (new)

Helper `point_release(dt) -> SpatialPopulations`: 257×257 `HabitatGrid` with cell 0.25, uniform open habitat, one prey species with `SpeciesConfig::prey(0.5, 0.0, 0.0)`, `LocalDynamics::DiffusionOnly`, one individual released at the centre cell; helper `moments(&sim) -> (mean_x, mean_z, var_x, var_z, r2)` from cell centres.

- `released_herd_variance_grows_as_two_d_t_explicit`: dt = 0.02 × 500.
- `released_herd_variance_grows_as_two_d_t_adi`: dt = 0.5 × 20.
- `released_herd_mean_square_distance_is_four_d_t`
- `released_herd_centre_stays_put`: mean offset from the release cell centre.
- `released_herd_centre_density_matches_heat_kernel`: explicit path.
- `half_the_herd_lies_within_root_four_d_t_ln_two`: `population_in_circle(cx, cz, 3.72330, 0)`.
- `variance_doubles_when_time_doubles`: var(t = 20) / var(t = 10) on the ADI path.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-life/src/spatial.rs`, `crates/simbiguity-life/src/spatial/transport.rs`

### 3. Capability text

**File**: `crates/simbiguity-life/capabilities/spatial-reaction-diffusion-populations-refuges-and-seasonal.toml`

Add the 2Dt spreading law to `description` and the new tests to `proves`.

## Reused existing code

- `SpatialPopulations::{with_dynamics, release, population_in_circle, species_slice, try_step}`, `LocalDynamics::DiffusionOnly` (`crates/simbiguity-life/src/spatial.rs`, `crates/simbiguity-life/src/spatial/queries.rs`)
- `HabitatGrid::{new, cell_center}`, `HabitatCell::new` (`crates/simbiguity-life/src/spatial/habitat.rs`)
- `SpeciesConfig::prey` (`crates/simbiguity-life/src/spatial/dynamics.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `released_herd_variance_grows_as_two_d_t_explicit` | 10.000 | ≤ 1e-9 relative (each axis) | required | 2·D·t, explicit 5-point path |
| `released_herd_variance_grows_as_two_d_t_adi` | 10.000 | ≤ 1e-9 relative (each axis) | required | 2·D·t, implicit ADI path at 25× the explicit CFL |
| `released_herd_mean_square_distance_is_four_d_t` | 20.000 | ≤ 1e-9 relative | required | 4·D·t |
| `released_herd_centre_stays_put` | 0.0 | ≤ 1e-9 length units | required | symmetry |
| `released_herd_centre_density_matches_heat_kernel` | 0.0159155 | ±0.5% | required | N/(4πDt); lattice value 0.0159085 |
| `half_the_herd_lies_within_root_four_d_t_ln_two` | 0.5000 | ±0.005 | required | R½ = 3.72330; cell-centre value 0.49997 |
| `variance_doubles_when_time_doubles` | 2.0000 | ≤ 1e-9 relative | required | σ² ∝ t |

## Scenarios to Demonstrate

- The populations demo with a herd released in the middle of an open meadow: the ring that holds half of it widens as √t, reaching 3.7 units at t = 10 and 5.3 at t = 20.