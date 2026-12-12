# Why `9a1011fd` Was Committed Over Its WASM Size Limits

- **Commits investigated:** `9a1011fd` ("Fit the PBR shader within 16 texture units"), `26b90082` ("Finish realism work"), `d112b554` (budget raise), `a5221605` (`check-all` gate audit)
- **Toolchain verified:** `rustc 1.99.0 (b940084d7 2026-09-28)` via `rust-toolchain.toml`
- **Editor build:** `codeyam-editor 0.1.27` (`79c7679df20c0e2640e1aa65b70d3e00844ab2d1`), Fast Commit mode (`fastCommit: true`)

## Root Cause

`9a1011fd` did **not** skip `build-site`, did **not** run against stale `site/pkg/` files, and did **not** suffer from a Rust toolchain mismatch. It slipped past the budget gate through a **time-of-check / time-of-use (TOCTOU) hole in `codeyam-editor editor push` under Fast Commit**:

1. Two concurrent cloud-VM sessions on branch `fast-sim-4` edited `crates/simbiguity-render/` from the same base (`3d79ba89`):
   - `vm-1` (`26b90082`, pushed at `08:06:22Z`) added **+2,269 to +2,292 B** to the waves/plants WASM bridges, passing `build-site` with only **29 B / 366 B / 244 B** of headroom left.
   - `vm-2` (pre-rebase commit `5d51b5b`, finalized against `3d79ba89` before `26b90082` was merged in) added **+547 B**, passing `build-site` with **1,759 to 2,103 B** of headroom left.
2. Under Fast Commit, `.git/hooks/pre-commit` skips `verify-build`, and `pre-commit-sync` defers commit-queue acquisition to `push` (`"queueHeadClaimedAt": "push"`).
3. When `vm-2` ran `codeyam-editor editor push` at `09:24:10Z`, `push` acquired the queue head, rebased `5d51b5b` onto `999b5407` (containing `26b90082`) to create **`9a1011fd`**, ran **only** scoped unit tests (`push-delta`), and pushed **without re-running `verify-build` / `build-site`** on the rebased tree.
4. Combined on `9a1011fd`, the two additive `simbiguity-render` growths (`+2,269..2,284 B` + `+547 B`) exceeded three `site/pkg-budget.txt` limits by **+518 B**, **+181 B**, and **+303 B**. Two hours later on the **exact same VM (`vm-2`)**, the next Rust-touching plan (`d112b554`) ran `build-site` on the combined tree and tripped all three limits.

---

## 1. What Ran Before `9a1011fd` Was Committed

From `.codeyam/journal/entries/2026-12-11T07-05-41Z.json`, `.codeyam/speed-history.jsonl` (plan cycles `67f04121e13f3998` on `vm-1` and `05bb057f34e7f018` on `vm-2`), commit `3f77e0b0` (`.codeyam/state/finalize-debt.json`), and `git show --format=fuller`:

| Time (UTC, 2026-12-11) | Host | Event / Record |
|---|---|---|
| `02:54:09Z` | `vm-2` | Starts `fit-the-pbr-shader-within-16-texture-units` (`plan-cycle` `05bb057f34e7f018`, `fastCommit: true`). |
| `04:43:31Z` | `origin` | `3d79ba89` is tip of `fast-sim-4` (includes `dae38acd`, smooth shadows). |
| `04:43:50Z` | `vm-1` | Starts `finish-the-realism-work...` (`plan-cycle` `67f04121e13f3998`, `fastCommit: true`). |
| `07:05:41Z`–`07:23:24Z` | `vm-2` | Writes journal `2026-12-11T07-05-41Z.json`, runs `pre-commit-sync` (`1,062,994 ms`) against `3d79ba89` — **43 minutes before `26b90082` lands on `origin`**. |
| `07:23:24Z`–`09:21:20Z` | `vm-2` | Runs `finalize` (`7,076,415 ms`). Owed tests (`2bff4d97` + `83bda7dd`) run `07:24:28Z`–`09:17:25Z`; `session-checkpoint --compile-only` runs `verify-build` (including `build-site`) in the remaining ~3m 55s against **`3d79ba89` + `5d51b5b`** and **passes**. |
| `07:54:17Z`–`08:06:22Z` | `vm-1` | Runs `finalize` (`302,531 ms`, passing `build-site` on `3d79ba89` + `26b90082`), commits `26b90082` (`AuthorDate: 08:00:31Z`), and pushes tip `999b5407` (`08:06:22Z`). |
| `09:22:07Z` | `vm-2` | Commits **`5d51b5befba078d53b266432f2f6e1ad992c1591`** (`AuthorDate` of `9a1011fd`). Commit `3f77e0b0` (`AuthorDate: 09:24:03Z`) records `5d51b5b` in `.codeyam/state/finalize-debt.json` (`deferredAt: 2026-12-11T09:22:27Z`). |
| `09:24:10Z`–`10:13:31Z` | `vm-2` | `codeyam-editor editor push` (`2,895,710 ms`) acquires queue head (`push:queue-wait`: `6,241 ms`), rebases `5d51b5b` + `3f77e0b0` onto `999b5407` (`push:sync`: `174 ms`, producing **`9a1011fd`** with `CommitDate: 09:24:10Z`), runs **only** delta unit tests (`push:retest`: `2,782,709 ms`, `push-delta` `54c84190408f229e`), and pushes (`push:git-push`: `1,458 ms`). |
| `11:39:49Z`–`12:47:06Z` | `vm-2` | Same machine and session (`codeyam-editor-80c8-2`, `sessionId: 112bd01d-89f3-4530-94eb-e844740ef1e7`) runs `d112b554`; its `finalize` (`2,022,730 ms`) runs `build-site` on the combined tree and catches all three over-budget binaries. |

