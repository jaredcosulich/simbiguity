---
title: "WASM size budgets take per-feature allowance files so parallel branches stop failing after rebase"
mode: backend
createdAt: "2026-12-26T22:41:58Z"
source: manual
---

## Summary

Branches built in parallel keep failing the house WASM size gates after a rebase. Each branch fits its budget against the base it started from. After rebasing onto a sibling that also grew the bridge, or that ratcheted the budget down, the combined build is over. The observation obs-73d84d71778c (2026-12-23) put `simbiguity_house_wasm.simd.wasm` at 370,538 B, about 2.5 KB from a 373,044 B cap. That cap is not in the budget file at all. It is the leftover absolute assertion of a finished one-time size-reduction test.

Two mechanisms cause the repeats:

1. **Hidden fixed caps.** Old "reduced by at least N bytes" acceptance tests compare the live binary to a historical baseline forever: `house_wasm_size_reduced` in `repo-rules` and again in `xtask`. They act as second ceilings that no budget edit can raise.
2. **Shared edit point.** The ratchet in `scripts/check-budgets.sh` keeps each budget within about 4% of the measured size. Every feature that grows the bridge edits the same last line of `site/pkg-budget/simbiguity_house_wasm.txt`. Two branches therefore conflict, or one branch's tightening uses up the other's room.

This plan retires the hidden caps and adds per-feature allowance files. A branch records its own growth in its own file, so parallel branches add up instead of colliding. Splitting the bridge was considered and deferred (see Key Decisions).

## Investigation

- **Current numbers** (`site/pkg-budget/simbiguity_house_wasm.txt`, at origin/main 2026-12-26): `simbiguity_house_wasm.wasm 344000`, last measured 337,144 B. `simbiguity_house_wasm.simd.wasm 358000`, last measured 350,833 B, after the lived-in-rooms ratchet. Headroom today is about 7 KB on SIMD, so the bridge is not at the cap this minute. The file's own SIMD `measured` trail, though, shows how parallel branches pushed that line back and forth: 365,233 → 372,772 (+7.5 KB) → 375,468 (+2.7 KB) → 368,507 (−7.0 KB) → 373,105 (+4.6 KB) → 350,833 (−22.3 KB).
- **Hidden cap 1** (`repo-rules/src/pkg_budget_tests.rs:733`, `house_wasm_size_reduced`): when `site/pkg/simbiguity_house_wasm.simd.wasm` exists, it asserts `actual - 397_044 <= -24_000`, so the binary must stay at or under 373,044 B. That is the "373,044 B cap" in obs-73d84d71778c. The scalar side asserts `actual - 402_366 <= -24_000`, which caps it at 378,366 B. These assertions proved a one-time reduction in the commit that removed `core::fmt`. They keep running as fixed ceilings.
- **Hidden cap 2** (`xtask/src/wasm_size_reduction.rs:241`, `house_wasm_size_reduced`): the same shape at `-12_000` against `HOUSE_WASM_BASELINE_MEASURED_BYTES`. Siblings in the same file and in `pkg_budget_tests.rs`, such as `render_wasm_size_reduced` and `circuits_view_wasm_size_reduced`, follow the same pattern for other bridges.
- **The ratchet** (`scripts/check-budgets.sh`, `check_ratchet_entry` / `tightened_budget`) fails when headroom is over 4000 B *and* over 4% of the measured size. It prints "tighten to N", and the branch that hits it commits the tightening.
- **The budget store** is one file per bridge in `site/pkg-budget/`. `load_pkg_budgets` in `repo-rules/src/pkg_budget_tests.rs` and `repo_rules::wasm_budget::load_budget_source` read every `*.txt` file there. That split was itself an earlier fix for parallel-plan conflicts (completed plan `capabilities-timing-inventory-size-budgets-and-bridge-export-lists-live-in-one-file-per-entry-so-parallel-plans-stop`). Allowances extend the same idea one level down.

## Key Decisions

