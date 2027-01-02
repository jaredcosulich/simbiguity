---
title: "A steadily fed pheromone spot settles into the screened-diffusion K0 profile: c(2ℓ)/c(ℓ) = K0(2)/K0(1) = 0.2705 and mass exactly S(1−ρ)/ρ"
mode: backend
createdAt: "2027-01-02T01:50:01Z"
source: manual
---

## Summary

Ants and Physarum agents both talk through one pheromone field, `TrailField::diffuse_and_evaporate` (`crates/simbiguity-stigmergy/src/trail.rs`). Each step a cell passes d/4 to each neighbour and then keeps (1 − ρ). The only accuracy check is on total mass (`trail_decay_exact`: M_n = M₀(1 − ρ)ⁿ to 1e-9). Mass alone cannot see the *shape* of a trail. A stencil that leaked sideways, weighted one axis more than the other, or evaporated before diffusing would keep the mass exact while changing how far a food trail can be smelled. That range is the quantity that decides whether the double bridge and the maze behave.

Two closed forms pin the shape.

1. **Spreading.** On an unbounded lattice the scheme is a random walk. Each step adds exactly d/2 cell² to the variance along each axis, whatever the initial shape: σ²(n) = σ²(0) + n·d/2.
2. **A fed spot.** A source adding S every step settles into the screened-diffusion steady state. In continuum form this is D′∇²c − k c = −S δ(r) with D′ = d/4 and k = ρ/(1 − ρ). Its solution is the modified Bessel function

   c(r) = S/(2π D′)·K₀(r/ℓ),  ℓ = √(D′/k)

   (Carslaw & Jaeger, *Conduction of Heat in Solids*, §10.4, the steady line source with linear loss). The steady mass is exactly S(1 − ρ)/ρ.

For d = 0.8 and ρ = 1/501 (so k = 1/500), ℓ = **10 cells** exactly and the steady mass is **500·S**. The profile gives c(ℓ)·2πD′/S = K₀(1) = **0.42102** and c(2ℓ)/c(ℓ) = K₀(2)/K₀(1) = **0.27052**.

## Investigation

- **Lattice vs continuum.** A scratch NumPy replay of this exact stencil on a 128 × 128 periodic grid (12,000 steps) gave 0.42229 at r = ℓ (+0.30%), 0.27046 for the 2ℓ/ℓ ratio (−0.02%), 0.08256 for 3ℓ/ℓ against K₀(3)/K₀(1) = 0.08251, and a steady mass of 500 − 2e-8. The bands below leave 3× headroom over these.
- **Isotropy.** On the diagonal at r = 7√2 = 9.90 cells the same replay gave 0.42689 against K₀(0.990) = 0.42713 (−0.06%). So the K₀ profile holds off-axis too, which checks that the two axes diffuse equally.
- **Periodic images.** On a 128-cell torus the nearest image is 12.8ℓ away. K₀(11.8)/K₀(1) ≈ 2e-6, which is negligible.
- **Convergence time.** The slowest mode decays as (1 − ρ)ⁿ. After 12,000 steps, (500/501)^12000 ≈ 4e-11.
- **Exact variance.** A unit deposit at the centre of a 128 × 128 periodic grid, diffused 200 steps at d = 0.8, gives σ_x² = 80.000000000 in the replay. The tails at 64 cells lie 7σ out, so wrap-around does not matter.
- **Order of operations.** `deposit` adds to one cell (`trail.rs`), and the step diffuses and then multiplies by (1 − ρ). Depositing before each step gives the mass balance M = (1 − ρ)(M + S), which is where S(1 − ρ)/ρ comes from.

## Key Decisions