Key run records quoted verbatim:

- `.codeyam/state/finalize-debt.json` in `3f77e0b0` proves the pre-rebase commit SHA (`5d51b5b`, later rewritten to `9a1011fd` at `CommitDate: 09:24:10Z`):
  ```json
  {"sha":"5d51b5befba078d53b266432f2f6e1ad992c1591","shortSha":"5d51b5b","subject":"feat: Fit the PBR shader within 16 texture units","deferredAt":"2026-12-11T09:22:27Z"}
  ```
- `.codeyam/speed-history.jsonl` line 1998 (`push-delta` `54c84190408f229e`) shows `push` re-ran only 6 unit-test partitions after rebasing onto `26b90082` — no static checks and not even `simbiguity-waves-wasm` or `simbiguity-plants-wasm`:
  ```json
  {"kind":"push-delta","id":"54c84190408f229e","startedAt":"2026-12-11T09:25:07.725932621+00:00","upstreamProven":true,"partitionsRun":["simbiguity-house-wasm","simbiguity-render-wasm","simbiguity-render","simbiguity-walk-wasm","node","xtask"],"scopeMs":36527,"testMs":2739468,"passed":true,"host":"vm-2","branch":"fast-sim-4","editorSha":"79c7679df20c0e2640e1aa65b70d3e00844ab2d1","fastCommit":true}
  ```
- `.codeyam/speed-history.jsonl` line 1999 (`plan-cycle` `05bb057f34e7f018`) records the push sub-phases: `push:queue-wait` (`6241 ms`), `push:sync` (`174 ms`), `push:owed-run` (`0 ms`), `push:retest` (`2782709 ms`), `push:git-push` (`1458 ms`) — no `verify-build` / static-check phase exists after `push:sync`.

Ruled-out hypotheses:

- **Not missing from config:** `git show 9a1011fd:.codeyam/editor.json` already had `build-site` (`sh scripts/build-site.sh`) in `staticChecks` with `**/*.rs` in both `filePatterns` and `inputs`.
- **Not waived in `finalize`:** `session-checkpoint --compile-only` explicitly runs `Phase 4: verify-build`, which executes `build-site` whenever `**/*.rs` changes.
- **Not stale `site/pkg/` files:** `scripts/build-site.sh` compiles every bridge in `$bridges` (both scalar `-simd128` and SIMD `+simd128`) and copies each freshly built binary into `site/pkg/` before calling `scripts/check-budgets.sh site/pkg-budget.txt site/pkg`.

---

## 2. Build Environment and Exact Byte Measurements

**Toolchain difference is ruled out:**

- `rust-toolchain.toml` has pinned `channel = "1.99.0"` (`targets = ["wasm32-unknown-unknown"]`, `components = ["rustfmt", "clippy", "llvm-tools-preview"]`) since `ace704f0` (2026-11-26), unchanged at `9a1011fd`, `d112b554`, and `HEAD`.
- Both `9a1011fd` and `d112b554` ran on the same VM (`codeyam-editor-80c8-2`, `host: vm-2`, `pid: 14`, `sessionId: 112bd01d-89f3-4530-94eb-e844740ef1e7`).
- Clean detached-worktree builds with separate `CARGO_TARGET_DIR`s on `rustc 1.99.0 (b940084d7 2026-09-28)` reproduce `d112b554`'s reported sizes **to the exact byte**:

