---
title: "A lava pile spreads on flat ground at Huppert's t^(1/8) rate and a yield-stress pile stops in Nye's square-root profile"
mode: backend
createdAt: "2026-12-31T12:09:56Z"
source: manual
---

## Summary

The lava engine (`crates/simbiguity-lava`) is checked against one analytic answer only, and it checks it on a slope. `jeffreys_sheet_velocity` tests the Jeffreys (1925) sheet velocity on a 5 degree incline, and `flow_stops_at_yield_thickness` tests the critical yield thickness. Nothing checks how a lava pile *spreads* over flat ground, though that is the main thing a viewer sees when a vent stops on a plain. Two exact answers exist for this case. This plan adds both as acceptance tests:

1. **Newtonian spreading (Huppert 1982).** A fixed volume `V` of viscous fluid on a flat bed spreads as the axisymmetric similarity solution of `∂h/∂t = (ρg/3μ)·(1/r)·∂/∂r(r h³ ∂h/∂r)`. The front is at `r_N(t) = 0.8939·(ρ g V³ t / (3μ))^{1/8}` and the centre thickness is `h(0,t) = (3μV / (4π ρ g t))^{1/4}`. Source: H. E. Huppert, "The propagation of two-dimensional and axisymmetric viscous gravity currents over a rigid horizontal surface", *J. Fluid Mech.* 121 (1982) 43–58, doi:10.1017/S0022112082001797. The coefficient `(1024/(81π³))^{1/8} = 0.89391` is Huppert's 0.894.
2. **Bingham stopping shape (Nye 1951 / Liu & Mei 1989).** A pile with yield stress `τ_y` on a flat bed stops where the basal stress `ρ g h |∇h|` equals `τ_y`. That gives the parabolic-root profile `h(r)² = 2τ_y (R − r)/(ρ g)`, with final radius `R = (15 V / (8π √(2τ_y/(ρg))))^{2/5}`. Source: K. F. Liu & C. C. Mei, "Slow spreading of a sheet of Bingham fluid on an inclined plane", *J. Fluid Mech.* 207 (1989) 505–529, doi:10.1017/S0022112089002685, flat-bed limit. Also J. F. Nye, *Proc. R. Soc. A* 207 (1951) 554, for the perfectly plastic profile.

## Investigation

- `LavaParams::isothermal(density, viscosity, yield_stress)` in `crates/simbiguity-lava/src/params.rs` already gives a constant-rheology, cooling-off parameter set. Its doc comment says it is "useful for exact analytical Bingham / Jeffreys benchmarks", so no new physics switches are needed.
- `LavaFlow::new(w, h, &bed, dx, LavaKind::Custom(params))` defaults to `Boundary::Closed`, which conserves volume strictly. `set_initial_sheet(&thickness, temp)` loads any thickness field and records `initial_volume_m3`.
- The face flux (`crates/simbiguity-lava/src/solver_flux.rs`, `bingham::face_bingham_flux`) is driven by the free-surface gradient `d_eta` (bed + thickness). On a flat bed this is exactly the lubrication-theory flux `q = ρ g h³ |∇h| / (3μ)` times the Bingham factor `1 − 1.5r + 0.5r³`. The only difference is that `sin_slope` replaces `tan α` by `sin α`. At the surface slopes here (< 0.1) that changes the flux by under 0.5 %.
- The solver is adaptive explicit (`DIFFUSION_CFL = 0.22` in `solver.rs`). For the Newtonian case below (128 × 128, dx = 1 m, t from 100 s to 8000 s), substeps scale as `h⁻³ ∝ t^{3/4}`. That works out to roughly 5 000 substeps in total, which is affordable inside the normal `crates/simbiguity-lava/tests/acceptance.rs` partition.
- `LavaState::runout_distance_m(ox, oz, min_thickness)` gives the farthest wet cell. Over a grid it is biased upward by up to one cell diagonal. For a front-radius estimate the tests use the area-equivalent radius `√(A_wet/π)` with a 1 mm threshold. The similarity profile `(1 − ξ²)^{1/3}` is so steep at the front that a 1 mm cut sits at `ξ > 0.9999`.
- No existing test touches flat-bed spreading: `grep -rn "Huppert\|1/8" crates/simbiguity-lava` is empty.

## Key Decisions

