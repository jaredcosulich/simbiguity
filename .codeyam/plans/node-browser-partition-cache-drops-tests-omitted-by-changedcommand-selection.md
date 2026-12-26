---
title: "node-browser partition cache drops tests omitted by changedCommand selection"
mode: backend
createdAt: "2026-12-26T22:34:20Z"
source: proposed-plan
---

## Root cause
The `node` test runner's `changedCommand` in `.codeyam/editor.json` invokes `scripts/node-test-select.js` for changed files and terminates with a trailing `#` comment that discards the partition's `runnerArgs`. When a full-partition cache write (`refresh-tests --partition node-browser --write-cache`) executes through that command or only runs a subset of the 19 files declared in `node-browser.testFilePatterns`, the partition cache is overwritten with only the executed subset and drops the remaining ~120 source-declared tests.

## Evidence
- `fnd-311bb9af68be`: `refresh-tests --partition node-browser --write-cache` warned that writing the partition cache dropped 120 source-declared tests not executed by the partition's command.
- `.codeyam/editor.json:946-1018`: `node-browser` declares 19 test files in both `runnerArgs` and `testFilePatterns`.
- `.codeyam/editor.json:3455-3468`: `testRunners.node.changedCommand` ends with `$(node scripts/node-test-select.js {changed_files}) #`, which comments out `runnerArgs`, and `scripts/node-test-select.js:11-23` omits newer shader/browser tests such as `caustics-parity.test.js`.
- Live `codeyam-editor editor test-cache-query --partition node-browser --format json` on HEAD confirms `emittedTests: 49` with only `photo-mode.test.js` and `webgpu-restir-gi.test.js` (23 tests) in the stored JUnit output blob.

## Smallest fix
Ensure full-partition runs of `node-browser` execute all 19 files listed in `.codeyam/editor.json` (by keeping `node-browser`'s full partition command aligned with `testFilePatterns` and keeping `SHADER_TEST_FILES` in `scripts/node-test-select.js` complete so partial runs never overwrite the full partition cache).

## Cost of leaving it
The saved `node-browser` test cache silently loses coverage of ~120 browser and shader-parity tests after targeted runs, weakening stale-test detection and audit accuracy.