---
title: "The editor runs check-all, so an over-budget build can't be committed"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
---

## Summary

`9a1011fd` ("Fit the PBR shader within 16 texture units") was committed while `scripts/build-site.sh` failed. Three WASM files were 181–518 bytes over their `site/pkg-budget.txt` limits. An unrelated later commit (`d112b554`) had to raise them so the build passed.

CI runs `sh scripts/check-all.sh` on every push, but codeyam's static checks don't. `codeyam-editor editor verify-build` says so itself:

> NOTICE: CI runs `sh scripts/check-all.sh` … but no staticChecks or testRunners entry runs it, so a plan can commit while it fails. Adopt it as a static check.

## Implementation

**File**: `.codeyam/editor.json`, through `codeyam-editor editor configure-static-check`, not hand edits
**File**: `scripts/check-all.sh` only if it needs splitting

1. Make sure whatever codeyam runs before a commit includes everything `check-all.sh` checks that could fail a push: the WASM size budgets from `build-site.sh`, `cargo doc` with `-D warnings`, the all-features umbrella build, and the worked example. Either adopt `check-all.sh` as a static check, as the notice suggests, or add only the missing pieces if running all of it costs too much time per commit. Record the time each option adds.
2. Show it works: in a scratch commit, push one WASM file 1 byte over its limit and confirm the commit is refused. Then revert the scratch change.

## Rules

- No limit is changed in this plan.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `over_budget_commit_refused` | 1 | exact | required | a scratch commit with a WASM file over its limit is refused before commit |
| `check_all_steps_not_gated` | 0 | exact | required | steps in `scripts/check-all.sh` that no codeyam check or test runner covers |
