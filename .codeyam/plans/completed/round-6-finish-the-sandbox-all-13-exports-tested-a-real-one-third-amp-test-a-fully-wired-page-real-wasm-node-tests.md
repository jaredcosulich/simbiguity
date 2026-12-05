---
title: "Round 6: finish the Sandbox — all 13 exports tested, a real one-third-amp test, a fully wired page, real-WASM Node tests"
mode: ui
createdAt: "2026-12-01T15:04:35Z"
source: manual
dependsOn: ["round-6-speed-checks-that-hold-on-any-machine-ratio-budgets-out-of-the-site-build-and-the-20x-sparse-speedup-enforced"]
---

## Summary

The Sandbox is still only partly built after two rounds. The round-5 independent review of `f1c564f` reported "0 delivered, 2 partly, 4 missing".

**The page uses 4 of the bridge's 13 exports.**
- It calls `sandbox_new`, `sandbox_place`, `sandbox_pick_cell` and `sandbox_load_share`.
- It never calls `sandbox_remove`, `sandbox_set_value`, `sandbox_undo`, `sandbox_redo`, `sandbox_reset`, `sandbox_issue_text`, `sandbox_share`, `sandbox_part_cell` or `sandbox_part_info`.
- So there's no inspector, no undo, no share, no issue text and no probes.

**The bridge has 1 test** for its 13 exports (`crates/simbiguity-render-wasm/src/sandbox.rs`).

**The named engine test is still fake.** `sandbox_build_battery_and_bulb_reads_one_third_amp` (`crates/simbiguity-circuits-puzzle/src/lib.rs:~890`):
- builds a bare `Circuit` with a 1.5 V battery and a 6 V/3 W bulb;
- asserts 0.125 A;
- never touches `SandboxSession`.

The round-5 ledger claimed it was "rewritten directly and passes". It wasn't.

**The Node tests** (`site/demos/sandbox/sandbox.test.js`) only check that custom elements registered.

**Scenarios.** There are two near-empty captures (`sandbox-blank-canvas`, `sandbox-empty-board`) and one component capture. None shows a circuit.

`SandboxSession` now owns a live `CircuitSim` (`step` calls `self.sim.step(dt)`), so the engine foundation is there.

## Key Decisions

**One JS module owns the bridge.**
- `site/demos/sandbox/sandbox-api.js` (new) wraps every `sandbox_*` export in a `Sandbox` class.
- The page components and the Node tests both use it, so the tests exercise exactly what the page runs.
- It loads WASM from bytes or a URL, like `loadCircuits`.

**Probes reuse the Circuit Lab scope.**
- Add two exports, `sandbox_probe(h, x, z)` and `sandbox_probe_samples_ptr/len(h, i)`, backed by the `CircuitSim` probes the AC plan added.
- The page renders them with `ScopeView` (`site/demos/circuit-lab/components/scope-view.js`).

## Implementation

### 1. Engine tests in `simbiguity-circuits-puzzle`

**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`

1. Rename the bare-circuit test to `bare_circuit_1_5v_battery_and_6v_bulb_reads_0_125_amp`.
2. Add these, all through `SandboxSession`:

| Test | Expected |
|---|---|
| `sandbox_build_battery_and_bulb_reads_one_third_amp`: place a 9 V battery, a 9 V/3 W bulb and 2 wires | `part_info` current is 0.33333 ± 1e-5 A |
| Add a wire across the battery | issues contain `ShortCircuit` |
| Undo | 0.33333 A again |
| A 1 µF capacitor charged to 5 V through 1 kΩ for 50 ms (50 τ), then an unrelated wire placed | still 5.000 ± 1e-6 V |
| `set_value` 100 Ω → 220 Ω, then undo | 100 Ω |
| 12-part build through `encode_share_v2` / `decode_share_v2` | identical parts; a v1 code still decodes |

### 2. Bridge tests: every export

**File**: `crates/simbiguity-render-wasm/src/sandbox.rs`

- Every export, including the new probe ones, gets one success-path test and one error-path test: a bad handle, or an occupied or empty cell.
- An error must return a negative status, with non-empty `sb_last_error` text.
- That's at least 30 tests.

### 3. `sandbox-api.js` and the page

**Files**:
- `site/demos/sandbox/sandbox-api.js` (new)
- `sandbox.js`
- `components/*.js`

The page gets:
- palette → place;
- click to select, with the inspector showing `part_info` and editing values via `set_value`;
- R to rotate;
- Delete to remove;
- a toolbar with undo/redo/reset/share;
- an issues panel showing `issue_text`;
- a probe tool feeding two scope channels;
- the URL hash holding the share code;
- an animation loop calling `step`.

### 4. Node tests through the real WASM

**File**: `site/demos/sandbox/sandbox.test.js`

Load `site/pkg/simbiguity_render_wasm.wasm` and drive it only through `Sandbox` from `sandbox-api.js`, repeating the first table's checks:
- battery + bulb + 2 wires → 0.3333 ± 1e-4 A;
- short → non-empty issue text;
- undo → 0.3333 A;
- share → load → identical part list;
- probe a capacitor charging and check the sample count and the final value.

Registration tests may stay, but they don't count.

### 5. Scenarios

Capture four distinct scenarios through the URL share code:
- the empty board;
- a lit 9 V bulb with the inspector open;
- an LED with its resistor, probed on the scope;
- a short-circuit diagnostic.

Delete `sandbox-blank-canvas` if it duplicates the empty board. The render budget is 281,000; finish within it.

## Acceptance Values

| Quantity | Value | Tolerance | Context |
|---|---|---|---|
| Bulb current | 0.33333 A | ± 1e-5 A | 9 V battery, 9 V/3 W bulb, 2 wires |
| Capacitor voltage | 5.000 V | ± 1e-6 V | 1 µF cap charged to 5 V through 1 kΩ for 50 ms |
| Resistor value | 100 Ω | Exact | After `set_value` 100 Ω → 220 Ω and undo |

## Reused existing code

- `SandboxSession`, `place_part` and `set_value` (`crates/simbiguity-circuits-puzzle/src/lib.rs:456-560`)
- `encode_share_v2` / `decode_share_v2` (`crates/simbiguity-circuits-puzzle/src/share.rs`)
- the `CircuitSim` probes
- `ScopeView` (`site/demos/circuit-lab/components/scope-view.js`)
- `loadCircuits`' byte-loading pattern (`site/js/simbiguity.js`)
- the real-WASM test pattern in `site/demos/circuit-lab/experiments.test.js`

## Reproduction Test

`sandbox_build_battery_and_bulb_reads_one_third_amp`, through `SandboxSession`. If today's part_info already returns the solved current, record that. The test's job is to prove the Sandbox path, which nothing tests today.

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