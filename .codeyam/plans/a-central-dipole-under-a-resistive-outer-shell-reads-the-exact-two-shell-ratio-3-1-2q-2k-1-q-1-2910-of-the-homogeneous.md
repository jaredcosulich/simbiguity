---
title: "A central dipole under a resistive outer shell reads the exact two-shell ratio 3/(1 + 2q + 2k(1 − q)) = 1.2910 of the homogeneous head, and the four-shell head reads 0.58799"
mode: backend
createdAt: "2027-01-02T04:59:31Z"
source: manual
---

## Summary

The concentric-shell head model (`ConcentricSpheres` in `crates/simbiguity-bioelectric/src/sphere.rs`) is checked in `crates/simbiguity-bioelectric/src/tests.rs` only two ways. `equal_shells_match_one_sphere` proves the Legendre series collapses to the closed-form sphere when every shell has the **same** conductivity. `four_shell_skull_attenuates_scalp_potential` asserts that the skull lowers the peak scalp potential by at least 15%, which is a direction, not a value. Nothing pins the shell transfer recurrence (`surface_transfer_factor`) when conductivities **differ**, and that is the only case the model exists for. A sign error in the `σ_out/σ_in` current-matching term, or a swapped `α`/`β` update, would pass both tests.

A **central** dipole settles the recurrence exactly. At `r₀ = 0` only the n = 1 harmonic exists, so in each shell the potential is `(p cos θ / 4πσ₁)·(B_k r + C_k / r²)`. Continuity of potential and of `σ ∂V/∂r` at every interface, plus zero normal current at the scalp, gives a small linear system. On the scalp, the ratio of the shell potential to the potential of a homogeneous sphere with the **brain** conductivity `σ₁` is exactly `C_M`, the outermost 1/r² coefficient.

For two shells (inner radius a, conductivity σ₁; outer radius R, conductivity σ₂) the system solves in closed form:

  **V_shells / V_sphere = 3 / (1 + 2q + 2k(1 − q)),  q = (a/R)³,  k = σ₂/σ₁**

It equals 1 at k = 1, as it must. As k → 0 (an insulating outer layer) it rises to 3/(1 + 2q): the current is confined to a smaller sphere, so the potential rises. For a conductive outer layer (k > 1) it falls, because the outer layer shunts the current.

| Case | a (m) | R (m) | σ₁, σ₂ (S/m) | Exact ratio |
|---|---|---|---|---|
| resistive outer layer | 0.080 | 0.092 | 0.33, 0.0042 | **1.291017** |
| conductive outer layer | 0.080 | 0.092 | 0.33, 1.79 | **0.497474** |
| equal (guard) | 0.080 | 0.092 | 0.33, 0.33 | 1.000000 |

For the preset `ConcentricSpheres::four_shell_head()` (brain 0.079 m / 0.33, CSF 0.081 m / 1.79, skull 0.086 m / 0.0042, scalp 0.092 m / 0.33), the same n = 1 boundary-value solve with 7 unknowns gives **0.587993**. A 10 nA·m central dipole therefore makes **0.502567 µV** on the scalp directly above it, against 0.854716 µV for the homogeneous brain-conductivity sphere.

## Investigation

- **Values** come from a scratch python3 check. It built the n = 1 interface system for M shells, with unknowns B₁ and (B_k, C_k) for k ≥ 2, C₁ = 1 as the primary dipole term, and B_M = 2C_M/R³ at the insulating scalp, and solved it with numpy. sympy reduced the two-shell case to the closed form above. Both agreed to 1e-15 with a line-by-line transcription of `surface_transfer_factor(1)` divided by 3. So the engine's recurrence is probably right today. The tests pin it so it stays right.
- **The central-dipole path uses exactly this factor.** `surface_potentials` returns `surface_transfer_factor(1) · p·r̂ / (4πσ₁R²)` for `r₀ ≤ 1e-15`. The homogeneous sphere gives `3 p·r̂ / (4πσR²)` (`central_dipole_surface_is_three_times_infinite`), so the ratio is `surface_transfer_factor(1)/3 = C_M`.
- **The eccentric path shares the recurrence.** The Legendre sum calls the same `surface_transfer_factor(n)` for every degree. Pinning n = 1 against an independent solve guards the interface algebra that all degrees use.
- **Not already covered.** No test or plan under `.codeyam/plans/` or `.codeyam/plans/completed/` mentions a two-shell or central-dipole shell ratio. The completed bioelectric plan pins only the homogeneous factor 3.

