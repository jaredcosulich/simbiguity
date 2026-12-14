---
title: "Feature-gate optional physics subsystems in WASM bridges"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), `simbiguity_walk_wasm.wasm` currently links 36,055 B of `simbiguity_physics::granular`, 27,932 B of `simbiguity_physics::fracture`, and 17,467 B of `simbiguity_physics::cloth` because `World::step` unconditionally steps every subsystem.

Measured saving when gating `cloth`, `fracture`, `softbody`, and `granular` out of `World::step`:
- `simbiguity_walk_wasm.wasm`: `682,061 B` -> `547,633 B` (**-134,428 B**, -19.7%).

## What to do

- Add Cargo features (`cloth`, `fracture`, `softbody`, `granular`, all enabled by default for native tests and `simbiguity-physics-wasm`) to `crates/simbiguity-physics/Cargo.toml`.
- Gate the corresponding `World` fields, `World::step` calls, and modules behind `#[cfg(feature = "...")]`.
- Configure `crates/simbiguity-walk-wasm/Cargo.toml` with `default-features = false` so it links only rigid bodies, collisions, and the character controller.
- Tighten `simbiguity_walk_wasm.wasm` and `simbiguity_walk_wasm.simd.wasm` limits in `site/pkg-budget.txt` to lock in the ~134 KB reduction.

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `walk_wasm_size_reduced_bytes` | <= -130000 | — | required |
