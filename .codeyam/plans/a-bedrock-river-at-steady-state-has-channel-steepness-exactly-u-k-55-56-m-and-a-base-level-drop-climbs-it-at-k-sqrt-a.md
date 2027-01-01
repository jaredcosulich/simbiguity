---
title: "A bedrock river at steady state has channel steepness exactly U/K = 55.56 m, and a base-level drop climbs it at K sqrt(A), reaching the head in relief over uplift = 1.492 Myr"
mode: backend
createdAt: "2027-01-01T06:50:09Z"
source: manual
---

## Summary

The Braun–Willett stream-power solver in `crates/simbiguity-terrain/src/stream_power.rs` solves ∂h/∂t = U − K·A^m·S^n. It is checked only for the *shape* of its steady state: `steady_state_slope_area_exponent` (`crates/simbiguity-terrain/tests/acceptance.rs`) fits the slope–area exponent θ = −m/n = −0.5 to ±0.05 on a noisy 48 × 48 landscape. Nothing pins the absolute steepness of the channel, or how fast the river responds to a change in its base level. Both have exact answers for n = 1 (Whipple & Tucker 1999, *J. Geophys. Res.* 104(B8):17661; Rosenbloom & Anderson 1994, *J. Geophys. Res.* 99(B7):14013):

```text
Steady state:   U = K·√A·S          →   channel steepness k_s = S·√A = U/K
Transient:      ∂h/∂t = U − K·√A·∂h/∂x    (n = 1: a kinematic wave)
                a knickpoint climbs upstream at celerity C(x) = K·√A(x)
                and reaches distance x at τ(x) = ∫₀ˣ dx' / (K·√A(x'))
```

This plan builds a single straight bedrock channel and pins both.

For sandstone (K = 1.8 × 10⁻⁵ yr⁻¹, `RockKind::Sandstone` in `crates/simbiguity-terrain/src/layers.rs`), U = 1 mm/yr, a 200-cell channel with Δx = 100 m, and A_j = (201 − j) cells of 100 m × 100 m for channel cell j = 1..200 (j = 1 next to the outlet), the values below were computed while writing this plan:

- **Steepness:** k_s = U/K = **55.555556 m** in every cell. The slope runs from 0.039284 at the outlet (A = 200 cells) to 0.555556 at the head (A = 1 cell).
- **Relief:** h_head = Σⱼ U·Δx / (K·√Aⱼ) = **1,492.180964 m**.
- **Knickpoint arrival** after a 50 m base-level drop: τ(cell 50) = **210,217.35 yr**, τ(cell 100) = **459,425.20 yr**, τ(cell 150) = **783,715.74 yr** and τ(head) = **1,492,180.96 yr**.
- **Identity:** τ(head) = h_head / U. The river's response time is its relief divided by the uplift rate.

## Investigation

- **The implicit scheme's steady state is exact.** At steady state the n = 1 fast path (`step_stream_power_linear_uniform`) has h_new = h, so U·dt = α·(h − h_r) with α = K·√A·dt/Δx. That is U = K·√A·S exactly, for any dt. A scratch rerun of the update, from a flat start with dt = 10⁴ yr over 20 Myr, gives k_s between 55.555555555553 and 55.555555555557 in every cell, and the profile within 5.6 × 10⁻¹⁵ of the sum above. At 2 Myr it is still 4 × 10⁻⁵ off, so the test must run ≥ 20 Myr.
- **The mean arrival time is exact for the implicit scheme too.** Backward-Euler upwinding smears the knickpoint, so the half-drop time depends on dt. But the *mean* delay through each cell is exactly Δx/(K·√A), because 1/(1 + α) is a geometric filter with mean 1/α steps. Defining the arrival as τ = Σₙ dt·(1 − dropₙ/Δz), with the drop measured against the steady profile, the same scratch rerun matches the sums above to 2.5 × 10⁻¹³ at dt = 100 yr and to 3.4 × 10⁻¹³ at dt = 1,000 yr. Uplift keeps running during the transient. The n = 1 equation is linear, so the steady profile and the wave superpose.
- **Against the continuum integral.** With A(x) = (L + Δx − x)·Δx the integral gives τ(cell 100) = 458,619 yr (−0.18 %) and τ(head) = 1,464,161 yr (−1.9 %). The difference is the piecewise-constant area of the top few cells, not solver error. So the discrete sums are the expected values, and the continuum is reported beside them.
- **Building a single channel on the D8 grid.** `compute_raw_d8_receivers` (`crates/simbiguity-terrain/src/d8.rs`) makes every border cell an outlet, fixed in height (the fast path skips r == i). So a 3 × 202 grid with its left and right columns, top row and outlet-row corners at 10⁶ m, and only cell (1, 0) at base level, leaves one interior column (1, 1..200) that drains straight down to (1, 0). Each cell's steepest D8 neighbour is the one below it. The walls are never receivers. A start of h = 10⁻³·y m keeps the column pit-free, so Priority-Flood never reroutes it.

