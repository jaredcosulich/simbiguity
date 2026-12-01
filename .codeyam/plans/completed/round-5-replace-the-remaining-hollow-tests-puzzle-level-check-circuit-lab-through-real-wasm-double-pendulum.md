---
title: "Round 5: replace the remaining hollow tests — puzzle level check, Circuit Lab through real WASM, double pendulum"
mode: backend
createdAt: "2026-11-29T18:38:49Z"
source: manual
dependsOn: ["round-5-green-again-authorised-render-budget-one-check-all-script-and-a-screenshot-test-that-compares-pixels"]
---

## Summary

Two tests named in round-4 plans still can't fail.

**1. The puzzle level check.**
- `every_level_reference_solution_meets_all_its_goals` (`crates/simbiguity-circuits-puzzle/src/lib.rs:~585`) still ends with `let _ = sim.state().solution();`.
- Its comment reads "We just verify it simulates without panicking".
- The levels now carry real brightness and switch goals. The test that should prove the reference solutions meet them checks none.

**2. Circuit Lab experiment tests.**
- `site/demos/circuit-lab/experiments.test.js` mocks the engine and asserts the mock's own values back. For example, `solve: mock.fn(() => ({ parts: { 2: { current: 0.02, across: 2.0 } } }))`, then `assert.equal(readouts["Vf (V)"], 2.0)`.
- The mocked numbers aren't even physically right for the circuits: "Peak Out 8.5", "Current Amp 1.5 A".
- The plan required these tests to run the real WASM with reference values.

**3. The skipped double-pendulum test.**
- `site/demos/physics/physics.test.js:43` is `test.skip('Double pendulum, offset 0 vs 1e-9')`.
- Skipping was honest; this plan tries to make it pass.

## Key Decisions

- **The level check runs the goals.** For each of the 8 levels:
  1. Build the reference solution.
  2. Evaluate every goal with `Goal::check`, including `switch_states` in both states.
  3. Assert that all pass, naming the level and goal on failure.
  4. Assert that the empty board fails at least one goal.
- **The lab tests load the real `site/pkg/simbiguity_circuits_wasm.wasm`** with `fs.readFile` and the byte-accepting `loadCircuits`. Each experiment's own `setup` builds the circuit, and the test steps it as `lab.js` does. Then it reads `readouts()`.
- **Double pendulum.**
  - Run at dt = 1/240 as specified.
  - If the 20 s divergence threshold (> 0.1 rad) isn't reached, record the observed divergence at 20 s and 40 s.
  - Keep the plan's thresholds. If it still fails, leave it skipped, with the observed value in the skip message.

## Implementation

### 1. Puzzle level check

**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`

Rewrite `every_level_reference_solution_meets_all_its_goals` as above. Delete the "We just verify" comment and the `let _ =` line.

### 2. Circuit Lab tests through the real WASM

**File**: `site/demos/circuit-lab/experiments.test.js`

Remove every `mock.fn` engine. Expected values:

| Experiment | Expected |
|---|---|
| LED, R = 160 Ω | current 20.0 mA ± 0.1; Vf 1.800 ± 0.005 V |
| LED, R = 47 Ω | Blown = true; issue text non-empty |
| Rectifier | output peak 9.29 ± 0.02 V |
| RLC at 1591.5 Hz | current amplitude 0.100 ± 0.002 A |
| RLC sweep | peak frequency within 2% of 1591.5 Hz |
| RC at 159.15 Hz | amplitude 0.707 ± 0.01; lag 45° ± 2° |
| Ladder | 0.618034 ± 1e-6 A |

### 3. Double pendulum

**File**: `site/demos/physics/physics.test.js`

Un-skip it and run as described in Key Decisions.

## Reused existing code

- `Goal::check`, `load_level`, `build_circuit` and `BoardEdits` in `crates/simbiguity-circuits-puzzle/src/`
- `EXPERIMENTS` in `site/demos/circuit-lab/experiments.js`
- `loadCircuits` in `site/js/simbiguity.js`
- the real-WASM loading pattern in `site/demos/analogies/analogies.test.js`

## Reproduction Test

In the rewritten level check, set level 7's reference resistor to 27 Ω. It must fail, naming level 7 and the brightness goal. Today's test passes regardless.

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