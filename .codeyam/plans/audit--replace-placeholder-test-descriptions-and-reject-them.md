---
title: "audit -- Replace placeholder test descriptions and reject them"
mode: backend
createdAt: "2026-12-06T12:55:19Z"
prefix: "audit"
source: manual
---

## Summary

CLAUDE.md requires every `#[test]` to have a description written for a learner, because those descriptions are published on the public engine status page. Thirty tests carry the placeholder `/// Verified test behavior` instead, so the status page shows that same meaningless line thirty times. This plan rewrites each placeholder to say what the test proves and why, and adds a check to `cargo test` that rejects the placeholder and any test with no description, so placeholders can't creep back in.

## Key Decisions

- **Rewrite from the test body, not the name.** Several tests have generic names (`test_world_new`, `test_bridge_exports`); each description must be written by reading what the test actually asserts, with the hand-computed numbers where there are some.
- **Enforce statically with the existing scanner.** `test_descriptions::scan` already extracts each test's comment from source. An xtask unit test that walks every crate and xtask itself, and fails on a missing description or a known placeholder, runs in milliseconds under the pre-commit hook and CI.
- **Do not force `//` to `///` in this plan.** Some xtask tests use `//` comments, which the scanner and status page already accept. Changing that is a separate style choice and would add unrelated churn.
- **Keep test names as they are.** Renaming `test_*` functions would change status-page paths and any `proves` entries that cite them. Only the descriptions change.

## Investigation

Placeholder count on main at 2bd42aa (`grep -rn "Verified test behavior" crates xtask`): 30 in total.

- `crates/simbiguity-circuits-puzzle/src/lib.rs`: 10 (e.g. `every_level_reference_solution_meets_all_its_goals`, `test_puzzle_session_undo_redo`, `test_build_circuit`)
- `crates/simbiguity-physics/src/world.rs`: 9 (e.g. `test_compute_energy_partitions`, `test_mutual_gravity`, `test_setup_deterministic_ball_pit`)
- `crates/simbiguity-physics-wasm/src/lib.rs`: 8 (e.g. `orbit_returns_to_start`, `figure_eight_returns_to_start`, `orbit_preset_energy_drift_euler_vs_verlet`)
- `xtask/src/repo_hygiene_tests.rs`, `xtask/src/screenshot_tests.rs`, `xtask/src/pkg_budget_tests.rs`: 1 each

`xtask/src/test_descriptions.rs` holds the scanner (`scan`, `scan_source`, `comment_above`). Its `TestSource.description` is `None` when a test has no comment. There is currently no check that a description exists or is meaningful.

## Implementation

### 1. Add the guard test first (red)

**File**: `xtask/src/test_descriptions_tests.rs`

Add a test that scans every crate under `crates/` (the `src/lib.rs` root and each `tests/<file>.rs`) plus `xtask/src/main.rs`, and fails, listing file:line and test name, for any test whose description is `None` or matches a small placeholder list (start with `Verified test behavior`). Confirm it fails with the 30 entries above before rewriting anything.

### 2. Rewrite the puzzle-crate descriptions

**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`

Replace each placeholder with a learner-facing sentence or two: what situation is set up, what the test checks, and why that matters to a player (for example, that every shipped level is solvable with its reference solution).

### 3. Rewrite the physics descriptions

**File**: `crates/simbiguity-physics/src/world.rs`

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

Same treatment, including the physics idea each test demonstrates (energy partitioning, mutual gravity, orbits returning to their start, Euler versus Verlet energy drift).

### 4. Rewrite the xtask descriptions

**File**: `xtask/src/repo_hygiene_tests.rs`

**File**: `xtask/src/screenshot_tests.rs`

**File**: `xtask/src/pkg_budget_tests.rs`

One placeholder each.

## Reused existing code

- `test_descriptions::scan` and `TestSource` from `xtask/src/test_descriptions.rs`
- The repo-root walk pattern in `every_crate_manifest_in_the_repo_parses` (`xtask/src/capabilities_tests.rs`)

## Scenarios to Demonstrate

- Engine status page for simbiguity-circuits-puzzle: every test row shows a real description; none say "Verified test behavior"
- Engine status page for simbiguity-physics and simbiguity-physics-wasm: the orbit and energy tests explain the physics they check
- Adding a new `#[test]` with no comment, or with the placeholder, makes `cargo test -p xtask` fail and name the file and line