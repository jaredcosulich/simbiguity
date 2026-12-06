---
title: "Architecture that stays modular: documented crate layers enforced by a test"
mode: backend
createdAt: "2026-12-06T13:28:08Z"
source: manual
dependsOn: ["give-each-engine-its-own-browser-bridge-move-circuit-exports-out-of-render-wasm"]
---

## Summary

Simbiguity's value as an education engine depends on staying modular: small crates that can each be imported alone, simulations that never depend on rendering, and no outside dependencies. Today those rules live only in CLAUDE.md, and the crate graph has already drifted (fixed by the bridge-separation plan this depends on). With many new engines queued (sky, heat, fluids, waves, cloth and more), drift will grow unless it's checked automatically. This plan writes the architecture down as a short ARCHITECTURE.md with a layer diagram, and adds an xtask test that fails `cargo test` when any crate breaks a rule, so the structure stays right as the project grows.

## Key Decisions

- **Explicit layers, each allowed to depend only downward:**
  1. Foundation: `simbiguity-math`, plus foundation data such as `simbiguity-materials` (tables with no logic, usable by any layer above)
  2. Runtime: `simbiguity-core`
  3. Engines (simulation and game rules): `simbiguity-circuits`, `simbiguity-physics`, `simbiguity-puzzle`, and future engines such as sky, thermal, fluids and waves. May depend only on foundation and runtime, and never on each other. Engines exchange plain numbers through the code that uses them.
  4. Presentation: `simbiguity-render`, `simbiguity-anim`, `simbiguity-plot`. May depend on foundation and each other, never on an engine.
  5. Views and games: `*-view` crates and `simbiguity-circuits-puzzle`. May combine one engine family with presentation.
  5b. Games and composition: `simbiguity-world`. The one layer allowed to combine several engines, each behind its own feature, so engines never need to know about each other.
  6. Bridges: `*-wasm`. The top layer; never depended on by anything, including other bridges.
  7. Umbrella: `simbiguity` re-exports engines and presentation behind features.
- **Layer by name pattern plus a small table.** A crate's layer comes from its name (`-wasm`, `-view`) or an explicit table in the test for the rest. A new crate missing from the table fails with a message saying where to add it, so every new crate gets a deliberate place.
- **The rules the test enforces:** zero external dependencies in every crate under `crates/`; dependencies point only to allowed layers; engines don't depend on each other; `#![no_std]` in every non-bridge crate; every engine and presentation crate has a `capabilities.toml` and is reachable through an umbrella feature.
- **The umbrella catches up.** It currently exposes math, core, circuits, physics and plot. Add `render`, `anim` and `puzzle` features, and make the test require a feature for each new engine.
- **Tests over prose.** ARCHITECTURE.md explains the why for a learner; the test is the source of truth, and the doc names it.

## Implementation

### 1. The layering test (red first)

**New file**: `xtask/src/architecture_tests.rs`

Read every `crates/*/Cargo.toml` (reuse the manifest parsing behind `dependencies` in `xtask/src/main.rs`, which already splits workspace from external dependencies) and each `src/lib.rs`, then check the rules above. Failures name the crate, the offending edge and the rule. Register the module in `xtask/src/main.rs`.

### 2. Umbrella features

**File**: `crates/simbiguity/Cargo.toml`

Add `render`, `anim` and `puzzle` features (and their `std` pass-through), with re-exports in `crates/simbiguity/src/lib.rs`. `simbiguity-puzzle` is the one engine crate without a `capabilities.toml`; add one so the test's manifest rule passes.

### 3. Architecture document

**New file**: `ARCHITECTURE.md`

One page: the layer diagram, what each layer may use and why, how engines share data without depending on each other, how to add a new engine crate (checklist: layer table, umbrella feature, capabilities.toml, bridge if it needs the browser), and a pointer to the test. Link it from `README.md` and CLAUDE.md's Layout section.

### 4. New-engine checklist in the queued plans

Each queued plan that creates a crate (sky, thermal, fluids, waves) gets a closing step: add the crate to the layer table and the umbrella. The test fails until they do, so this is enforced, not just advised.

## Reused existing code

- `dependencies` in `xtask/src/main.rs` (manifest parsing, already tested in `xtask/src/main_tests.rs`)
- The repo-walk pattern in `every_crate_manifest_in_the_repo_parses` in `xtask/src/capabilities_tests.rs`

## Tests

- The layering test passes on main once the bridge-separation plan has landed, and fails with a clear message when a test fixture adds an engine-to-render edge, an engine-to-engine edge, a bridge-to-bridge edge, an external dependency, or a crate missing from the layer table.
- Every engine and presentation crate is reachable through an umbrella feature.

## Scenarios to Demonstrate

- ARCHITECTURE.md's diagram matches the real crate graph
- Adding a deliberately wrong dependency makes `cargo test -p xtask` fail and say which rule broke
- A new empty engine crate fails until it's added to the layer table and the umbrella