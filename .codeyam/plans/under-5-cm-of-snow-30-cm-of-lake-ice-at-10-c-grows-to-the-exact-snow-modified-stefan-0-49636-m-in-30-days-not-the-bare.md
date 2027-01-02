---
title: "Under 5 cm of snow, 30 cm of lake ice at −10 °C grows to the exact snow-modified Stefan 0.49636 m in 30 days, not the bare 0.67998 m"
mode: backend
createdAt: "2027-01-02T04:59:31Z"
source: manual
---

## Summary

The ice column (`IceColumn` in `crates/simbiguity-ice/src/column.rs`) is checked against the bare-ice Stefan law (`column_solver_matches_stefan`, ±3%, from zero ice) in `crates/simbiguity-ice/tests/acceptance.rs`. Snow is checked only through closed-form helpers: `snow_equivalent_ice_thickness` checks `snow_equivalent_ice_m` and the column's *reported* equivalent thickness at t = 0, and `snow_flooding_threshold` checks freeboard. No test runs the column **under snow** and compares the grown ice with the snow-modified Stefan law. That law is the reason snow matters on a lake: a few centimetres of snow slow ice growth by more than half.

With snow depth h_s of conductivity k_s on ice of conductivity k_i, surface held at T_air, and water at the freezing point, quasi-steady conduction gives ρL dh/dt = k_i ΔT / (h + r) with r = (k_i/k_s)·h_s, the ice-equivalent snow thickness. It integrates exactly:

  **(h + r)² = (h₀ + r)² + 2 k_i ΔT t / (ρ L)**

With the crate's constants (k_i = 2.2 W/(m·K), ρ = 917 kg/m³, L = 334 kJ/kg), ΔT = 10 K, h₀ = 0.30 m, and 5 cm of snow at k_s = 0.20 W/(m·K) (r = 0.55 m):

- after 30 days: **h = 0.496359 m**. Bare ice under the same forcing reaches 0.679976 m.
- after 60 days: **h = 0.661295 m** (bare 0.913638 m).
- the ice–snow interface temperature at 30 days is −ΔT·(h/k_i)/(h/k_i + h_s/k_s) = **−4.7437 °C**.

This needs no flooding. The flooding threshold for 0.30 m of 917 kg/m³ ice under 300 kg/m³ snow is (1000 − 917)·0.30/300 = 0.083 m, above the 0.05 m of snow, and it only rises as the ice thickens.

## Investigation

- **Values** come from a scratch python3 check of the closed form. The same check composed the engine's per-substep update (`shifted = h₀ + r_over`, `dh = √(shifted² + 2k_iΔT·dt/(ρL)) − shifted`) over 720 one-hour substeps, and it reproduced 0.4963592058 m to 1e-13. The root is the exact flow map of the quasi-steady ODE, so composing it is exact at any substep length. A mismatch beyond roundoff can only come from wiring: the snow resistance term, the substep loop, a spurious water heat flux, or flooding or brine side effects.
- **Forcing overrides snow properties.** `step_with_forcing` copies `forcing.snow_density_kg_m3` and `forcing.snow_conductivity_w_m_k` into the state every step. So the test sets k_s = 0.20 and ρ_s = 300 in both `ColumnConfig` and `ColumnForcing`, with `snowfall_m_per_day = 0`.
- **No water heat flux.** With `initial_temp_c = 0`, `initial_salinity_psu = 0`, `freezing_point(0, 0)` is exactly 0 (`crates/simbiguity-ice/src/water.rs`). `q_w = ICE_WATER_TRANSFER_W_M2_K·(t0 − tf).max(0)` is then zero, and `bulk_ice_salinity_psu` returns 0, so no brine is rejected.
- **The interface temperature is reported.** `step_cold_ice_growth` sets `ice_surface_temp_c = tf − ΔT·r_ice/r_tot`, the ice–snow interface temperature of the linear profile.
- **Not already covered.** No test or plan under `.codeyam/plans/` or `.codeyam/plans/completed/` runs the column under fixed snow. The completed ice plan (`freezing-lakes-and-sea-ice-...`) pins only the helper values.

## Key Decisions