| Binary | Limit at `9a1011fd` | `3d79ba89` (base) | `3d79ba89` + `9a1011fd` (`5d51b5b`, `vm-2`) | `999b5407` (`26b90082`, `vm-1`) | `9a1011fd` (after `push` rebase) | Margin vs limit |
|---|---|---|---|---|---|---|
| `simbiguity_waves_wasm.wasm` | 356,000 | 352,476 | 353,023 (`+547`, pass) | 354,768 (`+2,292`, pass) | 355,315 (`+2,839`, pass) | −685 B |
| `simbiguity_waves_wasm.simd.wasm` | 351,000 | 348,694 | 349,241 (`+547`, pass) | 350,971 (`+2,277`, pass) | **351,518** (`+2,824`, **FAIL**) | **+518 B** |
| `simbiguity_plants_wasm.wasm` | 400,500 | 397,850 | 398,397 (`+547`, pass) | 400,134 (`+2,284`, pass) | **400,681** (`+2,831`, **FAIL**) | **+181 B** |
| `simbiguity_plants_wasm.simd.wasm` | 395,500 | 392,987 | 393,534 (`+547`, pass) | 395,256 (`+2,269`, pass) | **395,803** (`+2,816`, **FAIL**) | **+303 B** |

Both `26b90082` alone and `5d51b5b` alone were strictly under every limit; only their post-rebase combination pushed the three files over.

---

## 3. Rules That Let It Through

1. **Fast Commit skips static checks in `.git/hooks/pre-commit`** (lines 74–89 and 201):
   > `Fast Commit mode active — deferring static checks + test gate to session-finalize.`
   > `if [ "$FAST_MODE" = "0" ] && [ -f ".codeyam/editor.json" ] && [ -n "$STAGED_FILES" ] ... codeyam-editor editor verify-build --changed "$STAGED_FILES"`
   Static checks therefore run only once, during `finalize` (`session-checkpoint --compile-only`), *before* `commit` and *before* `push`.

2. **Commit-queue head is acquired at `push`, not `pre-commit-sync`** (`pre-commit-sync` JSON output):
   > `"headAcquired":false,"queueHeadClaimedAt":"push"`
   Sessions do not serialize across `finalize`, so another VM (`vm-1`) can land commits touching the same crate (`crates/simbiguity-render/`) while `vm-2` is in `finalize`.

3. **`codeyam-editor editor push` re-tests unit tests after rebasing, never `staticChecks` / `verify-build`** (`codeyam-editor editor push --help`):
   > `Every push holds the commit-queue head while it re-tests what origin gained since this branch last tested, and a red in that queue-head re-test refuses the push.`
   When `push:sync` pulls and rebases onto new upstream commits (`pulled: true`), it runs only `push:retest` (scoped unit-test partitions) and skips `verify-build`.

4. **`.git/hooks/pre-push` allows deferred commits to feature branches under Fast Commit** (lines 86–89):
   > `Fast mode skips the deferred-finalize gate for pushes that do NOT target the primary branch; the gate stays hard for the primary branch.`

5. **Secondary repo-config gap found in `.codeyam/editor.json`:** `testPartitions` entry `simbiguity-waves-wasm` listed `dependsOn: ["simbiguity-core", "simbiguity-math", "simbiguity-waves"]`, omitting `"simbiguity-render"`, `"simbiguity-sky"`, and `"simbiguity-weather"` even though `crates/simbiguity-waves-wasm/Cargo.toml` depends on all three.

---

## 4. Fix

### For CodeYam (closes the primary TOCTOU hole)

In `codeyam-editor editor push`, whenever `push:sync` integrates new upstream commits (`pulled == true`) while holding the commit-queue head, **re-run `verify-build`** (at minimum for every `staticChecks` entry whose `inputs`/`filePatterns` match files touched by both the local commits and the newly pulled upstream commits, or any check whose input fingerprint no longer matches the rebased tree) before `git push`, and refuse the push if any check fails.

### In This Repository

1. **Fixed `.codeyam/editor.json`:** Added `"simbiguity-render"`, `"simbiguity-sky"`, and `"simbiguity-weather"` to `simbiguity-waves-wasm`'s `dependsOn` so `simbiguity-render` edits reach `simbiguity-waves-wasm` in test scoping, and registered `docs/wasm-budget-gate-9a1011fd.md` in `repo-rules`'s `sourceFilePatterns`.
2. **No `rust-toolchain.toml` change needed:** `rust-toolchain.toml` already pins `channel = "1.99.0"` identically across local, VM, and CI builds.
3. **Regression tests in `repo-rules` (`render_budget_gate`):**
   - `cause_identified_with_evidence` verifies this note names the root cause and quotes the run records and rules.
   - `render_change_over_budget_refused` verifies that `crates/simbiguity-render/` edits trigger the `build-site` static check, that every `*-wasm` bridge depending on `simbiguity-render` is budgeted and lists `simbiguity-render` in its `testPartitions` `dependsOn`, and that pushing any of the three `9a1011fd` WASM binaries over its real `site/pkg-budget.txt` limit is refused by `scripts/check-budgets.sh`.
