---
title: "Enforce WASM size budgets for every bridge"
mode: backend
createdAt: "2026-12-07T23:55:55Z"
source: proposed-plan
---

## Root cause
`scripts/check-budgets.sh` maintains its own hardcoded list of 9 WASM bridges instead of checking every entry in `site/pkg-budget.txt` (or sharing the 12-bridge list in `scripts/build-site.sh`). Three newer bridges (`simbiguity-thermal-wasm`, `simbiguity-chemistry-wasm`, and `simbiguity-colour-wasm`) are built and have listed budgets, yet their upper limits are never enforced by the script or by `xtask`'s budget test (which only checks for budgets that are too loose).

## Evidence
- `fnd-48f8d1b6ddf5`, `fnd-61e4afd15163`
- `scripts/build-site.sh:9` builds all 12 bridges including `simbiguity-thermal-wasm`, `simbiguity-chemistry-wasm`, and `simbiguity-colour-wasm`.
- `scripts/check-budgets.sh:12` hardcodes only 9 bridges, omitting those three.
- `site/pkg-budget.txt:73`, `site/pkg-budget.txt:109`, and `site/pkg-budget.txt:112` list budgets for them (`102900`, `85000`, `112500`), while on HEAD `simbiguity_thermal_wasm.wasm` measures 104807 bytes and `simbiguity_chemistry_wasm.wasm` measures 106598 bytes without failing the build.
- `xtask/src/pkg_budget_tests.rs:63` only enforces the 5% upper slack check (`budget > actual * 1.05`), not `actual <= budget`.

## Smallest fix
Update `scripts/check-budgets.sh` to check every non-comment entry in `site/pkg-budget.txt` (and verify every bridge built by `scripts/build-site.sh` is listed), add an upper-bound check in `xtask/src/pkg_budget_tests.rs`, and reconcile the out-of-date budgets for `simbiguity_thermal_wasm.wasm` and `simbiguity_chemistry_wasm.wasm` in `site/pkg-budget.txt`.

## Cost of leaving it
Download size regressions in the thermal, chemistry, and colour bridges accumulate silently while builds report green.