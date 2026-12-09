---
title: "Enable multigrid default for LiquidParams::water by updating the shallow-wave speed benchmark"
mode: backend
createdAt: "2026-12-09T15:54:32Z"
source: proposed-plan
---

## Root cause
`LiquidParams::water` retains `Preconditioner::Mic0` and `narrow_band_cells: 0` instead of adopting `Preconditioner::Multigrid` because `flip::tests::shallow_wave_speed_in_ten_centimetres` relies on the looser MIC(0) pressure residual to stay under its 5% upper speed cap (1.0395 m/s); solving more accurately with multigrid yields 1.0471 m/s on the 10-cell-deep discretisation.

## Evidence
- `fnd-6b9556e25d56`
- `crates/simbiguity-fluids/src/flip/types.rs:102` sets `preconditioner: Preconditioner::Mic0` and `crates/simbiguity-fluids/src/flip/types.rs:103` sets `narrow_band_cells: 0` (documented at lines 68-71 as kept for compatibility with existing shallow-water benchmarks).
- `crates/simbiguity-fluids/src/flip.rs:690` (`shallow_wave_speed_in_ten_centimetres`) asserts `(speed - expected).abs() <= 0.05 * expected` at line 722.

## Smallest fix
Investigate the shallow-wave discretisation bias in `crates/simbiguity-fluids/src/flip.rs` (e.g., cell-depth/ghost-fluid surface placement or wave-speed test resolution), update `shallow_wave_speed_in_ten_centimetres` if the error is finite-depth/grid discretisation, and switch `LiquidParams::water` in `crates/simbiguity-fluids/src/flip/types.rs` to `Preconditioner::Multigrid`.

## Cost of leaving it
Every caller constructing `LiquidParams::water` silently pays for the slower MIC(0) preconditioner unless it manually overrides `preconditioner`, creating a performance trap and diverging defaults between air (`FluidParams::air`) and water.