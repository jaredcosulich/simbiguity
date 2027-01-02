---
title: "A soil-mantled ridge rising between two channels settles into Culling's parabola: hilltop U·L²/2D = 25.000 m and curvature exactly −U/D"
mode: backend
createdAt: "2027-01-02T01:50:01Z"
source: manual
---

## Summary

The landscape engine (`LandscapeSim::step_years`, `crates/simbiguity-terrain/src/step.rs`) applies uniform uplift inside the stream-power pass (`step_stream_power`, `crates/simbiguity-terrain/src/stream_power.rs`) and then soil creep (`step_hillslope_diffusion`, `crates/simbiguity-terrain/src/hillslope.rs`, with `DiffusionBoundary::FixedBaseLevel`). Diffusion is checked only on its own, with zero-flux walls (`hillslope_diffusion_matches_gaussian`, a spreading Gaussian bump, ±1%). Nothing checks what the two processes build together. That combination is what shapes every soil-mantled ridge in the demo, and a wrong uplift/diffusion split or a leak at the pinned base level would pass every current test.

Geomorphology has an exact answer for it. A ridge that rises at rate U between two channels held at base level, with diffusivity D and no river incision, settles into the parabola

h(x) = (U / 2D)·(L² − x²)

where L is the half-distance between the channels (Culling 1963; Roering, Perron & Kirchner 2007, "Functional relationships between denudation and hillslope form and relief", EPSL 264). Its hilltop height is U·L²/(2D) and its hilltop curvature is exactly −U/D everywhere. Roering et al. use that value to read erosion rates off real ridgetops. Starting from flat ground, the hilltop rises as the Fourier series

h(0, t)/h_ss = 1 − (32/π³)·Σₙ (−1)ⁿ/(2n+1)³·exp(−(2n+1)² t/τ),  τ = 4L²/(π²D).

For U = 1.0e-4 m/yr, D = 0.02 m²/yr and L = 100 m: hilltop **25.000 m**, curvature **−0.005000 m⁻¹**, τ = 202,642 yr, and at t = τ the hilltop has reached **0.62034** of its final height.

## Investigation

- **Spatial error is zero at steady state.** The 5-point Laplacian is exact for a quadratic. With pinned perimeter cells at x = ±L on nodes, the discrete steady state is the parabola sampled at the nodes, so the hilltop error comes only from time splitting and convergence.
- **Splitting offset.** Uplift is added before diffusion in each step. At the fixed point of uplift followed by a Crank–Nicolson/ADI pass, the interior sits a uniform ½·U·dt below the continuous steady state. At dt = 1,000 yr that is 0.05 m, or 0.2% of 25 m. Curvature is unaffected. The test therefore steps at dt = 1,000 yr (Fourier number D·dt/dx² = 0.8, the ADI branch).
- **Strip geometry.** `FixedBaseLevel` pins all four edges, so a square would give the 2-D Poisson solution. The grid is 41 × 201 cells at 5 m (2L = 200 m across, 1,000 m along). On the middle row, the pinned ends change the solution by about exp(−π·500/200) ≈ 4e-4.
- **Uplift needs a receiver.** `step_stream_power_general` skips uplift for any cell whose D8 receiver is itself (`r == i`). On perfectly flat ground an interior cell could be its own receiver in the first step. Start from ε = 1e-6 of the steady parabola so every interior cell drains toward an edge. The test asserts that no interior cell is its own receiver.
- **No incision.** `erodibility_scale = 0` makes `k <= 0`, and that branch adds uplift only (`stream_power.rs`). Talus is switched off (`talus_enabled = false`). Slopes stay below 0.5, well under any repose angle.
- **Transient time error.** τ/dt ≈ 200 steps per e-folding. CN phase error for the first mode is O((dt/τ)²) and first-order splitting adds O(dt/τ) ≈ 0.5%, which is within ±2%.

## Key Decisions

