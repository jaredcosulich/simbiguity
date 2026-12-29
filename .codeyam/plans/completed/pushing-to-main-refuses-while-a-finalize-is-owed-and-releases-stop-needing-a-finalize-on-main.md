---
title: "Pushing to main refuses while a finalize is owed, and releases stop needing a finalize on main"
mode: backend
createdAt: "2026-12-26T22:38:13Z"
source: manual
---

## Summary

Finalize keeps failing, and finalize debt piles up before it is paid. 4 of the last 9 finalize runs went red. Two ran with 93 and 52 deferred commits. CI's `verify-no-deferred-finalize` job failed on `main` (run 51870598893) and on the fast-sim-9 PR (run 51702677856). These look like one problem, but the evidence shows four separate causes:

- The PR red was **correct**. It reported real debt, and the 93-commit finalize then paid it.
- The `main` red was a **finalize stamp orphaned by a rebase**. The `v0.6.0` release commits were made directly on `main` and finalized there. Pushing them then rebased them under a state commit, so the recorded full-finalize commit stopped being an ancestor of `main`.
- One red was a **finalize started on `main` with no tested-tip record**.
- One red was a **realtime-budget timing failure**.

This plan does three things.

1. It makes pushing to `main` refuse when a finalize is owed, on every checkout. Today that refusal exists only where codeyam's managed pre-push hook happens to be installed.
2. It moves the release snapshot off `main` so a release never needs its own finalize on `main`.
3. It pins the CI merge gate so it cannot quietly drop either check.

The remaining causes are codeyam-editor product behaviour. They are listed under Key Decisions as reports and are not built here.

## Investigation

Evidence gathered 2026-12-26 from `codeyam-editor editor speed-history --kind finalize --last 12`, `.codeyam/speed-history.jsonl`, `.codeyam/state/finalize-debt.json`, and `gh run view … --log-failed` (times UTC):

| When | Host / branch | Result | Deferred | Cause (quoted) |
|---|---|---|---|---|
| 12-26 00:19 | vm-4 / main | red, 13 s | 0 | "Commit queue: finalize found no tested-tip record — this is a recovery, not an error." |
| 12-25 19:40 | vm-4 / release-0.6.0 | red, 8m40s | 0 | `"failedPhase":"phase0_6,phase2,phase5","blockedReason":"session-finalize: strict audit failed"` |
| 12-25 10:48, 08:07, 05:15 | vm-4 / fast-sim-9 | green | 0 | |
| 12-25 04:06 | vm-4 / fast-sim-9 | red, 6m36s | 0 | phase1 "refresh-tests failed: 1 test(s) failed", partition `realtime-budget` |
| 12-25 02:03 | vm-4 / fast-sim-9 | green | 93 | |
| 12-24 19:57 | vm-4 / fast-sim-9 | red, 6m30s | 52 | phase5 "finalize invariants failed" |

`speed-history --by reason` ranks "strict audit failed" as the largest red cause of all time. No committed log keeps the details of the strict-audit failure.

- **Run 51702677856** (PR, head e2764972): `Error: Refusing to push: 41 deferred-finalize commit(s) in origin/main..HEAD.` This was the gate working. The next run, 51707661695, was green after the finalize.
- **Run 51870598893** (push to main, head c13cf87a "chore: update codeyam state"): the deferred check passed. Then `verify-full-finalize` failed with "Refusing to merge: HEAD is not covered by a full branch-wide finalize. The recorded full-finalize commit is no longer an ancestor of HEAD — history was rewritten (rebase/amend)". The sequence was:
  - Release #20 was squash-merged.
  - `chore: stamp performance snapshot for 0.6.0` and `release: snapshot performance history for v0.6.0` were committed on main.
  - A finalize on main stamped `lastFullFinalizeSha` a36ccabf.
  - The state commit c13cf87a reached origin first, and the two release commits were rebased on top as dc4ced4c and 41290218.
  - `git merge-base --is-ancestor a36ccabf origin/main` is false.
  - Main went green on the next push.
- **`main` has no branch protection.** `gh api repos/jaredcosulich/simbiguity/branches/main/protection` returns HTTP 404, so the CI job only reports and never blocks.
- **The pre-push refusal exists, but only where it is installed.** codeyam's managed `pre-push` hook (`.git/hooks/pre-push`, block `codeyam-managed: verify-no-deferred-finalize`) runs `verify-no-deferred-finalize --base <remote> --head <local>` for any push whose target is the primary branch. A plain clone has no hook: this planning clone's `.git/hooks` holds only samples. Its primary-branch path also does not run `verify-full-finalize`. `editor push` refuses owed work to the primary branch on its own, but a raw `git push origin HEAD:main` does not go through it.
- **The release snapshot is committed wherever `cargo xtask release` runs.** `commit_release_prep` in `xtask/src/release.rs` ends in `git(root, &["commit", "-m", &commit_msg])`. `check_tree_ready` checks only that the tree is clean and that the tag is new. Nothing stops it from running on `main`.
- **The CI gate** is `.github/workflows/codeyam-protection.yml`. It runs `verify-no-deferred-finalize --base origin/main --head HEAD` and `verify-full-finalize` on `pull_request` and on `push` to main. No repo test pins that.