- **The closed form is the target, with a tight tolerance.** The engine's update is the exact flow map, so a 0.1 mm band is still about 1,800 times smaller than the snow-versus-bare difference (0.18 m). A wrong snow conductivity, a dropped r, or a spurious melt term each miss by centimetres.
- **The engine changes, not the expected value.** If a row misses, check `r_over` in `step_cold_ice_growth`, the forcing copy in `step_with_forcing`, and `step_snow_flooding` before touching a tolerance.
- **No existing check loosens.** `column_solver_matches_stefan` keeps its ±3%.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-ice/tests/snow_covered_growth.rs` (new)

Helper `snow_covered_stefan_m(h0, snow_m, k_snow, delta_t, seconds) -> f64` returns √((h₀ + r)² + 2k_iΔT t/(ρL)) − r, using `ICE_CONDUCTIVITY`, `ICE_DENSITY` and `LATENT_HEAT_FUSION` from `simbiguity_ice::growth`.

Column: `ColumnConfig { depth_m: 10.0, n_layers: 20, initial_temp_c: 0.0, initial_salinity_psu: 0.0, initial_black_ice_m: 0.30, initial_snow_depth_m: 0.05, snow_density_kg_m3: 300.0, snow_conductivity_w_m_k: 0.20, ..ColumnConfig::default() }`. Forcing: `ColumnForcing { air_temp_c: -10.0, wind_speed_m_s: 0.0, snowfall_m_per_day: 0.0, snow_density_kg_m3: 300.0, snow_conductivity_w_m_k: 0.20 }`.

- `snow_covered_ice_after_30_days_matches_snow_modified_stefan`: step 30 days, read `state().total_ice_m()`.
- `snow_covered_ice_after_60_days_matches_snow_modified_stefan`: step 60 days.
- `bare_ice_from_30_cm_after_30_days_matches_stefan`: the same column with `initial_snow_depth_m: 0.0`.
- `snow_ice_interface_temperature_after_30_days_matches_linear_profile`: `state().ice_surface_temp_c` at 30 days.
- `snow_covered_growth_never_floods`: `state().snow_ice_m` stays 0 and `state().snow_depth_m` stays 0.05 throughout the 60 days.
- `snow_covered_stefan_helper_matches_composed_hourly_roots`: the helper equals 720 composed hourly roots to 1e-12. This guards the test's own arithmetic.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-ice/src/column.rs` (`step_with_forcing`, `step_cold_ice_growth`, `step_snow_flooding`)

### 3. Capability text

**File**: `crates/simbiguity-ice/capabilities/ice-growth-by-fdd-with-snow.toml`

Add the snow-modified Stefan law (h + r)² = (h₀ + r)² + 2k_iΔT t/(ρL) to `description`, and the new tests to `proves`.

## Reused existing code

- `IceColumn::{new, step, apply, state}` (`crates/simbiguity-ice/src/column.rs`)
- `ColumnConfig`, `ColumnForcing`, `ColumnInput`, `ColumnState::total_ice_m` (`crates/simbiguity-ice/src/column_state.rs`)
- `ICE_CONDUCTIVITY`, `ICE_DENSITY`, `LATENT_HEAT_FUSION`, `SECONDS_PER_DAY` (`crates/simbiguity-ice/src/growth.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `snow_covered_ice_after_30_days_matches_snow_modified_stefan` | 0.496359 m | ±1e-4 m | required | h₀ = 0.30 m, 5 cm snow (r = 0.55 m), ΔT = 10 K |
| `snow_covered_ice_after_60_days_matches_snow_modified_stefan` | 0.661295 m | ±1e-4 m | required | same, 60 days |
| `bare_ice_from_30_cm_after_30_days_matches_stefan` | 0.679976 m | ±1e-4 m | required | √(h₀² + 2k_iΔT t/(ρL)) |
| `snow_ice_interface_temperature_after_30_days_matches_linear_profile` | -4.7437 °C | ±0.001 °C | required | −ΔT·(h/k_i)/(h/k_i + h_s/k_s) |
| `snow_covered_growth_never_floods` | 0 m | ≤ 1e-12 m snow-ice | required | threshold 0.083 m > 0.05 m snow |
| `snow_covered_stefan_helper_matches_composed_hourly_roots` | 0.496359 m | ±1e-12 m | required | guards the test's own arithmetic |

## Scenarios to Demonstrate

- The frozen-lake demo at −10 °C with 30 cm of ice: adding 5 cm of snow cuts a month's growth from 38 cm to 20 cm, and the readout matches the snow-modified Stefan value