- **The engine changes, not the expected value.** U, D and L set the expected numbers in the test, checked against the table to 1e-9. If the engine misses, fix the uplift/diffusion order, the pinned-edge handling or the ADI boundary rows. Never widen a band.
- **Steady rows and a transient row.** The steady hilltop and curvature test the balance. The t = τ row tests that diffusion runs at the right rate under uplift, not just to the right end state.
- **No existing check loosens.** `hillslope_diffusion_matches_gaussian`, the stream-power analytic tests in `crates/simbiguity-terrain/tests/stream_power_analytic.rs`, `plateau_512_height_hash_unchanged_from_golden` and the `erode_512_*` budgets keep their tolerances. If a fix changes the plateau hash, re-pin it only after the new steady tests pass, and say why in the commit.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-terrain/tests/hilltop_curvature.rs` (new)

Build a `LandscapeSim::from_heights` landscape: 41 × 201 cells, 5 m cells, `Layers::uniform(RockKind::Sandstone)`, `stream_power.uplift_rate = 1.0e-4`, `stream_power.erodibility_scale = 0.0`, `diffusivity = 0.02`, talus off. Step with `step_years(1000.0)`. Read the middle row (y = 100).

- `diffusive_ridge_hilltop_reaches_u_l2_over_2d`: hilltop height after 3,000 steps (3 Myr ≈ 14.8 τ).
- `diffusive_ridge_hilltop_curvature_is_minus_u_over_d`: (h[i−1] − 2h[i] + h[i+1])/dx² at the hilltop, same run.
- `diffusive_ridge_profile_is_a_parabola`: largest |h − U(L² − x²)/(2D)| over the row, divided by the hilltop height.
- `diffusive_ridge_reaches_0_620_of_its_height_at_one_tau`: from ε-flat ground, the hilltop at t = 203 steps ≈ τ, against the series at that exact t.
- `diffusive_ridge_has_no_self_draining_interior_cells`: after the first step, no interior cell of `flow_workspace().receiver` points to itself.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-terrain/src/step.rs`, `crates/simbiguity-terrain/src/stream_power.rs`, `crates/simbiguity-terrain/src/hillslope.rs`

Check, in order: that uplift reaches every non-outlet cell when K = 0, that pinned edge cells never receive uplift, and the ADI boundary rows for `FixedBaseLevel`. `step_years_timed` must stay a bit-identical twin of `step_years`.

### 3. Capability text

**File**: `crates/simbiguity-terrain/capabilities/hillslope-diffusion-talus-slumping-and-layered-bedrock-ledges.toml`

Add the uplift–diffusion steady state (hilltop U·L²/2D, curvature −U/D, Roering et al. 2007) to `description`, and add the new tests to `proves`.

## Reused existing code

- `LandscapeSim::{from_heights, step_years, params_mut, flow_workspace}`, `LandscapeParams` (`crates/simbiguity-terrain/src/lib.rs`, `crates/simbiguity-terrain/src/state.rs`)
- `StreamPowerParams` (`crates/simbiguity-terrain/src/stream_power.rs`), `Layers::uniform` (`crates/simbiguity-terrain/src/layers.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `diffusive_ridge_hilltop_reaches_u_l2_over_2d` | 25.000 | ±0.5% | required | m; U·L²/(2D) with U = 1e-4 m/yr, L = 100 m, D = 0.02 m²/yr |
| `diffusive_ridge_hilltop_curvature_is_minus_u_over_d` | -0.005000 | ±0.5% | required | m⁻¹; −U/D (Roering et al. 2007) |
| `diffusive_ridge_profile_is_a_parabola` | 0 | ≤ 0.5% | required | largest deviation from U(L² − x²)/(2D), relative to the hilltop |
| `diffusive_ridge_reaches_0_620_of_its_height_at_one_tau` | 0.62034 | ±2% | required | h(0, τ)/h_ss from the Fourier series, τ = 4L²/(π²D) = 202,642 yr |
| `diffusive_ridge_has_no_self_draining_interior_cells` | 0 | exact | required | count of interior cells whose D8 receiver is themselves |

## Scenarios to Demonstrate

- The landscape demo with rivers switched off and a single ridge between two fixed channels, rising into a rounded parabolic crest whose curvature readout settles at −U/D