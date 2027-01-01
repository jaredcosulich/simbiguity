---
title: "The cylinder wake sheds a Karman vortex street at Williamson's Strouhal number 0.164 at Re 100 and stays steady at Re 40"
mode: backend
createdAt: "2027-01-01T00:33:04Z"
source: manual
---

## Summary

The stable-fluids engine (`crates/simbiguity-fluids/src/stable.rs`) is checked against the Ghia, Ghia & Shin lid-driven cavity, plane Poiseuille flow, Taylor–Green decay and the Martin–Moyce dam break. None of these is an *unsteady* flow, and none has flow around an obstacle. The classic unsteady benchmark is the wake of a circular cylinder. Below Re ≈ 47 the wake is steady. Above it, vortices peel off alternately from each side and form a Kármán street at a frequency fixed by the Strouhal number St = f·D/U. Williamson's universal fit to laminar-shedding experiments (Williamson, *Annu. Rev. Fluid Mech.* 28 (1996) 477–539, eq. for 49 < Re < 178) is:

```text
St(Re) = −3.3265/Re + 0.1816 + 1.6×10⁻⁴·Re
```

That gives **St = 0.1643 at Re = 100** and **St = 0.1834 at Re = 150**. Two-dimensional computations at Re = 100 agree: Park, Kwon & Choi (*KSME Int. J.* 12 (1998) 1200–1205) report St = 0.165, mean drag coefficient C_D = 1.33 and lift amplitude C_L' = 0.332.

This plan builds a 2D cylinder-in-a-channel scene from the engine's solid cells, inflow and open boundaries. It then measures the shedding frequency from the lift force and checks it against those values.

## Investigation

- **Boundaries exist.** `Boundary::Inflow(f64)` and `Boundary::Open` (`crates/simbiguity-fluids/src/grid/boundary.rs`) give a uniform inlet and a zero-pressure outlet. `Boundary::Periodic` on the sides removes the wall boundary layers a closed channel would add. Solid cells come from `Fluid::set_solid` / `Fluid::add_solid_box` (`crates/simbiguity-fluids/src/stable.rs`), and the projection already keeps every solid face at zero velocity.
- **The viscous path is validated.** The Ghia test in `crates/simbiguity-fluids/tests/validation.rs` runs a 2D box (one cell deep) at Re = 100 with `Advection::MacCormack` and `viscosity = 0.01`, and lands inside 5% on all three centreline extrema. The cylinder harness copies its shape: a `crates/simbiguity-fluids/tests/validation/karman.rs` (new) module beside `crates/simbiguity-fluids/tests/validation/ghia.rs` and `crates/simbiguity-fluids/tests/validation/martin_moyce.rs`.
- **The cylinder is a staircase.** It is a disc of solid cells. With D = 24 cells the staircase error in the effective diameter is about 1 to 2%, which Strouhal sees directly. The harness states D_eff (solid-cell area → equivalent diameter) and uses it in both Re and St, so it does not hide this.
- **Force from the pressure field.** No drag or lift readout exists. Lift and drag are the surface integrals of pressure over the faces between fluid cells and cylinder cells, plus the viscous shear on those faces. The harness adds that integral as a test-side helper. It becomes an engine function only if the demo needs it (Step 3).
- **Shedding is tripped deterministically.** A perfectly symmetric setup can stay symmetric for a long time. A one-off, seeded transverse velocity kick of 1% of U in the near wake at t = 0 starts the instability. The measured frequency does not depend on the kick.

## Key Decisions

- **Domain and resolution.** The domain is 24 D long by 12 D across (blockage 8%), with the cylinder 6 D from the inlet and D = 24 cells, so the grid is 576 × 288 × 1. Inflow is U = 1 on the left, open on the right, and periodic on the sides. Re = U·D_eff/ν. The test runs 60 D/U of settling time, then measures over at least 8 shedding cycles. Whether a 16 D wide variant is needed to bring blockage under 6% is decided empirically, and the finding is reported.
- **Frequency from lift zero crossings.** St = D_eff / (U · mean period between upward zero crossings of C_L). Cycle-to-cycle spread must be under 1% before the value is trusted. This is the periodic-state check, the same idea as Ghia's steady-state check.
- **MacCormack advection.** First-order semi-Lagrangian advection is too diffusive to shed at Re = 100 on this grid. The test runs with `Advection::MacCormack` and prints the semi-Lagrangian result beside it as a baseline, the same pattern as the Ghia test.
- **Runtime.** The test is `#[ignore = "validation"]` if it takes longer than the partition's per-test budget, in the same way as the existing long validation runs, and it is listed in the realtime/validation runner patterns so it still runs in CI.
- **Tolerances do not move.** If the staircase cylinder misses ±4%, the fix is a finer D or a cut-cell face-fraction boundary, not a wider band.

## Implementation

### 1. Cylinder harness

**File**: `crates/simbiguity-fluids/tests/validation/karman.rs` (new)

This has `run_cylinder(re, d_cells, advection) -> CylinderRun`, holding the `Fluid`, the C_L and C_D time series, D_eff and the settled flag. It also has the helpers `solid_disc`, `pressure_and_shear_force`, `upward_zero_crossings` and `strouhal`, each with a unit test (for example, the zero-crossing helper on a pure sine recovers its period to 1e-9).

### 2. Acceptance tests

**File**: `crates/simbiguity-fluids/tests/validation.rs`

These are the tests in Acceptance Values, registered with descriptions.

### 3. Demo scene

**Files**: `crates/simbiguity-fluids-wasm/src/tank.rs`, `site/demos/fluids/`

Add a "Cylinder wake" preset to the 2D tank, with dye injected upstream so the street is visible. It has a Re slider (40 to 150) and a readout of the measured St beside Williamson's value. The preset needs an `it()` case in the fluids demo tests pinning that it is listed and reads out St.

## Reused existing code

- `Fluid`, `FluidParams`, `Grid`, `Boundaries`, `Boundary::{Inflow, Open, Periodic}`, `Advection::MacCormack`, `Fluid::set_solid` (`crates/simbiguity-fluids/src/`)
- The Ghia harness structure and its steady-state and printing helpers (`crates/simbiguity-fluids/tests/validation/ghia.rs`)
- The 2D tank preset and dye plumbing in `crates/simbiguity-fluids-wasm/src/tank.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cylinder_wake_re40_stays_steady` | ≤ 0.01 | — | required | C_L amplitude after 60 D/U; below onset (≈ 47) there is no shedding |
| `cylinder_wake_re100_strouhal_matches_williamson` | 0.1643 | ±4% | target | Williamson 1996 fit; D_eff = 24-cell disc, MacCormack |
| `cylinder_wake_re150_strouhal_matches_williamson` | 0.1834 | ±4% | target | same fit at Re = 150 |
| `cylinder_wake_strouhal_rises_with_re` | > 0 | — | required | St(150) − St(100) > 0, the measured trend |
| `cylinder_wake_re100_mean_drag_matches_park_1998` | 1.33 | ±10% | target | mean C_D over the measured cycles |
| `cylinder_wake_re100_lift_amplitude_matches_park_1998` | 0.332 | ±15% | target | C_L' peak amplitude |
| `cylinder_wake_shedding_is_periodic` | ≤ 1% | — | required | cycle-to-cycle period spread across 8 cycles at Re = 100; the periodic-state check |

## Scenarios to Demonstrate

- The fluids tank's Cylinder wake at Re = 40: two still eddies sit behind the cylinder
- The same at Re = 100: the Kármán street, with the readout showing St ≈ 0.16 beside Williamson's 0.164
- Sliding Re to 150: vortices shed faster and St climbs toward 0.18