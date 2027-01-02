---
title: "Steady river flow of 4.42 m²/s over a 20 cm shoal dips to Bernoulli's exact crest depth 1.70735 m with the discharge uniform to 1%, as Goutal & Maurel's benchmark requires"
mode: backend
createdAt: "2027-01-02T07:39:52Z"
source: manual
---

## Summary

The shallow-water river solver (`crates/simbiguity-rivers/src/field.rs`, MUSCL–HLL with hydrostatic reconstruction in `crates/simbiguity-rivers/src/muscl.rs` and `crates/simbiguity-rivers/src/reconstruct.rs`) is checked against dam breaks (Ritter, Stoker, Martin & Moyce), Thacker's oscillating bowl, a hydraulic jump on a flat bed, Manning uniform flow, and **lake at rest** over bumpy beds. Nothing checks **water that keeps moving over an uneven bed and settles into a steady state**: the everyday case of a river running over a shoal. That is a different balance from lake at rest. There the bed-slope source cancels the hydrostatic pressure of still water. Here it has to cancel the pressure *and* the momentum flux of moving water, and it has to hold the discharge `hu` uniform along the channel. A well-balanced correction that is exact only at rest, or a bed source applied at the wrong face, would leave every existing test green and still put a false dip or hump over the shoal.

The benchmark is Goutal & Maurel's (1997) subcritical flow over a parabolic bump (also SWASHES, Delestre et al. 2013, §4.1.1): a 25 m frictionless channel with bed **z_b = 0.2 − 0.05(x − 10)²** for 8 < x < 12 (else 0), inflow discharge **q = 4.42 m²/s**, tailwater depth **2 m**. The steady state is exact:

- **Mass:** hu = q everywhere.
- **Energy (Bernoulli, no friction):** h + q²/(2gh²) + z_b = E = 2 + q²/(2g·2²) = **2.248935 m**.

So the depth over the crest is the subcritical root of **h + q²/(2gh²) + 0.2 = E: h = 1.707347 m**, with the free surface at **1.907347 m**, dipping **0.092653 m** below the far-field level even though the bed rises 0.2 m. At x = 9 m and 11 m (z_b = 0.15) the depth is **1.787185 m**. Upstream and downstream the depth returns to exactly **2 m** (the Froude number is 0.499 upstream and 0.633 on the crest, so nothing chokes; critical depth (q²/g)^{1/3} = 1.258 m is never reached).

## Investigation

- **Values** come from a scratch python3 root-solve of the Bernoulli relation. The same script ran a **first-order** HLL with Audusse hydrostatic reconstruction (the lower-accuracy half of the engine's scheme), dx = 0.1 m, CFL 0.9, inflow ghost at (2 m, 2.21 m/s), tailwater ghost at 2 m, to t = 300 s from still water at the 2 m level: crest depth **1.708687 m (+0.08%)** at the nearest cell centre, discharge between **4.4168 and 4.4382 m²/s (−0.07% … +0.41%)**, upstream depth 2.00144 m. At dx = 0.05 m those errors halved. The engine's MUSCL reconstruction should do at least as well.
- **The boundaries fit.** `Boundary::FixedInflow { depth, velocity }` on the west edge with (2.0, 2.21) and `Boundary::FixedDepth { depth: 2.0 }` on the east edge match the exact steady state, because frictionless subcritical flow has the same depth far upstream and far downstream. `hydraulic_jump_depth_ratio` in `field.rs` already drives a 1-row channel with these two boundaries.
- **The API reaches it.** `RiverField::new(250, 1, &bed, 0.1, 0.0)` (Manning n = 0), `fill_to_surface(2.0)`, `set_boundaries`, `step_dt`, and `state().depth()` / `state().hu()` / `depth_at`.
- **Not already covered.** No test in `crates/simbiguity-rivers` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a steady flow over a bump, a Bernoulli depth, a uniform-discharge check on an uneven bed, or the Goutal benchmark. Existing bump tests are lake-at-rest only.

## Key Decisions

- **The closed form is the target.** Expected values come from the Bernoulli root, not from a finer run.
- **Run to steady state from still water.** Start with the channel filled to the 2 m level at rest and step 300 s; the transient leaves through both boundaries.
- **Fix the well-balancing, not the tolerance.** If a required row misses, check the Audusse interface depths and the bed-slope correction in `reconstruct.rs` / `muscl.rs` for moving water.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-rivers/tests/steady_bump.rs` (new)

Helper `run_goutal_bump() -> RiverField`: 250 × 1 cells, dx = 0.1 m, the parabolic bump, Manning 0, filled to 2 m, west `FixedInflow { depth: 2.0, velocity: 2.21 }`, east `FixedDepth { depth: 2.0 }`, north/south `Closed`, stepped 300 s.

- `subcritical_flow_over_a_bump_dips_to_the_bernoulli_crest_depth`: `depth_at(10.0, 0.05)`.
- `flank_depth_at_nine_metres_matches_bernoulli`: also checks 11 m.
- `steady_discharge_is_uniform_over_the_bump`: max |hu − 4.42| over all cells.
- `depth_returns_to_two_metres_either_side_of_the_bump`: cells at x = 4 m and 20 m.
- `steady_flow_over_the_bump_has_stopped_changing`: max |Δh| over the last 10 s.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-rivers/src/reconstruct.rs`, `crates/simbiguity-rivers/src/muscl.rs`, `crates/simbiguity-rivers/src/field.rs`

### 3. Capability text

**File**: `crates/simbiguity-rivers/capabilities/rivers-shallow-water-hydraulic-jump.toml`

Add steady subcritical flow over a shoal (Bernoulli depth, uniform discharge) to `description` and the new tests to `proves`.

## Reused existing code

- `RiverField::{new, fill_to_surface, set_boundaries, step_dt, depth_at}`, `RiverState::{depth, hu}`, `Boundary::{FixedInflow, FixedDepth, Closed}` (`crates/simbiguity-rivers/src/field.rs`)
- `GRAVITY` (`crates/simbiguity-rivers/src/wetdry.rs`)
- The 1-row channel set-up of `hydraulic_jump_depth_ratio` (`crates/simbiguity-rivers/src/field.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `subcritical_flow_over_a_bump_dips_to_the_bernoulli_crest_depth` | 1.707347 m | ±0.5% | required | root of h + q²/(2gh²) + 0.2 = 2.248935; first-order check 1.708687 |
| `flank_depth_at_nine_metres_matches_bernoulli` | 1.787185 m | ±0.5% | required | z_b = 0.15; same at 11 m |
| `steady_discharge_is_uniform_over_the_bump` | 4.42 m²/s | ±1% | required | every cell; first-order check −0.07% … +0.41% |
| `depth_returns_to_two_metres_either_side_of_the_bump` | 2.000 m | ±0.2% | required | x = 4 m and 20 m; first-order check 2.00144 upstream |
| `steady_flow_over_the_bump_has_stopped_changing` | 0 m | ≤ 1e-4 m | required | max change over the last 10 s |

## Scenarios to Demonstrate

- The river demo's channel over a 20 cm shoal at a steady 4.42 m²/s: the water surface dips 9 cm over the shoal instead of rising with it, and the water runs fastest (2.59 m/s) right over the top.