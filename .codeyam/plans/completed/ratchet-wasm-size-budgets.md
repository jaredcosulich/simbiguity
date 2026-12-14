---
title: "Ratchet WASM size budgets and cap per-release growth"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), `site/pkg-budget.txt` limits currently only move upward because `budgets_loosened` checks only the two thermal WASM files and nothing caps cumulative growth across a release cycle (between `v0.1.0` and `v0.2.0`, `render` grew +157%, `physics` +133%, `house` +176%, `walk` +118%, and `waves` +331%). Across the 54 budgeted files (14,511,611 B actual vs 14,646,100 B budgeted), several files carry stale headroom.

Applying the proposed `ceil_500(measured + max(2000, measured * 0.02))` rule and enforcing downward ratcheting locks in every future byte saved by the companion WASM reduction plans (e.g. `-134,428 B` on `walk`, `-25,166 B` to `-26,363 B` on `house`/`circuits_view`, `-12,167 B` on `render`, `-25,758 B` across `opt-level = "z"` crates).

## What to do

- Add a release baseline file (`site/pkg-baseline.txt`) recording measured sizes at the latest release tag (`v0.2.0`).
- Extend `scripts/check-budgets.sh` to enforce:
  1. downward ratcheting whenever `budget - measured > max(4000, measured * 0.04)` (printing the tightened limit),
  2. a 10% cumulative per-release growth cap over `site/pkg-baseline.txt` unless an explicit approval entry is recorded, and
  3. a total scalar sum check across all budgeted bridges.
- Add unit tests in `repo-rules` covering the ratchet and growth-cap rules.

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `ratchet_rejects_excess_headroom` | 0 | exact | required |
| `release_growth_cap_enforced` | 0 | exact | required |
