---
title: "Follow up: About 87 older node tests (keyed 'test › …') are still unregistered and 3 registry…"
mode: ui
createdAt: "2026-12-31T01:49:32Z"
source: proposed-plan
---

## Summary

The cycle that built plan `cloth-and-rope-curtains-tablecloths-and-ropes-with-position-based-dynamics` closed with this follow-up open on a file it changed:

> About 87 older node tests (keyed 'test › …') are still unregistered and 3 registry entries in webgl2-executor.test.js are orphans; none are from this feature.

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.

## Findings from Exploration

- All ~87 older `node` tests keyed `test › …` and the 3 historical `site/js/webgl2-executor.test.js` orphans from 2026-12-06 have already been reconciled in `.codeyam/test-registry.json` (`reconcile-registry --runner node --partition node --partition node-wasm --include-inherited` reports `adds: 0` and 68/68 matching entries for `site/js/webgl2-executor.test.js`).
- Two live `node`-runner orphans remain in `.codeyam/test-registry.json`: `test › house_demo_load_seconds` (`site/integration/demo-health.test.js:154`) and `test › wind_load_ms` (`site/integration/demo-health.test.js:419`). Both tests exist in `site/integration/demo-health.test.js`, which is excluded from `node` and owned by `node-browser` (alongside the file's other 14 tests).
- One entry in `site/js/webgl2-executor.test.js` (`test › executes GL calls from decoded commands` at line 213) still carries the placeholder comment/description `Verified test behavior`.

## Implementation

### 1. Re-assign mis-registered `demo-health.test.js` entries to `node-browser`

- Remove `test › house_demo_load_seconds` and `test › wind_load_ms` from `runner: "node"` and re-register them under `runner: "node-browser"` in `.codeyam/test-registry.json` with their accurate line numbers and descriptions.
- Verify `codeyam-editor editor reconcile-registry --runner node --partition node --partition node-wasm --include-inherited --format json` reports 0 adds, 0 orphans, and 0 removes.

### 2. Replace the remaining placeholder description in `site/js/webgl2-executor.test.js`

- Replace the `// Verified test behavior` comment above `it("executes GL calls from decoded commands")` in `site/js/webgl2-executor.test.js` with a concrete description of what the test verifies, and update its `.codeyam/test-registry.json` entry to match.

## Choices made for you

- **Switched workflow mode from `ui` to `backend`**: The auto-generated follow-up inherited `mode: ui` from the cloth-and-rope plan, but reconciling test-registry entries and a test comment has zero UI impact.
- **Preserved `scripts/node-test-select.js` default behavior**: Existing tests in `site/js/node-test-select.test.js` explicitly assert that unscoped `selectNodeTestFiles` returns shader integration test files, so we fix the mis-assigned registry entries rather than altering `selectNodeTestFiles`.