## Key Decisions

- **The independent boundary-value solve is the reference, not a copy of the recurrence.** The test helper builds and solves the 2(M−1)+1 interface equations directly (a small dense Gaussian elimination in the test). It does not step the engine's rescaled (α, β) recurrence. The two-shell rows also check the helper against the closed form 3/(1 + 2q + 2k(1 − q)).
- **The engine changes, not the expected value.** If a row misses, check the `sigma_out / sigma_in` factor and the `alpha`/`beta` updates in `surface_transfer_factor` before touching a tolerance.
- **No existing check loosens.** `equal_shells_match_one_sphere` and `four_shell_skull_attenuates_scalp_potential` keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-bioelectric/tests/concentric_shells.rs` (new)

Helper `central_dipole_shell_ratio(shells: &[(f64, f64)]) -> f64` assembles and solves the n = 1 interface system and returns C_M.

- `two_shell_resistive_outer_layer_ratio_matches_closed_form`: `ConcentricSpheres::new(vec![Shell::new(0.080, 0.33), Shell::new(0.092, 0.0042)])`, a central 10 nA·m dipole along +x, sensor at (0.092, 0, 0). Its potential divided by `HomogeneousSphere::new(0.092, 0.33)` at the same sensor.
- `two_shell_conductive_outer_layer_ratio_matches_closed_form`: the same, with σ₂ = 1.79.
- `two_shell_equal_conductivity_ratio_is_one`: σ₂ = 0.33.
- `four_shell_head_central_dipole_ratio_matches_boundary_value_solve`: `ConcentricSpheres::four_shell_head()`, the same dipole and sensor.
- `four_shell_head_central_dipole_scalp_potential_microvolts`: the absolute scalp potential in µV for the four-shell case.
- `central_dipole_shell_ratio_helper_matches_two_shell_closed_form`: the helper equals 3/(1 + 2q + 2k(1 − q)) for the two resistive/conductive cases to 1e-12. This guards the test's own algebra.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-bioelectric/src/sphere.rs` (`ConcentricSpheres::surface_transfer_factor`)

### 3. Capability text

**File**: `crates/simbiguity-bioelectric/capabilities/current-dipole-potentials-in-infinite-and-spherical-conductors.toml`

Add the two-shell central-dipole ratio 3/(1 + 2q + 2k(1 − q)) to `description`, and the new tests to `proves`.

## Reused existing code

- `ConcentricSpheres::{new, four_shell_head, surface_potential}`, `Shell::new`, `HomogeneousSphere::{new, surface_potential}` (`crates/simbiguity-bioelectric/src/sphere.rs`)
- `CurrentDipole::new` (`crates/simbiguity-bioelectric/src/dipole.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `two_shell_resistive_outer_layer_ratio_matches_closed_form` | 1.291017 | ±1e-6 | required | 3/(1 + 2q + 2k(1 − q)), q = (0.08/0.092)³, k = 0.0042/0.33 |
| `two_shell_conductive_outer_layer_ratio_matches_closed_form` | 0.497474 | ±1e-6 | required | same formula, k = 1.79/0.33 |
| `two_shell_equal_conductivity_ratio_is_one` | 1.000000 | ±1e-9 | required | k = 1 |
| `four_shell_head_central_dipole_ratio_matches_boundary_value_solve` | 0.587993 | ±1e-6 | required | independent n = 1 interface solve, brain/CSF/skull/scalp preset |
| `four_shell_head_central_dipole_scalp_potential_microvolts` | 0.502567 | ±1e-5 | required | µV for a 10 nA·m central dipole (homogeneous 0.854716 µV) |
| `central_dipole_shell_ratio_helper_matches_two_shell_closed_form` | 1.291017 | ±1e-12 | required | guards the test's own solve |

## Scenarios to Demonstrate

- The bioelectric demo with a dipole at the head's centre: switching from the homogeneous head to the four-shell head scales the whole scalp map by 0.588 without changing its shape