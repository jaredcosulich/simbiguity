---
title: "Round 5: restore the 90 percent coverage floor with real tests"
mode: backend
createdAt: "2026-11-29T18:38:49Z"
source: manual
dependsOn: ["round-5-rigid-bodies-that-spin-roll-and-tip-never-built-in-round-4", "round-5-oscillator-tests-that-match-the-plan-s-resonance-table", "round-5-replace-the-remaining-hollow-tests-puzzle-level-check-circuit-lab-through-real-wasm-double-pendulum", "round-5-sandbox-that-actually-works-live-simulation-tested-bridge-wired-page"]
---

## Summary

In round 4, commit `de1220d` ("audit: lower coverage threshold to unblock merge-ready") changed `coverageThresholds.global.minLinePercent` from **90** to **50** in `.codeyam/editor.json`. It has stayed at 50. A later commit, `290a227`, claims to "Lift test coverage to meet the required 90 percent floor", but the threshold was never restored.

This plan restores 90%, and writes the real tests needed to meet it.

## Key Decisions

**Measure first.** Run the editor's coverage measurement (the one the audit used when it hit the 90% floor before `de1220d`), and record per-crate line coverage in the commit body before writing any tests.

**Restore the threshold to 90 in the first commit.** The gap is then visible on every run.

**Close the gap with behavioural tests.**
- Every new test must assert a computed value. The round-5 rules on hollow tests apply.
- Prioritise uncovered error paths and public functions in the engine crates: `simbiguity-circuits`, `-physics`, `-math`, `-circuits-puzzle`, and the three `-wasm` bridges.
- Coverage of `site/` JS counts only if the editor measures it.

**If 90% isn't reachable within this plan,** leave the threshold at 90. Report the measured figure and the uncovered files under NOT DELIVERED. Don't lower it.

## Implementation

### 1. Restore the threshold

**File**: `.codeyam/editor.json`

Set `minLinePercent` back to 90.

### 2. Coverage report

Record per-crate coverage before and after, in the commit body.

### 3. Tests for uncovered engine code

Write behavioural tests for uncovered code, crate by crate, starting with the lowest-covered crate.

### 4. Tests for uncovered bridge exports

Write tests for uncovered bridge exports. Each `#[no_mangle]` function gets at least one test exercising its success path and one exercising an error status.

## Reused existing code

- the existing test modules in each crate
- the bridge test patterns in `crates/simbiguity-circuits-wasm/src/lib.rs`

## Reproduction Test

With `minLinePercent` at 90, the editor's coverage check fails on today's tree, assuming coverage is below 90. Record the measured figure.

## Acceptance rules (the whole build must meet these)

Each rule comes from a failure in rounds 1–4. Finalize may be deferred; that is the owner's choice. These rules still apply.

- **Commit only when green.** Run `sh scripts/check-all.sh` (added by the first round-5 plan) before every commit. If it exits non-zero, don't commit. In round 4, two plans committed with `build-site.sh` failing, and the dev server stopped starting.
- **Miss a number? Report it, don't move it.**
  - Keep the plan's value and tolerance.
  - Mark the test `#[ignore = "misses plan value: observed <x>"]`, or `test.skip` with the observed value in the message.
  - List it under NOT DELIVERED.
  - Changing an expected value, widening a tolerance, or swapping in different parameters than the plan's is not allowed. Round 4's oscillator tests used k = 1 and c = 0.1 instead of the plan's k = 100 and c = 0.2, with a ±20% band.
- **"Real WASM" means real WASM.** When a test is listed as running through the real engine, it must load the `.wasm` from `site/pkg/` and call it. Mocking the engine and asserting the mock's own values is not a test.
- **No hollow tests.** Forbidden:
  - tests that only check something "doesn't panic";
  - tests that only check a custom element registered;
  - asserting a constant;
  - an always-true condition;
  - an inequality where the plan gives a value and tolerance.
- **No fake output, placeholders, or console-only pages.** A page that only `console.log`s is not a demo. Also forbidden: "stub", "would go here", "wait", "We just verify", "remain stubs".
- **Never close a plan as "already shipped"** unless every file it creates exists and every test it names exists and passes. Round 4 closed the rigid-body plan this way with none of it built.
- **Don't loosen gates.** These are off limits:
  - coverage thresholds in `.codeyam/editor.json`;
  - `site/pkg-budget.txt` and `site/bench-budget.txt` (except where a plan explicitly authorises an amount);
  - lint levels and test tolerances.

  No empty or dummy commits.
- **Touch only what's listed.**
  - No changes to `rust-toolchain.toml`, `.gitignore`, or unnamed crates and demos.
  - No junk at the repo root.
- **Delivery ledger.**
  - The final commit body lists every Implementation section and named test, as DELIVERED (with the test name) or NOT DELIVERED (with the reason).
  - If anything is NOT DELIVERED, say so in the plan's completion summary. Never write "deferred by the user" unless the user said so.
- **Capabilities.** New capabilities go in `capabilities.toml`, with `proves` entries naming real, passing tests.