## Key Decisions

- **The steady-state steepness is `required`** at ±0.1 %. A stream-power river whose steepness is not U/K is solving the wrong equation. The 10⁻⁹ band is `target`.
- **The knickpoint is measured by its mean arrival**, not by a threshold crossing. This is the quantity the implicit scheme gets exactly, so the test can pin it tightly and at two time steps, without a tolerance that hides solver drift.
- **The test drives the solver directly.** It uses `FlowWorkspace::route_d8` plus `step_stream_power` with `Layers::uniform(RockKind::Sandstone)`, as `hillslope_diffusion_matches_gaussian` drives its solver directly. Hillslope diffusion and talus are not in the loop.
- **No existing expectations change.**

## Implementation

### 1. Acceptance tests

**New file**: `crates/simbiguity-terrain/tests/stream_power_analytic.rs`

The file holds a `single_channel(n_cells, cell_size) -> Vec<f64>` fixture (the walled 3-wide grid above), a `run_stream_power(heights, years, dt)` loop that calls `route_d8` then `step_stream_power` every step, and the tests in Acceptance Values. The knickpoint tests start from the converged steady profile, drop cell (1, 0) by 50 m, and accumulate τ per cell over 3 Myr.

### 2. Readout on the landscape demo

**Files**: `crates/simbiguity-terrain-wasm/src/`, `site/demos/landscape/`

The landscape demo's river readout gains "channel steepness k_s = S·√A", averaged over cells with A ≥ 4 cells, beside U/K for the current rock and uplift. A bridge test pins that the readout equals U/K to 0.5 % on the plateau preset after 20 Myr with diffusion off.

### 3. Capability card

**File**: `crates/simbiguity-terrain/capabilities/implicit-stream-power-river-incision-braun-willett-2013.toml`

Add k_s = U/K, the knickpoint celerity K·√A and the τ = relief/U identity to `proves`, with Whipple & Tucker (1999) in the references.

## Reused existing code

- `step_stream_power`, `StreamPowerParams`, `measure_slope_area_exponent` (`crates/simbiguity-terrain/src/stream_power.rs`)
- `FlowWorkspace::new`, `FlowWorkspace::route_d8` (`crates/simbiguity-terrain/src/flow.rs`)
- `Layers::uniform`, `RockKind::erodibility` (`crates/simbiguity-terrain/src/layers.rs`)
- The direct-solver pattern of `hillslope_diffusion_matches_gaussian` (`crates/simbiguity-terrain/tests/acceptance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `steady_channel_steepness_is_uplift_over_erodibility` | 55.555556 | ±0.1% | required | m; S·√A in every channel cell, sandstone K = 1.8e-5 /yr, U = 1e-3 m/yr, 200 cells × 100 m, dt = 1e4 yr, 20 Myr |
| `steady_channel_steepness_is_uplift_over_erodibility` | 55.555556 | ±1e-9 | target | same run, relative, worst cell |
| `steady_channel_relief_matches_stream_power_sum` | 1492.180964 | ±1e-9 | target | m; head-cell elevation above base level, relative |
| `knickpoint_reaches_mid_channel_at_kinematic_wave_time` | 459425.20 | ±1e-6 | target | yr; mean arrival at cell 100 after a 50 m base-level drop, dt = 100 yr, relative |
| `knickpoint_reaches_channel_head_at_relief_over_uplift` | 1492180.96 | ±1e-6 | target | yr; mean arrival at cell 200; equals h_head / U |
| `knickpoint_arrival_does_not_depend_on_time_step` | 1.0 | ±1e-9 | target | τ(cell 150) at dt = 1,000 yr ÷ τ at dt = 100 yr |
| `knickpoint_celerity_grows_with_drainage_area` | 210217.35 | ±1e-6 | target | yr; mean arrival at cell 50 (fastest reach, largest A) |

## Scenarios to Demonstrate

- The landscape demo's plateau preset at steady state with its river readout "k_s = 55.6 m (U/K = 55.6 m)"
- A long profile of the single test channel drawn from the outlet to the head, with the closed-form steady profile dashed over it
- The same channel after a 50 m base-level drop, at 0.2, 0.46, 0.78 and 1.49 Myr, with the knickpoint reaching cells 50, 100, 150 and the head on schedule