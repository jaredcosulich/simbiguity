---
title: "Derive wasm_profile_tests bridge baselines from pkg-budget allowances"
mode: backend
createdAt: "2027-01-01T15:37:38Z"
source: proposed-plan
---

## Root cause
`wasm_size_growth_per_bridge` hardcodes per-bridge baseline byte limits in `sim_only_bridges` and manually folds past feature allowances into those constants, so every new approved allowance added under `site/pkg-budget/allowances/` causes `wasm_size_growth_per_bridge` to fail until someone hand-edits the hardcoded table.

## Evidence
Finding `fnd-80002999cccf`, verified on HEAD at `repo-rules/src/wasm_profile_tests.rs:526-543`, where `sim_only_bridges` already carries six manually added allowance adjustments in comments (`spherical-aberration.txt`, `descartes-rainbow.txt`, milestone-1 walkable world, `air-probe-cache.txt`, `projected-image-light.txt`, and `spectral-shading.txt`).

## Smallest fix
Update `repo-rules/src/wasm_profile_tests.rs` to keep pure pre-LTO base numbers in `sim_only_bridges` and add approved allowance sums from `site/pkg-budget/allowances/` via `repo-rules/src/wasm_budget_allowances.rs` (`load_allowances` / `allowance_sum`).

## Cost of leaving it
Every feature that legitimately adds a reviewed WASM size allowance under `site/pkg-budget/allowances/` hits a spurious `repo-rules` failure and requires an unrelated expectation edit.