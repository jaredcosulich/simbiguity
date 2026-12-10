---
title: "audit -- Cover 158 uncovered glossary entries across WASM bridges, catalog, and engine crates"
mode: backend
createdAt: "2026-12-10T02:12:44Z"
prefix: "audit"
source: codeyam-audit
owns: ["UNCOVERED_GLOSSARY_ENTRY"]
---

# Cover 158 uncovered glossary entries across WASM bridges, catalog, and engine crates

## Why

The whole-repo `session-finalize` pass on `fast-sim-3` cleared every non-coverage check (49/49 test partitions green, 225/225 screenshots fresh, static checks green, glossary/registry/import graph aligned, project-wide line coverage 94.76% against the 90% floor), leaving `UNCOVERED_GLOSSARY_ENTRY` (158 entries across 13 crates and 24 files, plus 8 excluded LLVM inlining suspects) as the single remaining merge blocker. Because 158 test authorings across 13 crates exceeds the 25-item single-audit bar, this plan owns those findings cleanly without baselining them.

## Scope & Breakdown (158 entries across 13 crates)

1. **WASM C-ABI bridge exports (~130 entries across 8 `*-wasm` crates)**
   - `crates/simbiguity-flocks-wasm/src/lib.rs` (38), `status.rs` (3), `scenes.rs` (1)
   - `crates/simbiguity-render-wasm/src/flagship.rs` (19), `materials.rs` (9), `models.rs` (9), `landscape.rs` (1)
   - `crates/simbiguity-plants-wasm/src/lib.rs` (12), `status.rs` (1)
   - `crates/simbiguity-terrain-wasm/src/lib.rs` (10)
   - `crates/simbiguity-house-wasm/src/house.rs` (9)
   - `crates/simbiguity-walk-wasm/src/walk.rs` (9)
   - `crates/simbiguity-physics-wasm/src/lib.rs` (8)
   - `crates/simbiguity-waves-wasm/src/ocean_bridge.rs` (3)
   - `crates/simbiguity-snow-wasm/src/presets.rs` (1: `unreachable_fallback`)

   Add native Rust unit tests calling each `extern "C"` bridge function (including invalid-handle / error-path checks for `status.rs` and texture/surface pointer/len getters) so LCOV records hits on every exported symbol.

2. **Material catalog helpers (13 entries in `simbiguity-materials`)**
   - `crates/simbiguity-materials/src/catalog.rs` (8: `elastic_plastic`, `geology`, `look_layered`, `look_metal`, `look_metal_layered`, `look_subsurface`, `look_subsurface_textured`, etc.)
   - `crates/simbiguity-materials/src/catalog_layers.rs` (3: `anisotropy`, `clearcoat`, `sheen`)
   - `crates/simbiguity-materials/src/catalog_granular.rs` (1: `granular`)
   - `crates/simbiguity-materials/src/catalog_strength.rs` (1: `strength`)

   Add runtime (non-const-evaluated) unit tests exercising these builder helpers so `cargo llvm-cov` instruments and hits their lines.

3. **Engine & `xtask` helpers (12 entries)**
   - `xtask/src/bench_fixtures.rs` (6: `bench_advect_32_cubed`, `bench_cloth_64x64`, `bench_gjk_support`, `bench_poisson_64_cubed`, `bench_poisson_preconditioner_64`, `bench_pour_glass_one_second`)
   - `xtask/src/realism_demos.rs` (3: `build_physics_demo`, `evaluate_for_report`, `write_demo_images`)
   - `crates/simbiguity-terrain/src/hillslope.rs` (1: `implicit_diffusion_step`)
   - `crates/simbiguity-terrain/src/stream_power.rs` (1: `solve_implicit_nonlinear`)
   - `crates/simbiguity-physics/src/granular/contacts.rs` (1: `deterministic_fallback_normal`)

   Add unit tests exercising each helper (or for genuine `xtask/src/bench_fixtures.rs` benchmark fixtures that are already `test-fixture` by nature, confirm whether `glossary-skip-add --reason test-fixture` or a light smoke test is the cleaner fit).

## Verification

- `codeyam-editor editor refresh-tests --partition <touched-partitions> --with-coverage` clears all 158 `UNCOVERED_GLOSSARY_ENTRY` items.
- `codeyam-editor editor audit --only UNCOVERED_GLOSSARY_ENTRY` passes with 0 findings.
- `codeyam-editor editor session-finalize` and `codeyam-editor editor verify-full-finalize` exit 0.