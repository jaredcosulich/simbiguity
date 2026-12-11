---
title: "Enforce ocean 256x256 step-cost budget in default test runs"
mode: backend
createdAt: "2026-12-10T21:02:51Z"
source: proposed-plan
---

## Root cause
The `ocean_256_step_cost` test guards its `avg_ms <= 2.0` assertion behind `if !cfg!(debug_assertions)`, even though `[profile.dev.package.simbiguity-waves]` already compiles the crate with `opt-level = 3`. As a result, default `cargo test` runs time a single step and pass unconditionally without enforcing the 2.0 ms step-cost budget.

## Evidence
- `fnd-12d42dd23b2f`: `crates/simbiguity-waves/src/cascades.rs:161-183` (`if !cfg!(debug_assertions)` at `crates/simbiguity-waves/src/cascades.rs:175`).
- `Cargo.toml:22-23` already configures `[profile.dev.package.simbiguity-waves] opt-level = 3`.

## Smallest fix
Update `crates/simbiguity-waves/src/cascades.rs` (and if needed, verify timing in `xtask/src/bench.rs` / `site/bench-budget.txt`) so the step-cost budget is enforced whenever `simbiguity-waves` is optimized rather than silently skipped under `cfg!(debug_assertions)`.

## Cost of leaving it
Performance regressions in the 3x256 ocean cascade FFT step can land unnoticed because default test runs report `ocean_256_step_cost` green without checking the 2.0 ms limit.