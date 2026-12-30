---
title: "A collapsing water column in the FLIP liquid races out like Martin and Moyce's 1952 dam break"
mode: backend
createdAt: "2026-12-30T02:33:11Z"
source: manual
---

## Summary

The FLIP liquid engine behind the water demos has a dam-break test that checks only that volume is conserved. It never checks that the collapsing column moves the way real water does. The textbook reference is Martin & Moyce (1952). The rivers engine already vendors their surge-front data in `crates/simbiguity-rivers/validation/`, and records that its shallow-water model is 51% off early on because it cannot represent vertical acceleration. A full 2D FLIP solver can represent it, so it should track the lab curve closely. This plan runs the Martin & Moyce square column (`a = 0.05715 m`, `h₀ = 2a`) in the FLIP liquid. It compares the surge front with the published curve in dimensionless form (`Z = x/a` against `T = t·√(2g/a)`), and records the result as a validation manifest beside the code.

## Key Decisions

- **Same data, same scaling as rivers.** Copy `martin-moyce-1952-surge-front.csv` into the fluids crate's own `validation/data/`, because engines may not depend on each other. Use the identical `Z`/`T` scaling so the two engines' numbers can be compared directly.
- **Front = the 99th-percentile particle x, not the max.** A single splashed particle must not count as the front. The percentile is to be confirmed against the visual front at execution and then kept fixed.
- **Two kinds of row.** The Ritter bound is a hard physics fact: in an inviscid dry-bed release the front cannot outrun `2√(g h₀)·t`. That row is `required`. Agreement with the lab curve depends on resolution and on the lab's gate-opening time, so its row is `target`, and the measured value is recorded honestly in the manifest's `measured` field.
- **Resolution.** Use at least 8 cells across `a` (a cell of about 7 mm), a 2D slab (`nz = 1`) and a CFL-safe `dt`. The exact grid is to be confirmed empirically before the curve is trusted.

## Implementation

### 1. Dam-break validation test

**New file**: `crates/simbiguity-fluids/tests/validation.rs`

Add `flip_martin_moyce_surge_front`. Build `Liquid::new(LiquidParams::water(nx, ny, 1, h, dt))` and `fill_box` a column `a` wide and `2a` tall against the left wall. Advance it while recording the front `Z(T)` up to `T = 3.3`. Compute the mean relative position error against the CSV for `T ≥ 0.5`. Separately, compute the max of `front / Ritter`.

### 2. Validation manifest

**New file**: `crates/simbiguity-fluids/validation/martin-moyce-1952-flip.toml`

Use the schema of `crates/simbiguity-rivers/validation/martin-moyce-1952-surge-front.toml` (id, quantity, dataset, measured, metric, tolerance, level, references, proves, curve), with `proves = "tests/validation::flip_martin_moyce_surge_front"`. `repo-rules`' validation-store check picks it up.

**New file**: `crates/simbiguity-fluids/validation/data/martin-moyce-1952-surge-front.csv`, a verbatim copy.

### 3. Fix whatever a red check exposes

If the front outruns Ritter or lags far behind the lab curve, look first at the free-surface pressure boundary (`with_free_surface` / ghost-fluid `THETA_MIN`) and the particle-to-grid transfer in `crates/simbiguity-fluids/src/flip/transfer.rs`. Never widen the tolerance.

## Reused existing code

- `Liquid::new`, `Liquid::fill_box`, `Liquid::advance`, `Liquid::particles`, `LiquidParams::water` (`crates/simbiguity-fluids/src/flip.rs`, `crates/simbiguity-fluids/src/flip/types.rs`)
- The parsing helpers and the `Z`/`T` conversion in `crates/simbiguity-rivers/tests/validation.rs` (`parse_martin_moyce_csv`, `interp_z`), copied rather than depended on
- The manifest schema enforced by `repo-rules/src/validation_store_check.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flip_martin_moyce_surge_front` | ≤ 1.02 | — | required | max of front / (a + 2·√(g·h₀)·t), the Ritter bound |
| `flip_martin_moyce_surge_front` | ≤ 0.10 | — | target | mean relative front-position error vs Martin & Moyce, T ≥ 0.5 |
| `flip_martin_moyce_surge_front` | ≤ 0.02 | — | required | relative volume change over the run |

## Scenarios to Demonstrate

- The square column collapsing, with the front plotted against the lab points
- Side-by-side numbers for the rivers (shallow-water) and FLIP (full 2D) engines
- A coarse grid (4 cells across a) showing why the resolution floor matters