## Key Decisions

- **A repo-owned pre-push guard rather than relying on the managed hook alone.** Add a tracked hook script and a one-line installer. The script runs `codeyam-editor editor verify-no-deferred-finalize` and `codeyam-editor editor verify-full-finalize` only when the pushed ref is `refs/heads/main` and the range touches non-planning paths. `codeyam-editor editor plan-only-range <remote> <local>` exits 0 for plan or state-only ranges, so plan and state pushes to main stay free. It is chained from the managed hook, never installed in place of it: the installer appends a call outside the `codeyam-managed` block, or creates the hook when absent. It does not set `core.hooksPath`, because that would disable codeyam's own hooks. The escape hatch is the existing `editor push --allow-deferred --reason`.
- **No debt ceiling, no auto-finalize.** The user decides when to finalize. This plan refuses only at the push to `main`. Feature-branch Fast Commit pushes stay as they are.
- **Release on the release branch.** `cargo xtask release` refuses on the primary branch, with a message naming the flow: run it on `release-<version>` before the PR merges, and tag after the merge. The snapshot then goes through the same finalize as the PR, and `main` never needs a finalize of its own.
- **Pin the merge gate with a repo rule.** A `repo-rules` test asserts that `codeyam-protection.yml` runs both commands on `pull_request` and on `push` to main.
- **Branch protection is left to the user.** Making the job a required check on `main` is a GitHub setting, not a file. It would also block `[skip ci]` plan pushes, which produce no check run, unless the owner bypasses it. The build reports the exact `gh api` call and leaves the decision to the user.
- **Reported to codeyam, not built here:**
  - (a) A state commit was pushed ahead of the commits it describes, and the rebase orphaned `lastFullFinalizeSha`.
  - (b) The "no tested-tip record" preflight refusal counts as a red finalize, though its message calls it a recovery.
  - (c) Strict-audit failure detail is not kept anywhere committed.
  - (d) The managed pre-push hook's primary-branch path lacks `verify-full-finalize`.
- **The realtime-budget red** belongs to the timing-test plan (`timing-ratio-tests-run-serially-in-the-realtime-budget-runner-not-in-the-default-cargo-run`) and the queued `ci-timing-ratios-that-survive-runner-noise-and-a-timeout-on-every-job`. It is not handled here.

## Implementation

### 1. Pre-push guard for main

**New file**: `scripts/git-hooks/pre-push-main-finalize.sh`

POSIX `sh`. It reads git's pre-push stdin lines (`<local ref> <local sha> <remote ref> <remote sha>`) and acts only on `refs/heads/main`. When `plan-only-range` says the range is planning or state only, it exits 0. Otherwise it runs both verify commands and exits non-zero on either failure, printing their recovery lines. When `codeyam-editor` is not on PATH, it fails loudly with an install hint rather than passing.

**New file**: `scripts/install-git-hooks.sh`

An idempotent installer. It appends `sh scripts/git-hooks/pre-push-main-finalize.sh "$@" < /dev/stdin || exit 1` after the managed block in `.git/hooks/pre-push`, or creates the hook with only that line. Mention it in `README.md`'s development section as a one-time setup step (the repo has no `CONTRIBUTING.md`).

### 2. Release refuses on the primary branch

**File**: `xtask/src/release.rs`

In `run`, before `check_tree_ready`, refuse when the current branch is the primary branch. Read the primary branch from `.codeyam/editor.json` `audit.branchBaseRef`, defaulting to `main`. The error text names `release-<version>` and the order: release, then push, then PR, then merge, then tag. Keep `--dry-run` allowed on main.

### 3. Tests

**File**: `xtask/src/release_tests.rs`

Add `release_refuses_on_the_primary_branch` and `release_runs_on_a_release_branch`, using the existing temp-repo `git` fixture helpers.

**File**: `repo-rules/src/ci_workflow_tests.rs`

Add `codeyam_protection_runs_both_finalize_gates`, which parses `.github/workflows/codeyam-protection.yml` with the existing `extract_ci_run_commands`.

Add a shell test for the hook script: a temp repo with a fake `codeyam-editor` on PATH, so that push to main plus a source change runs both verifies; a plan-only range runs neither; and a push to a non-main ref runs neither. Put it wherever this repo's existing shell-script tests live (`repo-rules/src/shell_script.rs` has the parsing helpers).

## Reused existing code

- `commit_release_prep`, `check_tree_ready` and `run` in `xtask/src/release.rs`
- `extract_ci_run_commands` in `repo-rules/src/ci_workflow.rs`
- `codeyam-editor editor verify-no-deferred-finalize`, `verify-full-finalize` and `plan-only-range`, all existing commands
- `.github/workflows/codeyam-protection.yml`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `release_refuses_on_the_primary_branch` | 1 | — | required | non-zero exit, no commit created |
| `codeyam_protection_runs_both_finalize_gates` | 2 | — | required | both verify commands present on PR and on push to main |

## Scenarios to Demonstrate

- A raw `git push origin HEAD:main` carrying an unfinalized source commit is refused, with the recovery line.
- A plan-only push to main goes straight through.
- `cargo xtask release 0.7.0` on main refuses and names the release-branch flow. On `release-0.7.0` it commits as before.