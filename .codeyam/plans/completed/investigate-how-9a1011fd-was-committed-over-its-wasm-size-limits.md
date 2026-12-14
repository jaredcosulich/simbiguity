---
title: "Investigate: how 9a1011fd was committed over its WASM size limits"
mode: backend
createdAt: "2026-12-11T19:30:00Z"
source: manual
---

## Summary

`9a1011fd` ("Fit the PBR shader within 16 texture units") left three WASM files over their `site/pkg-budget.txt` limits, by 181 to 518 bytes:
- `simbiguity_waves_wasm.simd.wasm`;
- `simbiguity_plants_wasm.wasm`;
- `simbiguity_plants_wasm.simd.wasm`.

`d112b554` later raised those limits. But `a5221605` showed that `build-site`, which enforces the limits, was already one of codeyam's static checks, and that a file even 1 byte over is refused. So something let `9a1011fd` through, and until it's found the gate can't be trusted.

## What to find out

1. **What ran before `9a1011fd` was committed.** Use its journal entry and `.codeyam/speed-history.jsonl` around its time, plus the `verify-build` output if it was kept. Was `build-site` run, skipped as not affected, waived under fast commit, or run against stale `site/pkg/` files?
2. **Whether the sizes depend on the build environment.** Rebuild `9a1011fd`'s bridges on a clean checkout with the toolchain CI uses, and on the agent's VM if it can be reached. Do the three files come out over the limit in both? WASM output can shift by hundreds of bytes between `rustc` versions.
3. **The rule that let it through,** quoted from codeyam's code or config. For example, a change-detection rule that decided shader or render changes don't affect `build-site`, or a fast-commit path that skips static checks.

## Output

- A short `docs/` note with the cause, the evidence and the fix.
- If the gate has a real hole, the smallest fix (in this repo's config, or a note for codeyam if the hole is in codeyam) and a test that reproduces it: a render-crate change that pushes a WASM file over its limit must be refused.
- If the cause is a toolchain difference, pin the toolchain with `rust-toolchain.toml` so local, VM and CI builds match, and say so.

## Rules

- No limit changes.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cause_identified_with_evidence` | 1 | exact | required | the note names the cause and quotes the run record or rule |
| `render_change_over_budget_refused` | 1 | exact | required | if a hole is found: a render-crate change over a WASM limit is refused before commit |
