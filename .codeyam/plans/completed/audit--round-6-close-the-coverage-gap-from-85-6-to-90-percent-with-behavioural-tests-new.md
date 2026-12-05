---
title: "audit -- Round 6: close the coverage gap from 85.6 to 90 percent with behavioural tests"
mode: backend
createdAt: "2026-12-02T21:52:59Z"
prefix: "audit"
source: manual
---

## Summary

This plan closes the 4.4-point gap with behavioural tests, restoring the `coverageThresholds.global.minLinePercent` floor of 90.

## Key Decisions

1. **Measure per file first:** Run the editor's coverage (`codeyam-editor editor coverage-check`, after a `refresh-tests` coverage run). Record the 15 files with the most uncovered lines in the commit body before writing any tests. Target files in that order.
2. **Timing:** Run after the rigid-body and Sandbox plans to avoid duplicate work on the physics and render bridges.
3. **Behavioural tests only:** Each new test must assert a computed value or an error status and its message. Coverage gained merely by calling functions without asserting results is forbidden.
4. **The threshold stays at 90:** If 90 isn't reached, report the measured figure and the remaining top files under NOT DELIVERED.

## Implementation

### 1. Measure and Record

**File**: `.git/COMMIT_EDITMSG`

Run the coverage measurement and record the per-file coverage in the commit body. Based on initial measurement, the top engine and WASM files to target include:
- `crates/simbiguity-render-wasm/src/puzzle.rs`
- `crates/simbiguity-circuits-view/src/board_layout.rs`
- `crates/simbiguity-render-wasm/src/sandbox.rs`
- `crates/simbiguity-circuits/src/mna.rs`
- `crates/simbiguity-circuits-puzzle/src/share.rs`
- `crates/simbiguity-render-wasm/src/lib.rs`
- `crates/simbiguity-circuits-puzzle/src/lib.rs`
- `crates/simbiguity-circuits-view/src/board.rs`
- `crates/simbiguity-physics-wasm/src/lib.rs`
- `crates/simbiguity-circuits-wasm/src/lib.rs`
- `crates/simbiguity-physics/src/world.rs`
- `crates/simbiguity-circuits-view/src/lib.rs`

### 2. Engine crates

**File**: `crates/simbiguity-circuits-view/src/board_layout.rs`
**File**: `crates/simbiguity-circuits/src/mna.rs`
**File**: `crates/simbiguity-circuits-puzzle/src/share.rs`
**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`
**File**: `crates/simbiguity-physics/src/world.rs`
**File**: `crates/simbiguity-circuits-view/src/board.rs`
**File**: `crates/simbiguity-circuits-view/src/lib.rs`

Cover the uncovered branches in the engine crates (`simbiguity-circuits`, `-physics`, `-math`, `-circuits-puzzle`, `-circuits-view`, `-plot`, `-render`). Focus on error paths and validation, such as:
- every `InvalidValue` branch;
- every `PhysicsError` variant;
- the parser's error lines.

### 3. WASM bridges

**File**: `crates/simbiguity-circuits-wasm/src/lib.rs`
**File**: `crates/simbiguity-physics-wasm/src/lib.rs`
**File**: `crates/simbiguity-render-wasm/src/lib.rs`
**File**: `crates/simbiguity-render-wasm/src/puzzle.rs`
**File**: `crates/simbiguity-render-wasm/src/sandbox.rs`

Cover the WASM bridges. Every `#[no_mangle]` export gets a success test and an error-status test.

### 4. Re-measure

Report the before and after figures, per crate and overall, ensuring the ledger agrees with the review. Follow strict acceptance rules (e.g., no loose tolerances like `< 10.0` or `|| true`, record exact numbers, and use real WASM loads).

## Reused existing code

- the existing test modules in each crate
- the bridge test patterns in `crates/simbiguity-circuits-wasm/src/lib.rs`
- the `codeyam-editor editor coverage-check` command

## Reproduction Test

`codeyam-editor editor coverage-check` exits 1 on today's tree. The exact output is:

```
coverage-check: FAIL — 1 threshold failure(s) at 86.4% global
  - global: 86.4% < required 90.0%
See /workspace/.codeyam/coverage-check.json for the full JSON report.
```