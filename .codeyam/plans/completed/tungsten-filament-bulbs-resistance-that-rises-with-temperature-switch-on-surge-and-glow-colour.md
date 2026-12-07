---
title: "Tungsten filament bulbs: resistance that rises with temperature, switch-on surge and glow colour"
mode: backend
createdAt: "2026-12-05T18:37:23Z"
source: manual
---

## Summary

Simbiguity's bulbs are fixed resistors: R = V²/P at any voltage. Real tungsten filaments are not. A cold filament has roughly a twelfth of its hot resistance, so a bulb draws a surge of current when switched on, and at half voltage it gives about a third of its power, not a quarter. This plan adds a tungsten bulb model beside the ideal one: resistance that depends on filament temperature, a thermal time constant for the switch-on surge, and a colour temperature the renderer can use, so a dim bulb glows orange and a bright one white.

## Key Decisions

- **Keep the ideal bulb.** `Component::bulb` stays ohmic (textbook problems use it). `Component::tungsten_bulb` is new. Content chooses, and says which.
- **Resistance from temperature:** R(T) = R_hot · (T / T_hot)^1.2 for tungsten (the standard empirical fit), with T_hot ≈ 2800 K at rated voltage and T_cold = 293 K. Cited.
- **Steady state via the existing Newton solver**, the same path diodes use. Filament temperature comes from the power balance P = σ·ε·A·(T⁴ − T₀⁴), calibrated so rated voltage gives rated power and T_hot.
- **Transient via a first-order thermal model** with a time constant of ~0.1 s for small bulbs, so CircuitSim shows the inrush.
- **Colour temperature output:** `Solution::filament_kelvin(id)`; a blackbody-to-linear-sRGB function lives in `simbiguity-render` (cited CIE fit).

## Implementation

### 1. The component

**File**: `crates/simbiguity-circuits/src/component.rs`

Add `Component::TungstenBulb { rated_voltage, rated_power, blown }` and its constructor.

### 2. Nonlinear stamp and thermal state

**Files**: `crates/simbiguity-circuits/src/mna.rs`, `crates/simbiguity-circuits/src/sim.rs`, `crates/simbiguity-circuits/src/solution.rs`

### 3. Blackbody colour

**New file**: `crates/simbiguity-render/src/blackbody.rs`

### 4. Model card

**File**: `crates/simbiguity-circuits/capabilities.toml`

## Reused existing code

- Newton-Raphson iteration in `crates/simbiguity-circuits/src/mna.rs` (used by diodes and LEDs)
- `CircuitSim` transient stepping in `crates/simbiguity-circuits/src/sim.rs`
- Blow logic `most_overloaded` in `crates/simbiguity-circuits/src/mna.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `tungsten_rated_voltage_gives_rated_power` | 60.0 | ±0.1% | required | 120 V 60 W bulb |
| `tungsten_cold_to_hot_resistance_ratio` | 15.0 | ±1.0 | target | model: (2800/293)^1.2 = 15.0; measured bulbs are 10–15 |
| `tungsten_half_voltage_power_fraction` | 0.344 | ±0.02 | target | model gives P ∝ V^1.54 (0.5^1.54); measured bulbs ≈ V^1.6 |
| `tungsten_inrush_peak_ratio` | ≥ 8 | — | target | peak current / steady current at switch-on |
| `blackbody_6500k_is_near_white` | 1.0 | ±0.05 | target | normalised R:G:B within 5% of equal |
| `ideal_bulb_unchanged` | 0 | ±1e-12 | required | existing bulb results do not move |

## Scenarios to Demonstrate

- A 12 V bulb at 12 V, 6 V and 3 V: power, resistance and colour (white, orange, dull red)
- Switch-on: the current spike on the oscilloscope
- Ideal and tungsten bulbs side by side in the same circuit