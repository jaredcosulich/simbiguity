---
title: "Round 5: green again — authorised render budget, one check-all script, and a screenshot test that compares pixels"
mode: backend
createdAt: "2026-11-29T18:38:48Z"
source: manual
---

## Summary

**The branch is red and the dev server won't start.**
- `sh scripts/build-site.sh` exits 1 with `simbiguity_render_wasm.wasm size (272548) exceeds budget (258060)`.
- The size history shows where it happened. Each figure is the render WASM rebuilt at that commit:

| Commit | Plan | Bytes |
|---|---|---|
| `f41666d` | checks | 246,757 (the budget was set at +4.6%, not the planned +2%) |
| `dd5100c` | transistors | 251,756 |
| `9cd1434` | op-amps | 257,283 |
| `452889f` | puzzle goals | **261,093** (over) |
| `5649715` | Sandbox | **272,548** |

- Nothing stopped those commits.

**The duplicate-screenshot test checks the wrong thing.**
- `xtask/src/screenshot_tests.rs` compares the `.png.hash` files, which hold JSON `renderInputHash` values (hashes of the inputs, not the output).
- Seventeen PNGs are actually byte-identical, in three groups:
  - the 5 circuit-puzzle scenarios (`corrupted-share-link`, `level-select-with-progress`, `mid-build-with-live-current-flow`, `short-circuit-feedback`, `solved-state-with-explanation-and-share`);
  - 5 physics scenarios (`energy-chart-default`, `physics-controls-default`, `physics-header-default`, `physics-readouts-default`, `simulation-view-default`);
  - 7 Sandbox component shots (`sandboxapp-default` … `sandboxtoolbar-default`).

This plan turns the branch green, adds a single check script every plan runs before committing, and makes the screenshot check real.

## Key Decisions

**Re-baseline render once, with authorisation.**
- The release profile is already `opt-level = "z"`, `lto`, `codegen-units = 1`, `panic = "abort"`, `strip` (root `Cargo.toml:13-18`), so there are no easy profile wins left.
- This plan authorises setting the render budget to **281,000** bytes: 272,548 plus about 3%, which leaves room for the Sandbox page plan's remaining work.
- Write a `# reason:` line naming transistors, op-amps, puzzle goals and the Sandbox exports.

**Physics headroom is authorised by the rigid-body plan, not here.** Physics is at 217,721 of 218,000. Don't change it in this plan.

**`scripts/check-all.sh` (new)** runs, in order, and stops at the first failure:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
4. `sh scripts/build-site.sh`
5. `node --test "site/**/*.test.js"`

It's the one command every plan's rules refer to. CI calls it too, so local and CI can't drift.

**Screenshot uniqueness by pixels.** Hash the PNG file bytes with FNV-1a 64, which is already implemented in `crates/simbiguity-circuits-wasm/src/golden.rs`. Fail on any two identical files.
- **Fix the five puzzle scenarios** so each reaches its own state through URL state. These are the real duplicates.
- **Fix the five physics scenarios.** Each must show its own region or state, or be merged into one scenario.
- **Component shots must render the component.** The 7 Sandbox component shots are identical blank harness pages. Fix the harness so each renders its component, or delete those scenarios if a component can't be isolated.

## Implementation

### 1. Render budget

**File**: `site/pkg-budget.txt`

Set the render budget to 281,000, with the reason described in Key Decisions. Confirm that `pkg_budget_tests.rs` still passes; its 5% cap is measured against the current size.

### 2. `scripts/check-all.sh`

**Files**:
- `scripts/check-all.sh` (new)
- `.github/workflows/ci.yml`

Add the script, and make CI call it in place of the separate steps.

### 3. Screenshot test by file bytes

**File**: `xtask/src/screenshot_tests.rs`

Replace the hash-file comparison with a byte comparison.

Red first: on today's tree it must report three duplicate groups, the 5, 5 and 7 files listed in the Summary.

### 4. Recapture or remove duplicates

**Directory**: `.codeyam/scenarios/` and the scenario definitions

Recapture or remove the duplicates as described in Key Decisions, until the new test passes.

### 5. Verify

`sh scripts/check-all.sh` exits 0, and the dev server starts.

## Reused existing code

- the FNV-1a hash in `crates/simbiguity-circuits-wasm/src/golden.rs`
- `xtask/src/pkg_budget_tests.rs`
- `scripts/check-budgets.sh`
- `scripts/build-site.sh`

## Reproduction Test

`test_screenshot_uniqueness`, rewritten to hash PNG bytes, must fail on the current tree and name the 17 duplicate files.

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