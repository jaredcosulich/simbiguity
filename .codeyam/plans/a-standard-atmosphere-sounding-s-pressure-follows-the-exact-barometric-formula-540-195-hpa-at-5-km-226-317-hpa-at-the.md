---
title: "A standard-atmosphere sounding's pressure follows the exact barometric formula: 540.195 hPa at 5 km, 226.317 hPa at the tropopause, and an isothermal 20 °C column e-folds every 8580.8 m"
mode: backend
createdAt: "2027-01-02T06:08:01Z"
source: manual
---

## Summary

Every rising-parcel answer in the weather engine (LCL, cloud depth, CAPE, the cumulus and thunderhead presets) reads the environment's pressure from `Sounding`. `Sounding::from_sampler` (`crates/simbiguity-weather/src/moist/sounding.rs`) builds that pressure by integrating the hydrostatic equation level by level with a mean virtual temperature. The only test that reads a sounding pressure, in `crates/simbiguity-weather/tests/moist_acceptance.rs`, checks that a mid level is **lower** than the surface (`mid_lvl.pressure_hpa < s.pressure_at(0.0)`). A wrong gas constant, a sign slip in the lapse term, a dropped factor in the layer mean, or a mis-indexed level would all keep that inequality true.

The hydrostatic column has an exact answer for the two profiles the crate builds:

- **Constant lapse rate Γ** (troposphere of `Sounding::from_lapse`): the barometric formula **p(z) = p₀·(1 − Γz/T₀)^(g/(R·Γ))**.
- **Isothermal layer** (the stratosphere above the tropopause, and `Sounding::isothermal`): **p(z) = p_b·exp(−g·(z − z_b)/(R·T))**.

With the crate's own constants (`GRAVITY` = 9.80665, `R_DRY` = 287.05 in `crates/simbiguity-weather/src/moist.rs`), the International Standard Atmosphere sounding `from_lapse(15.0, −60.0, 1013.25, 0.0065, 11_000.0)` has exponent g/(RΓ) = 5.255932 and T_trop = 216.65 K, so:

| z | exact p (hPa) |
|---|---|
| 1 km | **898.745** |
| 5 km | **540.195** |
| 11 km (tropopause) | **226.317** |
| 14 km (isothermal stratosphere, top level) | **141.015** |

An isothermal 20 °C column (`Sounding::isothermal(20.0, −60.0, 10_000.0)`) has scale height H = R·T/g = 8580.78 m, so p(5 km) = **565.789 hPa** and p(10 km) = **315.931 hPa**.

## Investigation

- **Values** come from a scratch python3 check of the closed forms with the crate constants. A python re-implementation of the `from_sampler` integrator (same 250 m / 312.5 m level spacing, same Magnus `saturation_mixing_ratio`, same `virtual_temperature_k`) reproduced every row to within 0.005 hPa: 898.7453, 540.1970, 226.3185, 141.0160 and 565.7918, 315.9356.
- **Why the dew point is −60 °C.** `from_sampler` integrates with the *virtual* temperature from each level's dew point. A −60 °C surface dew point (and the generator's spread growing 1.2 K/km above it) keeps the mixing ratio below 3e-5, so the virtual correction moves pressure by under 0.005 hPa. The dry closed form is then the exact target at a ±0.02 hPa tolerance. `from_profile_with_cap` accepts dew points down to −70 °C, so −60 is in range.
- **Every sampled altitude is a level.** `from_lapse` with an 11 km tropopause gives top = 14 km and 56 steps of 250 m. 1, 5, 11 and 14 km are all on levels, so no row depends on the log-linear interpolation in `Sounding::sample`. One extra row does test the interpolation: at 5125 m (between the 5000 m and 5312.5 m levels of the 32-step isothermal column, where p = 557.606 hPa), where log-linear interpolation is exact.
- **Trapezoidal layer error is negligible.** The per-layer mean of T in a linear-T layer differs from the exact log-mean by ~(ΓΔz/T)²/12 ≈ 3e-6. That is 1e-7 of the layer's pressure drop.
- **Not already covered.** No test under `crates/simbiguity-weather` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a sounding pressure. The hurricanes plan's hypsometric row is in a different crate and uses its own helper.

## Key Decisions

- **The closed form is the target.** The test computes each expected value from the barometric formula with `GRAVITY` and `R_DRY`, not from another integration.
- **The engine changes, not the expected value.** If a row misses, check the layer mean and the exponent in `from_sampler` before touching a tolerance.
- **No existing check loosens.** The inequality in `moist_acceptance.rs` stays.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-weather/tests/hydrostatic.rs` (new)

Helpers: `barometric(z)` and `isothermal(z, p_b, z_b, t_k)` implement the two closed forms with `simbiguity_weather::moist::{GRAVITY, R_DRY}`.

- `isa_sounding_pressure_at_1km_matches_barometric_formula`
- `isa_sounding_pressure_at_5km_matches_barometric_formula`
- `isa_sounding_pressure_at_tropopause_matches_barometric_formula`
- `isa_stratosphere_decays_exponentially_above_the_tropopause`: the 14 km level against the isothermal form from the 11 km closed-form pressure.
- `isothermal_sounding_pressure_at_5km_matches_scale_height`
- `isothermal_sounding_pressure_at_10km_matches_scale_height`
- `isothermal_sounding_interpolates_between_levels_exactly`: `pressure_at(5125.0)` against p₀·exp(−5125/H).

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-weather/src/moist/sounding.rs` (`from_sampler`, `sample`)

### 3. Capability text

**File**: `crates/simbiguity-weather/capabilities/rising-air-parcels-lifting-condensation-level-and-cumulus-cloud.toml`

State that the sounding's pressure follows the hydrostatic barometric formula, and add the new tests to `proves`.

## Reused existing code

- `Sounding::{from_lapse, isothermal, pressure_at, levels}` (`crates/simbiguity-weather/src/moist/sounding.rs`)
- `GRAVITY`, `R_DRY`, `STANDARD_PRESSURE_HPA` (`crates/simbiguity-weather/src/moist.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `isa_sounding_pressure_at_1km_matches_barometric_formula` | 898.745 hPa | ±0.02 hPa | required | p₀(1 − Γz/T₀)^5.255932 |
| `isa_sounding_pressure_at_5km_matches_barometric_formula` | 540.195 hPa | ±0.02 hPa | required | half the surface pressure near 5.5 km |
| `isa_sounding_pressure_at_tropopause_matches_barometric_formula` | 226.317 hPa | ±0.02 hPa | required | 11 km, T = 216.65 K |
| `isa_stratosphere_decays_exponentially_above_the_tropopause` | 141.015 hPa | ±0.02 hPa | required | 14 km, isothermal 216.65 K |
| `isothermal_sounding_pressure_at_5km_matches_scale_height` | 565.789 hPa | ±0.02 hPa | required | H = 8580.78 m at 20 °C |
| `isothermal_sounding_pressure_at_10km_matches_scale_height` | 315.931 hPa | ±0.02 hPa | required | top level |
| `isothermal_sounding_interpolates_between_levels_exactly` | 557.606 hPa | ±0.02 hPa | required | 5125 m, between the 5000 m and 5312.5 m levels |

## Scenarios to Demonstrate

- The moist-air demo's sounding readout on a standard-atmosphere day: the pressure at 5 km reads about 540 hPa, a little over half the surface value, and 226 hPa at the tropopause.