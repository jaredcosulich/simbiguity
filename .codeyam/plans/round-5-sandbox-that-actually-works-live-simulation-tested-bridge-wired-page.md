---
title: "Round 5: Sandbox that actually works — live simulation, tested bridge, wired page"
mode: ui
createdAt: "2026-11-29T18:38:49Z"
source: manual
dependsOn: ["round-5-green-again-authorised-render-budget-one-check-all-script-and-a-screenshot-test-that-compares-pixels"]
---

## Summary

The Sandbox (round 4) is engine scaffolding with no page and no proof.

**The page does nothing.** `site/demos/sandbox/sandbox.js` boots, finds the canvas, and runs `console.log("Booted sandbox UI")`. The Web Components under `components/` render static markup and import nothing from the engine.

**The bridge is untested.** `crates/simbiguity-render-wasm/src/sandbox.rs` has 13 exports with 0 tests:
- `sandbox_new`, `sandbox_place`, `sandbox_remove`, `sandbox_set_value`
- `sandbox_undo`, `sandbox_redo`, `sandbox_reset`
- `sandbox_issue_text`, `sandbox_share`, `sandbox_load_share`
- `sandbox_pick_cell`, `sandbox_part_cell`, `sandbox_part_info`

**The engine session doesn't simulate.** `SandboxSession` (`crates/simbiguity-circuits-puzzle/src/lib.rs:456`) has `fn step(&mut self, _dt) {}`, an empty body. There's no live `CircuitSim`, so capacitors never charge and nothing preserves state across edits.

**The named test doesn't test the Sandbox.** `sandbox_build_battery_and_bulb_reads_one_third_amp` never creates a `SandboxSession`. It builds a 1.5 V battery and a 6 V/3 W bulb directly, and asserts 0.125 A. That isn't the plan's 9 V/3 W → 1/3 A.

**The Node tests only check that custom elements registered.**

## Key Decisions

**`SandboxSession` owns a live `CircuitSim`.**
- Every edit rebuilds the circuit through `build_circuit`.
- It copies capacitor voltage and inductor current from the old sim, for parts at the same cell with the same kind.
- `step(dt)` advances the sim.
- `part_info(cell)` returns kind, values, voltage across and current through, all from the solution.

**The page is driven by the bridge.**
- The palette selects a kind; clicking a cell calls `sandbox_place`; clicking a part selects it; the R key rotates.
- The inspector edits values through `sandbox_set_value` and shows `sandbox_part_info`.
- The toolbar handles undo/redo/reset/share.
- Issue text comes from `sandbox_issue_text`.
- The probe tool attaches up to 2 scope channels, using `ScopeView` from `site/demos/circuit-lab/components/scope-view.js`.
- The URL hash holds the v2 share code.
- The 3D board renders through `c3d_*` / `Circuit3D`, like the puzzle page.

**Budget.** The render budget of 281,000 is set by the round-5 unblock plan. Finish within it.

## Implementation

### 1. A live simulation in `SandboxSession`

**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`

Engine tests:
- Rename the existing test to `bare_circuit_battery_and_bulb_reads_0_125_amp`. Add the real `sandbox_build_battery_and_bulb_reads_one_third_amp`: a `SandboxSession`, then place a 9 V battery, a 9 V/3 W bulb, and 2 wires. `part_info(bulb).current` is 0.33333 ± 1e-5 A.
- Place a wire that shorts the battery. The issue list contains `ShortCircuit`.
- Undo. The current is back to 1/3 A.
- A capacitor charged to 5 V keeps 5.000 ± 1e-6 V after an unrelated wire is added.
- `set_value` on the resistor, then undo, restores the old value.
- A 12-part build round-trips through `encode_share_v2` / `decode_share_v2`, and every part matches. v1 codes still decode.

### 2. Bridge tests

**File**: `crates/simbiguity-render-wasm/src/sandbox.rs`

Give each of the 13 exports at least one Rust test calling it. Error paths (a bad handle, an occupied cell) return negative statuses with `sb_last_error` text.

### 3. Page

**Files**:
- `site/demos/sandbox/sandbox.js`
- `components/*.js`

Wire the page to the bridge as described in Key Decisions. Delete the `console.log`.

### 4. Node tests through the real WASM

**File**: `site/demos/sandbox/sandbox.test.js`

1. Load `site/pkg/simbiguity_render_wasm.wasm`.
2. Through the same JS module the page uses:
   - build battery + bulb + 2 wires and read 0.3333 ± 1e-4 A;
   - short it and read non-empty issue text;
   - undo and read 0.3333 A again;
   - share, load into a new session, and get an identical part list.
3. Keep one registration test if wanted, but it doesn't count toward the plan.

### 5. Scenarios

Capture four distinct scenarios through the share code in the URL:
- an empty board;
- a lit 9 V bulb;
- an LED with its resistor probed on the scope;
- a short-circuit diagnostic.

All PNG bytes must differ.

## Reused existing code

- `PuzzleSession`, `BoardEdits` and `build_circuit` in `crates/simbiguity-circuits-puzzle/src/lib.rs`
- `encode_share_v2` / `decode_share_v2` in `crates/simbiguity-circuits-puzzle/src/share.rs`
- `CircuitSim`
- the puzzle page's placement and picking in `site/demos/circuit-puzzles/game.js`
- `ScopeView`
- `WebGL2Executor` (`site/js/webgl2-executor.js`)
- `site/js/boot.js`

## Reproduction Test

`sandbox_build_battery_and_bulb_reads_one_third_amp`, rewritten to use `SandboxSession`. It fails today, because the session has no simulation and `part_info` returns no solved current.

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