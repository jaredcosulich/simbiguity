---
title: "Round 6: speed checks that hold on any machine — ratio budgets, out of the site build, and the 20x sparse speedup enforced"
mode: backend
createdAt: "2026-12-01T15:04:35Z"
source: manual
---

## Summary

The speed budgets only hold on the build agent's machine.

**What the budgets are.** `site/bench-budget.txt` stores absolute medians in µs: `ladder_1000_dc 46000` and `mesh_32_transient_100_steps 18237`.

**Where they run.** `scripts/check-budgets.sh:35-38` runs `cargo run -p xtask bench` and `check-bench` inside `scripts/build-site.sh`. That's the dev server's build step.

**What happens on the owner's Mac:**

| Benchmark | Budget | On the Mac |
|---|---|---|
| ladder | 46,000 µs | 112,000–132,000 µs |
| mesh | 18,237 µs | 63,000–74,000 µs |

So `build-site.sh` exits 1 and the dev server won't start. The round-4 code (`f41666d`) is also 96,000 / 60,000 µs on the same Mac, so this is a machine difference, not a slowdown in the code. Commit `b5401b7`, "Fix dev server by authorising bench budget increase", only fixed it on the agent's machine.

**Also never done.** The round-3 sparse-solver plan required sparse to be at least 20× faster than dense on the 1000-rung ladder. No check enforces that.

## Key Decisions

**Speed checks leave the site build.**
- `build-site.sh` builds WASM and checks *sizes* only. Sizes don't depend on the machine.
- The bench check becomes its own step in `scripts/check-all.sh` and in CI.

**Budgets are ratios to a reference fixture timed in the same process.**
- `xtask bench` already times `Lu::decompose (n=200)`, which is pure dense float work with no allocation in the hot loop. Use it as the reference unit.
- Each budget line becomes `<fixture> <max ratio>`. For example, `ladder_1000_dc 2.5` means "median ≤ 2.5 × the median of `Lu::decompose (n=200)`".
- Measure the ratios on two machines: the agent's, and a check run under `cargo bench`-like load. Set each limit to the larger ratio × 1.5.
- Record both measured ratios in the commit body.

**Structural speed claims become ratio checks.** These hold on any machine:
- `ladder_1000_dc` with the sparse solver must be at least 20× faster than the same ladder forced through `SolverKind::Dense`. Add a `ladder_1000_dc_dense` fixture.
- If 20× isn't met, record the observed ratio and mark it NOT DELIVERED. Don't lower 20.

**Noise control.**
- Each fixture runs at least 15 iterations after 3 warm-ups, and the median is used.
- The check reruns a failing fixture once before failing, to absorb a one-off hiccup.

## Implementation

### 1. Remove the bench from the site build

**Files**:
- `scripts/check-budgets.sh`
- `scripts/build-site.sh`

Remove the `xtask bench` / `check-bench` lines. Leave the size check unchanged.

### 2. Ratio budgets in `check-bench`

**Files**:
- `xtask/src/main.rs`
- `xtask/src/bench.rs`
- `xtask/src/check_budgets_tests.rs`
- `site/bench-budget.txt`

Implement the ratio format described in Key Decisions. Tests:
- a ratio within its limit passes;
- over the limit fails;
- a missing reference fixture fails with a clear message;
- the old absolute format is rejected with a message explaining the new one;
- a failing fixture is rerun once.

### 3. Dense-vs-sparse fixture and its ratio check

**File**: `xtask/src/bench_fixtures.rs`

Add `ladder_1000_dc_dense`, and a `min_speedup ladder_1000_dc_dense ladder_1000_dc 20` line type in the budget file.

### 4. Wire into `check-all.sh` and CI

**Files**:
- `scripts/check-all.sh`
- `.github/workflows/ci.yml`

`check-all.sh` runs the bench check as its own step, after the node tests.

### 5. Verify on a slow machine

To simulate one, run `check-bench` against a hand-written `bench.json` where every fixture, including the reference, is 4× slower. It must pass. This is the regression test for this bug.

## Reused existing code

- `xtask/src/bench.rs` and `bench_fixtures.rs`, including the existing `Lu::decompose (n=200)` fixture
- `check-bench` in `xtask/src/main.rs`
- `SolverKind` in `crates/simbiguity-circuits`

## Reproduction Test

`uniformly_slower_machine_still_passes`: a `bench.json` with every median multiplied by 4 must pass `check-bench`. Today it fails, because the budgets are absolute.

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