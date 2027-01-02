---
title: "A van der Waals gas condenses where Maxwell's equal areas say: Zc = 3/8 exactly, CO₂'s critical point is 303.99804 K at 7.4044420 MPa, and at 0.9·Tc the saturation pressure is 0.6469984·pc"
mode: backend
createdAt: "2027-01-02T12:18:56Z"
source: manual
---

## Summary

The chemistry crate has the gas constant (`GAS_CONSTANT` in `crates/simbiguity-chemistry/src/rates.rs`) and Arrhenius kinetics, but no equation of state that condenses; `grep -rni "waals" crates` is empty. Add the van der Waals gas `(p + a/V²)(V − b) = RT` with its exact critical point and Maxwell's equal-area construction for the liquid–vapour coexistence (van der Waals 1873; Maxwell 1875; Callen, *Thermodynamics*, §9.3). The results are exact. The critical point is **V_c = 3b, T_c = 8a/(27Rb), p_c = a/(27b²)**, so the compressibility **Z_c = p_cV_c/(RT_c) = 3/8** for every gas. For CO₂ (a = 0.3640 Pa·m⁶/mol², b = 4.267e-5 m³/mol) that gives **T_c = 303.99804 K, p_c = 7.4044420 MPa** and a Boyle temperature a/(Rb) = 1025.9934 K = (27/8)T_c. In reduced units at **T/T_c = 0.9**, the equal-area rule puts the saturation pressure at **p/p_c = 0.6469984**. The coexisting liquid and vapour volumes there are V/V_c = **0.6034019** and **2.3488424**, independent of the gas.

## Key Decisions

- **Reduced-units core, molar wrapper.** The law of corresponding states makes every reduced number gas-independent, so the required rows are exact reduced values. The CO₂ rows check the a, b → critical-point mapping.
- **Maxwell construction solved robustly.** For a given T_r < 1, find the three real roots of the cubic `3p v³ − (p + 8T) v² + 9v − 3 = 0` and bisect on p until `∫_{v_l}^{v_g} p dv = p·(v_g − v_l)`, using the closed-form integral `(8T/3)ln(3v − 1) + 3/v`. Return an error for T_r ≥ 1 (no coexistence).
- **Isotherm with the flat segment.** `pressure_with_coexistence(v, T)` returns the flat Maxwell line inside the dome, the raw van der Waals value outside. The engine never reports the unstable negative-compressibility branch as physical.
- New module rather than a thermal-crate addition: the gas constant and molar chemistry already live in `simbiguity-chemistry`.

## Implementation

### 1. Real-gas module

**New file**: `crates/simbiguity-chemistry/src/real_gas.rs`

`VanDerWaals { a, b }` with `new(..) -> Result<_, ChemistryError>`, `co2()`, `pressure(molar_volume, t)`, `critical_point() -> (V, T, p)`, `boyle_temperature()`, and reduced helpers `reduced_pressure(v_r, t_r)`, `saturation(t_r) -> Result<Coexistence { p_r, v_liquid, v_vapour }, _>`, `pressure_with_coexistence(..)`.

### 2. Register

**File**: `crates/simbiguity-chemistry/src/lib.rs`

Add `pub mod real_gas;` and re-exports.

### 3. Tests

**New file**: `crates/simbiguity-chemistry/tests/van_der_waals.rs`

Each test carries a `///` description comment.

## Reused existing code

- `GAS_CONSTANT` from `crates/simbiguity-chemistry/src/rates.rs`
- `ChemistryError` from `crates/simbiguity-chemistry/src/error.rs`
- Nothing equivalent exists: no van der Waals, Maxwell-construction or critical-point code anywhere in `crates/`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `critical_compressibility_is_three_eighths` | 0.375 | ±1e-12 | required | any a, b |
| `co2_critical_temperature` | 303.99804 | ±1e-6 relative | required | K |
| `co2_critical_pressure` | 7.4044420 | ±1e-6 relative | required | MPa |
| `co2_boyle_temperature_is_27_8_of_critical` | 1025.9934 | ±1e-6 relative | required | K |
| `maxwell_saturation_pressure_at_0_9_tc` | 0.6469984 | ±1e-6 | required | p/p_c |
| `maxwell_liquid_volume_at_0_9_tc` | 0.6034019 | ±1e-6 | required | V/V_c |
| `maxwell_vapour_volume_at_0_9_tc` | 2.3488424 | ±1e-6 | required | V/V_c |
| `maxwell_areas_are_equal` | 0 | 1e-10 | required | relative area mismatch at T_r = 0.9 |
| `no_coexistence_above_critical` | 1 | 0 | required | T_r = 1.01 returns an error (1 = errored) |

## Scenarios to Demonstrate

- Reduced isotherms at T_r = 0.85, 0.9, 1.0, 1.1 with the Maxwell flat line
- CO₂ at 273.6 K (T_r = 0.9): condenses at 4.79 MPa
- Above T_c: no phase change at any pressure