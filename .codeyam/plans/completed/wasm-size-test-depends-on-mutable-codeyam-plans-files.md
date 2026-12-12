---
title: "WASM size test depends on mutable .codeyam/plans files"
mode: backend
createdAt: "2026-12-12T22:20:51Z"
source: proposed-plan
---

## Root cause
The `candidates_have_measured_savings` test in `site/integration/wasm-size.test.js` opens six hardcoded plan markdown files from `.codeyam/plans/` with a fallback to `.codeyam/plans/completed/`. Because `.codeyam/plans/completed/` is a rolling retention-pruned archive trimmed to a fixed cap, the test breaks with `ENOENT` whenever those completed plans age out or are moved.

## Evidence
- `fnd-3d77bc1a9e52` (blocked): `candidates_have_measured_savings` failed with `ENOENT` after `drop-unneeded-opt-level-3-overrides.md` moved into `.codeyam/plans/completed/`.
- Verified on HEAD (`dbdef04245d51640798f439d78411f01cd8e7e9a`) at `site/integration/wasm-size.test.js:431-462`, which still loops over six hardcoded filenames under `.codeyam/plans/` and `.codeyam/plans/completed/`.

## Smallest fix
Update `site/integration/wasm-size.test.js` so `candidates_have_measured_savings` verifies the measured candidate savings directly against the permanent report `docs/wasm-size-report.md` (and/or skips completed-plan files that have been pruned), removing its hard runtime dependency on mutable `.codeyam/plans/` paths.

## Cost of leaving it
Once rolling completed-plan retention prunes any of the six WASM investigation plans from `.codeyam/plans/completed/`, the `node-wasm` integration suite will fail with `ENOENT` on unrelated future changes.

## Implementation
1. Add a pure helper `parseCandidateSavings(reportMarkdown)` in `scripts/wasm-size/report.js` that extracts the candidate summary table rows from Section 2 (`## 2. What shrinks them, and at what cost`) of `docs/wasm-size-report.md`, returning each candidate label, measured negative byte savings (`-<N> B`) across real bridge columns, and whether it is marked `Unavailable`.
2. Update `candidates_have_measured_savings` in `site/integration/wasm-size.test.js` to validate the permanent report `docs/wasm-size-report.md` directly via `parseCandidateSavings(report)` and Section 3 (`## 3. What a reasonable limit is` / `site/pkg-budget.txt`), completely removing the loop that opens files under `.codeyam/plans/` and `.codeyam/plans/completed/`. Keep the existing measured-saving assertions (`-134,428 B`, `-26,363 B`, `-25,166 B`, `-12,209 B`, `-38,760 B`).
3. Add unit tests in `site/integration/wasm-size.test.js` covering `parseCandidateSavings` (valid table rows, missing/unmeasured candidates, `Unavailable` rows) and confirming the test file has no runtime reads from `.codeyam/plans/`.

## Reproduction Test
In `site/integration/wasm-size.test.js`, a test asserting that `candidates_have_measured_savings` has no dependency on `.codeyam/plans/` files (and that verifying candidate savings operates purely on `docs/wasm-size-report.md` via `parseCandidateSavings`, failing cleanly when a candidate row has no measured `-N B` saving rather than throwing `ENOENT` on missing plan files) fails red before the fix and passes green after.