- **Retire the absolute delta assertions; keep what they proved.** Once a reduction has landed, the budget file is the only ceiling. In each `*_size_reduced` and `*_saved_bytes` test, keep the parts that check source and features (for example `clamp_f64` exists, and features are gated). Turn the live-binary delta into a check of the *recorded* history: the budget file's comment trail must still carry the reduction's `measured` line. Do not compare the live size to a historical baseline. That removes the 373,044 B ceiling no plan could see.
- **Per-feature allowance files.** `site/pkg-budget/allowances/<wasm file>/<slug>.txt` (new) holds one line, `+<bytes> <reason>`. The effective budget is the base line in `site/pkg-budget/<bridge>.txt` plus the sum of the allowances. Each branch writes only its own file, so a rebase never conflicts, and two branches' growth adds up instead of the later one failing. `check-budgets.sh`, `load_budget_source` and the ratchet all use the effective budget.
- **Fold allowances at release, not per branch.** `cargo xtask release` (`xtask/src/release.rs`) folds allowances into the base line, writing one `# reason:` comment per folded allowance, deletes the allowance files, and then applies the ratchet once. Between releases the ratchet still catches a bridge that *shrank* past the slack. It reports against the effective budget.
- **Splitting the bridge is deferred.** The house bridge links the shared frame encoder, props and texture code. Splitting it means new exports, a second wasm fetch on the house page, and demo changes. That is larger and riskier than the allowance change. With the hidden cap gone and about 7 KB of headroom now, a split is not yet needed. Record it as the fallback in the budget file's header comment.

## Implementation

### 1. Effective budgets from allowances

**File**: `repo-rules/src/wasm_budget.rs`

Add allowance loading: parse `allowances/<file>/*.txt`, reject a line without `+<int>` and a reason, and return base + sum per wasm file. `load_budget_source` and the `parse_pkg_budget` callers use it.

**File**: `scripts/check-budgets.sh`

Compute the effective budget the same way, with plain POSIX `sh`/`awk`, before `check_wasm_size` and `check_ratchet_entry`.

### 2. Retire the hidden caps

**Files**: `repo-rules/src/pkg_budget_tests.rs`, `xtask/src/wasm_size_reduction.rs`

Replace the live-binary baseline deltas in `house_wasm_size_reduced` (both copies), and in the other `*_size_reduced` / `*_saved_bytes` tests that compare the live binary to a historical baseline, with checks of the recorded history. Keep the source and feature assertions exactly.

### 3. Fold at release

**File**: `xtask/src/release.rs`

Before `commit_release_prep`, fold allowances and include `site/pkg-budget` in the release commit's paths.

### 4. Tests

**Files**: `repo-rules/src/wasm_budget_tests.rs`, `repo-rules/src/check_budgets_tests.rs`, `xtask/src/release_tests.rs`

Cover these cases:

- Two allowances sum.
- A malformed allowance is rejected, naming its path.
- The ratchet uses the effective budget.
- A binary at base + allowance passes where base alone fails.
- Release folds allowances and deletes their files.

## Reused existing code

- `load_budget_source` and `default_budget_path` in `repo-rules/src/wasm_budget.rs`
- `check_ratchet_entry` and `tightened_budget` in `scripts/check-budgets.sh`
- `commit_release_prep` in `xtask/src/release.rs`
- `load_pkg_budgets` and `check_wasm_size` in `repo-rules/src/pkg_budget_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `allowances_sum_into_the_effective_budget` | 2 | — | required | two allowance files on one bridge both count |
| `house_wasm_size_reduced` | 0 | — | required | live-binary baseline comparisons left in the test |

## Scenarios to Demonstrate

- Branches A (+2 KB) and B (+3 KB) each add an allowance for the house SIMD bridge. Each rebases onto the other without a conflict, and the combined binary passes at base + 5 KB.
- A binary over base + allowances fails with a message naming the allowance files that were counted.
- `cargo xtask release 0.7.0 --dry-run` lists the allowances it would fold.