- **Start the Newtonian run on the similarity profile, not a cylinder.** Initialising with Huppert's own `h(r, t₀)` at `t₀ = 100 s` removes the virtual-origin offset a dam-break cylinder would add. Any drift in `r_N(t)/r_N(t₀)` is then solver error, not transient.
- **Physical numbers are basalt-like and match the existing Jeffreys test:** `ρ = 2600 kg/m³`, `μ = 1000 Pa·s`, `V = 1000 m³`. At `t₀ = 100 s`, `r_N = 27.706 m` and `h(0) = 0.5531 m`. At `t = 8000 s`, `r_N = 47.914 m` and `h(0) = 0.18495 m`. The ratio `r_N(8000)/r_N(100) = 80^{1/8} = 1.72895`.
- **Bingham case:** `τ_y = 1000 Pa`, same `ρ` and `V`. It is released as a cylinder of radius 8 m and height 4.974 m, which is narrower and taller than the final shape, so it must spread to stop. Predicted `R = 21.452 m` and `h(0) = √(2τ_y R/(ρg)) = 1.2970 m`. Run until `max_speed() < 1e-6 m/s`.
- **Tolerances are fixed up front and never loosened.** If a required row fails, the solver gets fixed, not the tolerance.
- **Grid refinement is evidence.** A dx = 2 m copy of the Newtonian run must show a larger front error than dx = 1 m. This rules out a tolerance that is only being met by luck.

## Implementation

### 1. Similarity-profile helper (test-local)

**File**: `crates/simbiguity-lava/tests/acceptance.rs`

Add a small `huppert_axisymmetric(r, t, rho, mu, volume) -> f64` helper. It uses the Barenblatt form `h = τ^{-1/4}(C − (3/64) r² τ^{-1/4})₊^{1/3}` with `τ = ρ g t/(12μ)` and `C = (V/(16π))^{3/4}`. Also add `huppert_front(t, …)`, using the `0.89391` coefficient. Both are used only by the tests, so they stay test-local (no premature public API).

### 2. `huppert_axisymmetric_front_spreads_as_t_to_the_eighth`

Build a 128 × 128 flat bed (dx = 1 m) with `LavaParams::isothermal(2600, 1000, 0)`. Load the profile at `t₀ = 100 s`, centred on the grid, then step to `t = 8000 s`. Record the area-equivalent front radius at `t₀`, 1000 s and 8000 s, plus the centre thickness and stored volume. Print the simulated and analytic values side by side.

### 3. `huppert_front_error_shrinks_with_grid_refinement`

Run the same case at dx = 2 m (64 × 64) and at dx = 1 m, and assert the front-radius error shrinks.

### 4. `bingham_pile_stops_in_the_nye_profile`

Use the same grid with `τ_y = 1000 Pa`. Release the cylinder and run until it stops. Compare the final radius, the centre height and the profile `h(r)` for `r ≤ 0.8 R` (azimuthally averaged in 1 m bins) against `√(2τ_y (R − r)/(ρg))`.

### 5. Capability and model-card wiring

Add the three tests to the `proves` list in `crates/simbiguity-lava/capabilities/depth-averaged-bingham-jeffreys-lava-gravity-current.toml` (next to `jeffreys_sheet_velocity`), or add a sibling flat-bed-spreading capability file, so the model card lists them. Register the tests.

## Reused existing code

- `LavaParams::isothermal`, `LavaFlow::new`, `set_initial_sheet`, `stored_volume_m3`, `max_speed`, `thickness()` (crates/simbiguity-lava)
- The `pub const GRAVITY: f64 = 9.81` defined in `crates/simbiguity-lava/src/bingham.rs`
- The acceptance-test layout and print-both style of `jeffreys_sheet_velocity`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `huppert_axisymmetric_front_spreads_as_t_to_the_eighth` | 1.72895 | 2% | required | r_N(8000 s) / r_N(100 s) = 80^(1/8) (Huppert 1982) |
| `huppert_axisymmetric_front_spreads_as_t_to_the_eighth` | 47.914 m | 3% | required | front radius at t = 8000 s |
| `huppert_axisymmetric_front_spreads_as_t_to_the_eighth` | 0.18495 m | 3% | required | centre thickness at t = 8000 s |
| `huppert_axisymmetric_front_spreads_as_t_to_the_eighth` | 0 | 1e-9 | required | relative stored-volume change (closed boundary) |
| `huppert_front_error_shrinks_with_grid_refinement` | ≥ 1.5 | — | target | front error at dx = 2 m ÷ error at dx = 1 m |
| `bingham_pile_stops_in_the_nye_profile` | 21.452 m | 5% | required | final radius R = (15V / (8π√(2τ_y/ρg)))^(2/5) |
| `bingham_pile_stops_in_the_nye_profile` | 1.2970 m | 5% | required | final centre height √(2τ_y R/(ρg)) |
| `bingham_pile_stops_in_the_nye_profile` | ≤ 0.05 | — | target | max relative profile error for r ≤ 0.8 R |

## Scenarios to Demonstrate

- A basalt-viscosity pile on a flat plain at t = 100 s, 1000 s and 8000 s, overlaid on Huppert's similarity curve (the test prints both)
- A log–log plot of front radius against time with slope 1/8
- A yield-stress pile frozen in its final √(R − r) profile beside the Nye curve