- **The stencil changes, not the expected value.** ℓ, K₀ and the mass come from d and ρ in the test, with K₀ taken from a 12-digit table (K₀(1) = 0.421024438241, K₀(2) = 0.113893872750, K₀(3) = 0.034739504386) checked to 1e-12. If the profile misses, fix `diffuse_and_evaporate`. Never widen the band.
- **Ratios and one amplitude.** The ratios do not depend on S or on D′ normalisation. The amplitude row checks that D′ really is d/4.
- **No existing check loosens.** `trail_decay_exact` (1e-9), `equal_trails_give_even_choice`, `double_bridge_short_branch_wins`, `tube_network_solves_maze` and the `warm_step_allocates_nothing` test in `crates/simbiguity-stigmergy/tests/alloc_free.rs` keep their tolerances.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-stigmergy/tests/trail_shape.rs` (new)

Use `TrailField::new(128, 128, 1.0, 1).with_boundary(BoundaryMode::Periodic)`. For the fed spot, `deposit(0, 64.5, 64.5, 1.0)` and then `diffuse_and_evaporate(0.8, 1.0/501.0, None)`, 12,000 times. Read the profile with `cell`.

- `fed_trail_mass_settles_at_s_times_one_minus_rho_over_rho`: `total_mass(0)` at the end.
- `fed_trail_at_one_screening_length_is_k0_of_one`: c(ℓ)·2π·0.2/S on the +x axis, with the ±x and ±z values averaged.
- `fed_trail_falls_by_k0_ratio_between_one_and_two_lengths`: c(2ℓ)/c(ℓ) on the axis.
- `fed_trail_falls_by_k0_ratio_between_one_and_three_lengths`: c(3ℓ)/c(ℓ) on the axis.
- `fed_trail_is_isotropic_on_the_diagonal`: c at (7, 7) divided by K₀(7√2/ℓ)·S/(2πD′).
- `trail_variance_grows_by_half_d_per_step`: a unit deposit, 200 steps at d = 0.8 and ρ = 0, gives σ_x² and σ_z² about the centre. Also check that ρ > 0 leaves the variance unchanged (it scales mass only).

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-stigmergy/src/trail.rs`

Check the neighbour indexing in both boundary modes, the d/4 weight, and that evaporation is applied after diffusion to the diffused value. The ant colony (`crates/simbiguity-stigmergy/src/ants.rs`) and `SlimeMould` (`crates/simbiguity-stigmergy/src/physarum_agents.rs`) read this field, so re-run their acceptance tests after any fix.

### 3. Capability text

**File**: `crates/simbiguity-stigmergy/capabilities/shared-diffusing-and-evaporating-pheromone-trail-field.toml`

Add the screening length ℓ = √(d(1 − ρ)/(4ρ)) cells and the K₀ profile to `description`, and add the new tests to `proves`.

## Reused existing code

- `TrailField::{new, with_boundary, deposit, diffuse_and_evaporate, cell, total_mass}`, `BoundaryMode` (`crates/simbiguity-stigmergy/src/trail.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fed_trail_mass_settles_at_s_times_one_minus_rho_over_rho` | 500.0 | ≤ 1e-9 relative | required | S(1 − ρ)/ρ with S = 1, ρ = 1/501 |
| `fed_trail_at_one_screening_length_is_k0_of_one` | 0.42102 | ±1% | required | c(ℓ)·2πD′/S = K₀(1); ℓ = √(D′/k) = 10 cells |
| `fed_trail_falls_by_k0_ratio_between_one_and_two_lengths` | 0.27052 | ±0.5% | required | K₀(2)/K₀(1) |
| `fed_trail_falls_by_k0_ratio_between_one_and_three_lengths` | 0.08251 | ±1% | required | K₀(3)/K₀(1) |
| `fed_trail_is_isotropic_on_the_diagonal` | 1.000 | ±1% | required | diagonal value / continuum K₀ value at r = 9.90 cells |
| `trail_variance_grows_by_half_d_per_step` | 80.000 | ≤ 1e-9 relative | required | cell²; n·d/2 with n = 200, d = 0.8, along each axis |

## Scenarios to Demonstrate

- The ant-trail demo with a single fixed food source feeding the field: the glow around it settles and fades by the same factor, K₀(2)/K₀(1) ≈ 0.27, between one and two screening lengths in every direction