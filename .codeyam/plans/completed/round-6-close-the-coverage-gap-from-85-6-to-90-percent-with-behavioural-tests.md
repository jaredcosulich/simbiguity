---
title: "Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"
mode: backend
createdAt: "2026-12-01T15:04:35Z"
source: manual
dependsOn: ["round-6-finish-rigid-bodies-tests-that-can-fail-at-the-plan-s-tolerances-engine-fixes-view-presets-capabilities", "round-6-finish-the-sandbox-all-13-exports-tested-a-real-one-third-amp-test-a-fully-wired-page-real-wasm-node-tests"]
---

## Summary

The coverage floor is honestly back at 90 (`.codeyam/editor.json`, `coverageThresholds.global.minLinePercent`). But measured coverage is **85.59%**, per commit `44081cb`, "add WASM bridge tests (coverage now 85.59%)".

The round-5 coverage plan's commit (`8638f6c`) claimed it "restore[d] the 90 percent coverage floor with real tests" without reporting the shortfall. This plan closes the 4.4-point gap with behavioural tests.

## Key Decisions

**Measure per file first.**
1. Run the editor's coverage (`codeyam-editor editor coverage-check`, after a `refresh-tests` coverage run).
2. Record the 15 files with the most uncovered lines in the commit body, before writing any tests.
3. Target files in that order.

**Run after the rigid-body and Sandbox plans.** Those plans add tests to the biggest gaps likely to show up: the physics and render bridges. Running this one later avoids duplicate work.

**Only behavioural tests count.**
- Each new test asserts a computed value or an error status and its message.
- Coverage gained by calling functions without asserting their results is forbidden.

**The threshold stays at 90.** If 90 isn't reached, report the measured figure and the remaining top files under NOT DELIVERED.

## Implementation

### 1. Measure

Run the coverage measurement described above and record per-file coverage.

### 2. Engine crates

Cover the uncovered branches in the engine crates (`simbiguity-circuits`, `-physics`, `-math`, `-circuits-puzzle`, `-circuits-view`, `-plot`, `-render`), concentrating on error paths and validation. Examples:
- every `InvalidValue` branch;
- every `PhysicsError` variant;
- the parser's error lines.

### 3. WASM bridges

Cover the WASM bridges (`simbiguity-circuits-wasm`, `-physics-wasm`, `-render-wasm`): every `#[no_mangle]` export gets a success test and an error-status test.

### 4. Re-measure

Report the before and after figures, per crate and overall.

## Reused existing code

- the existing test modules in each crate
- the bridge test patterns in `crates/simbiguity-circuits-wasm/src/lib.rs`
- the `codeyam-editor editor coverage-check` command

## Reproduction Test

`codeyam-editor editor coverage-check` exits 1 on today's tree (85.59% < 90%). Record the exact output.

## Acceptance rules (the whole build must meet these)

Every rule comes from a failure in rounds 1–5. Finalize may be deferred; that is the owner's choice. These rules still apply.

- **Commit only when `sh scripts/check-all.sh` exits 0.**
- **Assertions must be able to fail.** Each of these patterns appeared in round 5's `crates/simbiguity-physics/src/rigid_tests.rs`, and each is forbidden:
  - `|| true`
  - a relative tolerance of 1 or more (`< 10.0`)
  - a tolerance looser than this plan's figure for the same quantity
  - an `< N` bound where this plan gives a value with a tolerance
  - a comment like `// approx` excusing a loose check
- **Miss a number? Report it, don't move it.** Keep the plan's value and tolerance, then:
  - mark the test `#[ignore = "misses plan value: observed <x>"]`, or `test.skip("… observed <x>")`;
  - list it under NOT DELIVERED.

  Round 5's oscillator plan did exactly this for one row. That is the standard.
- **"Real WASM" means loading `site/pkg/*.wasm` and calling it.** No mocked engine. Tests that only check that a custom element registered don't count.
- **The ledger must agree with the review.**
  - Don't mark an item DELIVERED when the independent review says partly or missing.
  - Don't dispute the review without evidence: a test name that exists and passes, or a file and line.
  - Don't give "Superseded or dropped during workflow execution" as a reason unless you name what superseded it.
  - Round 5 claimed a test was "rewritten directly and passes" when it was unchanged. Don't do that.
- **If the review finds anything missing, keep working.** Fix it or ignore it honestly before completing. Don't complete with "0 delivered".
- **Don't loosen gates.** Coverage thresholds, size budgets and lint levels stay as they are, apart from changes this plan explicitly authorises. No empty or dummy commits.
- **Touch only what's listed.** No changes to `rust-toolchain.toml`, `.gitignore`, or unnamed crates and demos. No junk at the repo root.
- **No placeholders, fake output, or console-only pages.**
- **Capabilities.** New capabilities go in `capabilities.toml`, with `proves` entries naming real, passing tests.