---
title: "A copper pin fin built from thermal-network links carries the tanh(mL) fin heat: 2.536 W with an 84.50 C tip"
mode: backend
createdAt: "2026-12-31T20:59:13Z"
source: manual
---

## Summary

The thermal engine (`crates/simbiguity-thermal/src/network.rs`) models heat as lumped nodes joined by conduction, convection and radiation links. Its scenes are a cup of tea, a fire-warmed room and a lamp. None of them checks a *distributed* conductor against its closed-form answer. A cooling fin is the classic one: a rod that conducts heat along its length while losing it to the air from its sides. For a pin fin with an adiabatic tip, the heat it carries and its tip temperature are exact (Incropera, DeWitt, Bergman & Lavine, *Fundamentals of Heat and Mass Transfer*, 6th ed., §3.6.2, Table 3.4 case B):

```text
m = √(h P / (k A_c)),  M = √(h P k A_c) · θ_b
q_f = M · tanh(mL),  θ(L)/θ_b = 1 / cosh(mL),  η_f = tanh(mL)/(mL)
```

This plan adds a pin-fin scene built from a chain of network nodes. Its steady state must match those formulas for a copper pin (D = 5 mm, L = 100 mm, k = 400 W/m·K, h = 25 W/m²·K, base 100 °C, air 25 °C): **q = 2.5360 W, tip 84.496 °C, η = 0.8611**.

## Key Decisions

- **Build the fin from existing links.** There are N equal segments of length `Δx = L/N`. Each segment is a zero-capacity node for the steady state, or a `ρ c A Δx` mass for the transient view. It is joined to its neighbours by `LinkKind::Conduction { conductivity: k, area: A_c, thickness: Δx }` and to an ambient boundary by `LinkKind::Convection { coefficient: h, area: P Δx }`. The base is a boundary node at `T_b`, joined to segment 0 through a half segment. The tip has no extra link (adiabatic). No new physics enters the solver.
- **Discretisation error is O((mΔx)²).** With N = 200, `mΔx = 0.0035`, so the chain must land well inside ±0.1% of the formula. If it does not, the chain construction is wrong, not the tolerance.
- **Two more cases cover the formula's range.** A long fin (L = 1 m, `mL = 7.07`) must carry the infinite-fin `M = 4.1652 W`. A convective tip (Table 3.4 case A, tip area `A_c` with the same h) must carry `q = 2.5591 W`, tip 84.177 °C. The case-A row shows the network can tell the two tip conditions apart (a 0.9% difference).
- **Fin heat is read from the base link's flow.** `ThermalNetwork::flow` on the base link must equal the sum of all convection link flows to 1e-9 relative (energy balance), and both must match `q_f`.

## Implementation

### 1. Pin-fin scene builder

**File**: `crates/simbiguity-thermal/src/scenes.rs`

Add `pub fn pin_fin(params: PinFinParams) -> Result<Scene, ThermalError>`. `PinFinParams` (new) has `{ diameter, length, conductivity, convection, base_c, air_c, segments, tip: FinTip }`, and `FinTip` (new) is `{ Adiabatic, Convective }`. Its probes are the base, the middle and the tip. Its gauge is the base heat flow. If `scenes.rs` would pass its size budget, it goes in a new `crates/simbiguity-thermal/src/fin.rs` instead.

### 2. Analytic reference

**File**: `crates/simbiguity-thermal/src/laws.rs`

Add `pin_fin_heat_watts(...)`, `pin_fin_tip_kelvin(...)` and `fin_efficiency(m_l)`, with the closed forms above, as pure functions with their own unit tests: `tanh` limits, `η → 1` as `mL → 0`, and `η → 1/(mL)` for long fins.

### 3. Acceptance tests

**File**: `crates/simbiguity-thermal/src/scenes.rs` test module (or the `fin.rs` test module)

These are the tests in Acceptance Values, all run on `ThermalNetwork::steady_state`. Add one transient test: from a uniform 25 °C start, the tip temperature after `t = 5 ρcA_c/(hP)` (five fin time constants) is within 0.1 K of steady state.

### 4. Demo

**File**: `crates/simbiguity-thermal-wasm/src/lib.rs` and `site/demos/thermal/`

Add a "Cooling fin" scene with sliders for length and h. It shows a temperature strip along the rod and readouts for heat flow and efficiency beside the formula values.

## Reused existing code

- `ThermalNetwork::{add_mass, add_boundary, link, steady_state, flow, temperature}` (`crates/simbiguity-thermal/src/network.rs`)
- `LinkKind::Conduction`, `LinkKind::Convection`, `celsius_to_kelvin` (`crates/simbiguity-thermal/src/laws.rs`)
- `Scene`, `Probe`, `Gauge` and the `probe` / `gauge` helpers (`crates/simbiguity-thermal/src/scenes.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pin_fin_adiabatic_tip_heat_matches_tanh_ml` | 2.5360 | ±0.1% | required | W; `M·tanh(mL)`, `mL = 0.70711`, N = 200 |
| `pin_fin_adiabatic_tip_temperature_matches_cosh` | 84.496 | ±0.02 | required | °C; `25 + 75/cosh(mL)` |
| `pin_fin_efficiency_matches_tanh_ml_over_ml` | 0.86106 | ±0.1% | target | `η_f` |
| `long_pin_fin_heat_approaches_infinite_fin` | 4.1652 | ±0.1% | target | W; L = 1 m |
| `pin_fin_convective_tip_heat_matches_case_a` | 2.5591 | ±0.1% | target | W; Incropera Table 3.4 case A |
| `pin_fin_base_flow_equals_total_convection` | 0 | 1e-9 relative | required | energy balance |

## Scenarios to Demonstrate

- The thermal demo's Cooling fin at the default copper pin, with tip 84.5 °C and 2.54 W shown beside the formula
- Dragging the length to 1 m: the heat flow saturates at the infinite-fin 4.17 W and the efficiency falls to 0.14
- A stainless-steel fin (k = 16 W/m·K), whose tip sits near air temperature, showing why fins are made of copper and aluminium