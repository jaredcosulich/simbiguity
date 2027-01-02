---
title: "A sliding-lid channel starts up along the exact Couette series (u=0.125588 m/s mid-channel at νt/H²=0.05), settles exactly linear, and converges first order in dt"
mode: backend
createdAt: "2027-01-02T09:13:52Z"
source: manual
---

## Summary

The stable-fluids engine (`Fluid` in `crates/simbiguity-fluids/src/stable.rs`) steps viscosity implicitly. `crates/simbiguity-fluids/src/diffuse.rs` solves `(I − ν·dt·∇²) q_new = q`, with a no-slip ghost `−q` at walls and a sliding-wall ghost `2U − q`. It is validated against Poiseuille (`channel_flow_settles_to_a_parabola`, a 1.5 max/mean ratio), Taylor–Green decay and Ghia's cavity. The sliding wall is only checked qualitatively (`sliding_lid_drags_adjacent_fluid_in_lid_direction`: "the top row moves the right way"). **Plane Couette flow**, the textbook case a sliding wall exists for, has three exact results:

1. **Steady state.** Between a fixed wall at y = 0 and a wall sliding at U at y = H, the flow is exactly linear, `u = U·y/H`. The ghost conditions make the discrete steady state linear too, so face-centred `u` must match `U·y_j/H` to solver tolerance. The python discrete operator gives 9e-16.
2. **Start-up transient** (Batchelor, *An Introduction to Fluid Dynamics*, §4.3). A channel at rest whose lid starts at t = 0 follows `u(y,t) = U·y/H + Σ_n (2U/nπ)(−1)^n sin(nπy/H)·e^{−n²π²νt/H²}`. With ν = 0.01 m²/s, H = 1 m, U = 1 m/s, at t = 5 s (νt/H² = 0.05), the face row j = 16 (y = 16.5/32) carries **u = 0.125588 m/s**. The whole profile matches the series to 2.0e-3 U at dt = 0.05 s on 32 cells (python backward-Euler emulation: 2.02e-3).
3. **First order in time.** Backward Euler multiplies each discrete sine mode by `1/(1 + ν·dt·λ_h)` instead of `e^{−ν·dt·λ_h}`. Against the semi-discrete exact solution (the same modes with the grid eigenvalues `λ_h = (4/h²)·sin²(nπh/2H)`), the L∞ error halves with dt. Python emulation: 2.77e-3 → 1.38e-3 → 6.91e-4 → 3.46e-4, order 1.000.

## Key Decisions

- **Use a parallel shear flow so only diffusion acts.** With x periodic, gravity 0 and no body force, `v ≡ 0` and `u` depends only on y. Semi-Lagrangian advection then back-traces along x through an x-independent field, which is exact, and the projection sees a divergence-free field and leaves it unchanged. So `Fluid::advance` reduces to the implicit viscous solve. The test asserts `max_divergence() ≤ 1e-10` and `max |v| ≤ 1e-12` on every step to prove this.
- **Grid and boundaries.** `FluidParams::air(8, 32, 1, 1.0/32.0, dt)` with `boundaries.x = [Periodic; 2]`, `boundaries.y[0]` a no-slip wall and `boundaries.y[1] = Boundary::Sliding([1.0, 0.0, 0.0])`. Set `viscosity = 0.01`, `gravity = 0.0`, and a tight viscous/pressure tolerance (1e-12). The setup follows `channel_flow_settles_to_a_parabola`, which already runs this exact box with a body force.
- **Compare the profile at face centres.** x-faces sit at `y_j = (j + ½)h`. The transient test compares every face row (averaged across the 8 columns, which are identical) against the series summed to n = 4000.
- **The convergence reference is the semi-discrete solution, not the continuum series.** The O(h²) spatial error (6.3e-4 against the series at 32 cells) would put a floor under the dt sweep. Diagonalise the 32 × 32 tridiagonal operator in the test (closed-form sine eigenvectors), so that only the time error is measured.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-fluids/tests/couette.rs` (new)

- `couette_steady_profile_is_exactly_linear`: run 4000 steps at dt = 0.05 s (t = 200 s, transient below 3e-9), then max |u_j − U·y_j/H| over all faces.
- `couette_startup_midchannel_matches_series`: 100 steps at dt = 0.05 s. u at face row j = 16 against 0.125588.
- `couette_startup_profile_matches_series`: the same run, L∞ over all 32 rows against the series.
- `couette_startup_is_first_order_in_time`: dt = 0.1, 0.05, 0.025 and 0.0125 s to t = 5 s. L∞ error against the semi-discrete exact solution, median log2 ratio.
- `couette_reversed_lid_mirrors_the_profile`: U = −1 gives exactly −u, to 1e-12.

### 2. Helper

**File**: `crates/simbiguity-fluids/tests/validation/` (reuse the module layout) or local to `couette.rs`: `couette_series(y, t, nu, h_gap, u_lid, terms)` and `couette_semidiscrete(n, t, nu, u_lid)`. Keep them in the test crate.

## Reused existing code

- `Fluid::new`, `Fluid::advance`, `Fluid::fields`, `Fluid::grid`, `Fluid::max_divergence`, `FluidParams::air` in `crates/simbiguity-fluids/src/stable.rs`
- `Boundary::Sliding`, `Boundary::Periodic`, `Grid::face` in `crates/simbiguity-fluids/src/grid.rs`
- `apply_tangential_boundary` and `Stencil::for_velocity` in `crates/simbiguity-fluids/src/diffuse.rs` (the ghost conditions under test)
- the `channel_flow_settles_to_a_parabola` test in `crates/simbiguity-fluids/src/stable.rs` (box setup precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `couette_steady_profile_is_exactly_linear` | 0 m/s | ±1e-6 m/s | required | max \|u − U·y/H\|, discrete steady state is exactly linear |
| `couette_startup_midchannel_matches_series` | 0.125588 m/s | ±0.003 m/s | required | series at y = 16.5/32, νt/H² = 0.05 |
| `couette_startup_profile_matches_series` | 0 m/s | ±0.003 m/s | required | L∞ over 32 rows, dt = 0.05 s |
| `couette_startup_is_first_order_in_time` | 1.0 | ±0.1 | required | backward Euler vs semi-discrete exact |
| `couette_reversed_lid_mirrors_the_profile` | 0 | ±1e-12 | target | u(−U) + u(U) |

## Scenarios to Demonstrate

- Fluids demo "Couette" preset: a sliding lid over a periodic channel. The velocity-profile overlay bends from the lid downward and straightens onto the dashed U·y/H line, with the series curve at t = 5 s drawn for comparison.