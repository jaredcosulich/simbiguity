---
title: "Investigate smaller WASM: where the bytes go, what limits make sense, and what to cut"
mode: backend
createdAt: "2026-12-11T14:00:00Z"
source: manual
dependsOn: ["finish-props-for-a-1920s-painter-s-room-real-shapes-moving-parts-cited-sizes-and-real-tests"]
---

## Summary

An investigation, not a build. The goal is smaller WebAssembly files, and to know what a reasonable size limit is for each one. Smaller is better. Nobody yet knows how small is reasonable, and this plan finds out.

It waits for the realism work (`finish-props-…`) so it never delays the `v0.2.0` release. Its output is a report and a set of follow-up plans. It changes no code and no limits.

## Why

`site/pkg-budget.txt` lists about 75 WASM files with a byte limit each. Most entries record each time a feature pushed a file over its limit, and the limit was raised by a little, with a `# reason:`. Each raise was explained and small. But between 2026-12-10 and 2026-12-11 alone:
- the bounce-light commit `37008d58` raised seven limits by 0.4–0.7%;
- the ciphers commit `d112b554` raised three more, after the shader fix `9a1011fd` shipped over budget.

Nothing tracks the total. `budgets_loosened` guards only the two thermal WASM files. So the limits only ever go up, and nobody knows whether the files are as small as they could be.

The build already optimises for size: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true` in `[profile.release]`. Some packages override it for speed, such as the fluid solver. So the easy wins are taken. What remains is what code each file links, and why.

## What to find out

### 1. Where the bytes go

For every file in `site/pkg-budget.txt`, at the current tag:
- its size now, and its size at `v0.1.0`;
- the growth, in bytes and percent;
- the largest contributors by crate and by function, read from the WASM name section with a small tool inside the repo. No external dependencies or npm packages.

Flag files that carry code their demo never calls. For example:
- the renderer linked by bridges that only plot;
- shadows or global illumination linked by 2D demos;
- `core::fmt`, panic and float-formatting machinery;
- generic functions instantiated many times over.

### 2. What shrinks them, and at what cost

Measure each candidate on the five largest files and on the house's own `house_wasm.wasm`, recording bytes saved and any effect on speed or behaviour:
- splitting crates or features so a bridge links only what it calls; the circuits bridge vs the circuit-3D bridge already shows this pattern;
- removing `core::fmt` from release paths, replacing formatted text with fixed strings or streamed writers (`e29c2064` did this for thermal);
- cutting repeated generic code;
- whether the SIMD builds earn their size in measured speed;
- per-package `opt-level` overrides that trade size for speed, and whether they are worth it;
- an optimiser pass after the build, only if it can run without adding a dependency to the repo. Say so if not.

### 3. What a reasonable limit is

Propose a rule for limits that only tightens unless someone decides otherwise. For example:
- each limit is set to the measured size plus a small fixed headroom;
- the total growth of each file since the last release tag is capped, so anything larger needs an explicit decision rather than a string of small raises;
- a limit drops whenever a file shrinks.

Include what other WebAssembly projects of similar scope ship, with sources, as context for what "small" means.

## Output

- `docs/wasm-size-report.md`: the measurements, the contributors, the candidates with their measured savings, and the proposed rule.
- One proposed follow-up plan per worthwhile change, each with its expected saving, in `.codeyam/plans/` for review. None of them are run here.

## Rules

- Change no source code and no limits in this plan. Measure only.
- Every number in the report is measured in this run, from a named build and commit, never estimated.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_budgeted_file_is_measured` | 0 | exact | required | files in `site/pkg-budget.txt` with no current size, `v0.1.0` size and top contributors in the report |
| `candidates_have_measured_savings` | 0 | exact | required | proposed changes without a measured byte saving on at least one real file |
| `limits_unchanged` | 0 | exact | required | changes to `site/pkg-budget.txt` in this plan's commit |
