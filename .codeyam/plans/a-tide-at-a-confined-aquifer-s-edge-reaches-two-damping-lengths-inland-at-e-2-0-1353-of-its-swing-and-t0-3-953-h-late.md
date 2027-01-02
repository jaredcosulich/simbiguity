---
title: "A tide at a confined aquifer's edge reaches two damping lengths inland at e^-2 = 0.1353 of its swing and t0/π = 3.953 h late, as Ferris (1951) predicts"
mode: backend
createdAt: "2027-01-02T00:30:18Z"
source: manual
---

## Summary

The transient aquifer solver (`Aquifer::step_transient`, `crates/simbiguity-groundwater/src/aquifer/solver.rs`) is checked against Theis drawdown around a pumped well (`crates/simbiguity-groundwater/tests/theis.rs`), the Cooper–Jacob slope, and Dupuit's steady mound (`crates/simbiguity-groundwater/tests/acceptance.rs`). All of those are driven by wells or recharge. Nothing checks how the solver responds when a boundary head changes over time. That is what a river stage or a tide does to a real aquifer, and what the caves demo's hillside shows.

There is a classic closed form for this. Ferris (1951) and Jacob (1950) treat a confined aquifer whose edge is held at a sinusoidal tide `h₀ + A sin(2πt/t₀)`. At distance x inland the head swings at the same period with amplitude and lag

A(x) = A · exp(−x / L_d),  lag(x) = (x / L_d) · t₀ / (2π),  L_d = √(t₀ · T / (π · S)).

For a semidiurnal tide `t₀ = 12.42 h = 44 712 s`, `T = K·b = 1e-4 m/s × 10 m = 1e-3 m²/s` and `S = 1e-4`, the damping length is **L_d = 377.26 m**. At x = 2·L_d the swing is **e⁻² = 0.13534** of the tide, and it peaks **t₀/π = 14 232 s = 3.9534 h** late.

## Investigation

- **Boundary timing.** Backward Euler solves for heads at t_{n+1}, so the driven edge is set to the tide at t_{n+1} (via `set_left_head`) before each `step_transient`. Changing a fixed head's value without changing which cells are fixed does not call `invalidate_factorization`, so the `SparseLu` factor is reused. Check that the right-hand side really picks up the new value each step. A cached right-hand side would freeze the tide, and this test is the first to expose that.
- **Time-discretisation error.** Backward Euler replaces iω with (1 − e^(−iωdt))/dt. At dt = t₀/720 (62.1 s) this lowers the amplitude at 2·L_d by about 0.45% and shortens the lag by about 0.2%. Both sit inside the tolerances below, which is why those tolerances are ±2% and not tighter. If the measured amplitude misses by more, look at how the storage term `storativity · dx · dy / dt_s` pairs with the face conductances.
- **Far boundary.** The strip is 4 km long (10.6 L_d). The unfixed right edge is no-flow, and whatever reflects from it reaches 2·L_d attenuated by about e⁻¹⁹. Confirm at execution that an unfixed edge is no-flow in `compute_face_conductances`.
- **Settling.** The start-up transient diffuses out in about x²S/T ≈ 1.3 t₀ at 2·L_d. The test runs six tides before it measures anything.

## Key Decisions

- **The solver changes, not the expected value.** L_d, e⁻² and t₀/π are computed in the test from the config and checked against the table values to 1e-4. A miss means the transient solver or its boundary handling is wrong.
- **Measure by harmonic analysis, not by peak-picking.** Over tides 7–8, the head at x is projected onto sin and cos at ω = 2π/t₀. That gives amplitude and phase. x is interpolated linearly between cell centres (the error is about (dx/L_d)²/8, roughly 1e-4).
- **No existing check loosens.** `grid_well_matches_theis` stays at ±3%, `late_drawdown_follows_cooper_jacob_slope` at ±2%, and `dupuit_water_table_mound` at ±1%. `alloc_free.rs` must still show a warm `step_transient` allocating nothing.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-groundwater/tests/tidal.rs` (new)

Build a `400 × 1` strip: `AquiferConfig::new(400, 1, 10.0, AquiferMode::Confined { thickness_m: 10.0 }, 1e-4)` with `storativity = 1e-4` and `initial_head_m = 50.0`. Drive the left edge with a 1 m tide. Step at dt = t₀/720 for eight tides.

- `tidal_amplitude_two_damping_lengths_inland_matches_ferris`: A(2·L_d)/A.
- `tidal_amplitude_one_damping_length_inland_matches_ferris`: A(L_d)/A.
- `tidal_lag_two_damping_lengths_inland_matches_ferris`: the phase lag at 2·L_d, converted to seconds.
- `tidal_lag_grows_linearly_inland`: lag(2·L_d)/lag(L_d).

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-groundwater/src/aquifer/solver.rs`, `crates/simbiguity-groundwater/src/aquifer/mod.rs`

The likely suspects, in order, are a fixed-head value that never reaches the right-hand side after the first factorisation, then the storage term, then the face transmissivity in confined mode.

### 3. Capability text

**File**: `crates/simbiguity-groundwater/capabilities/darcy-aquifer-wells-and-springs.toml`

Add Ferris (1951) to `references`, add the tidal result to `description`, and add the new tests to `proves`.

## Reused existing code

- `Aquifer::{new, set_left_head, step_transient, head_at, heads}` (`crates/simbiguity-groundwater/src/aquifer/mod.rs`, `crates/simbiguity-groundwater/src/aquifer/solver.rs`)
- `AquiferConfig::new`, `AquiferMode::Confined` (`crates/simbiguity-groundwater/src/aquifer/types.rs`)
- The step-schedule helpers in `crates/simbiguity-groundwater/tests/theis.rs`, as a model for the new file

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `tidal_amplitude_two_damping_lengths_inland_matches_ferris` | 0.13534 | ±2% | required | e⁻² at x = 2·L_d = 754.5 m; L_d = √(t₀T/(πS)) = 377.26 m |
| `tidal_lag_two_damping_lengths_inland_matches_ferris` | 14232 | ±2% | required | s (3.9534 h) = t₀/π |
| `tidal_amplitude_one_damping_length_inland_matches_ferris` | 0.36788 | ±2% | target | e⁻¹ at x = L_d |
| `tidal_lag_grows_linearly_inland` | 2.000 | ±2% | target | lag(2·L_d)/lag(L_d): the tide moves inland at constant speed |

## Scenarios to Demonstrate

- The caves demo's hillside aquifer beside a tidal river: the water table in a well near the bank rises and falls with the tide, smaller and later at a well farther inland