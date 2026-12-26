---
title: "Shard the browser CI job four ways so serialized suites finish in about 30 minutes"
mode: backend
createdAt: "2026-12-26T22:22:31Z"
source: manual
---

## Summary

The `browser` CI job went from about 18–34 minutes (2026-12-21) to 53–112 minutes (2026-12-25), and it is now the critical path of every PR. Two changes in the fast-sim-9 branch (squash-merged as 66f76f22, PR #19) caused it:

- **Serialization.** 30df9771 added `--test-concurrency=1` to `run_browser` in `scripts/check-all.sh`. The 14 browser suite files used to run about 2.5-way parallel on the runner's 4 vCPUs; now they run one after another.
- **More browser tests.** The total suite time per run roughly doubled. The new work includes three new files, the 51-demo replay, GPU-driven static geometry, texture streaming, and the browser-bench live harness.

The serialization was a deliberate fix: parallel SwiftShader Chromium runs were timing out the timing-sensitive tests. So the cut-back must not undo it on one runner. Instead, it shards the browser job across a 4-way matrix. Each shard stays serial on its own runner, and the shards run in parallel with each other. This brings the job's wall time back to about 30 minutes on the worst observed runner, without reintroducing CPU contention.

## Investigation

All timings are measured from GitHub Actions on 2026-12-26 (`gh run list --workflow CI`, `gh api …/runs/<id>/jobs`, `gh run view --job <id> --log`). Suite seconds are the top-level `duration_ms` values in each job's node TAP output. They are summed per test file by matching each top-level `describe` title to its file.

**Browser job duration per run** (latest attempts, minutes):

| Run | Created (UTC) | Branch / sha | Browser min | Note |
|---|---|---|---|---|
| 50878076525 | 12-21 19:14 | release-0.5.0 e7902f50 | 18.9 | |
| 50883319221 | 12-21 19:42 | main 86701fec | 34.2 | same suites, slow runner |
| 51707661681 | 12-25 02:13 | fast-sim-9 dcea31b4 | 53.3 | new suites, still parallel; failed on 180 s test timeouts |
| 51731496281 | 12-25 05:23 | fast-sim-9 48bae4f0 | 79.9 | first run after 30df9771 (05:14) serialized |
| 51797258697 | 12-25 14:08 | fast-sim-9 4eebea05 | 111.9 | passed (both attempts 111.9) |
| 51813331576 | 12-25 16:18 | main 66f76f22 | 66.3 | passed |
| 51840034503 | 12-25 19:58 | release-0.6.0 49d064d7 | 52.8 / 105.1 (cancelled) / 86.0 | attempts 1–3 |

**All of the growth is in one step**, `Browser parity, benchmark, and WebGPU suites` (`sh scripts/check-all.sh browser`): 17.6 min in 50878076525, then 32.5, 64.8, 109.9 and 84.4 min. Setup steps (checkout, rust-cache, artifact download, Playwright install) stay under 2 minutes in total in every run.

**Serialization is visible directly in the TAP totals.** In job 157047742196 (12-21, 18.9 min) the first `node --test` invocation reported `# duration_ms` 989.6 s while its suites summed to 2,450 s, which is about 2.5x overlap. In job 160137462843 (12-25, 111.9 min) the invocation reported 6,091 s against a suite sum of 6,489 s, which is no overlap.

**Seconds of suite time per test file**:

| File | 12-21 (157047742196) | 12-25 main (160190708495) | 12-25 worst pass (160137462843) |
|---|---|---|---|
| `site/integration/webgpu-restir-gi.test.js` | 694 | 768 | 1,424 |
| `site/integration/webgpu-renderer-parity.test.js` | 84 | 741 | 1,214 (51-demo replay 910, GPU-driven static 241) |
| `site/integration/flagship-scorecard.test.js` | 80 | 609 | 927 (live acceptance 528, texture streaming 304, room walk 93) |
| `site/integration/webgpu-photo-parity.test.js` | 892 | 457 | 831 |
| `site/integration/gpu-sim-parity.test.js` | 98 | 416 | 819 |
| `site/integration/browser-bench.test.js` | 11 | 292 | 399 (live harness 3.5 → 301, input latency 86, new) |
| `site/integration/indirect-performance.test.js` | — (new) | 213 | 372 |
| `site/js/repeat-visit.test.js` | — (new) | 88 | 146 |
| `site/integration/demo-health.test.js` | — (new) | 30 | 21 |
| remaining 6 files | 341 | 206 | 334 |
| **sum** | **2,450** | **3,820** | **6,489** |

The `cargo test` step in `scripts/check-xtask-browser.sh` adds another 52–95 s.

**Why 30df9771 serialized.** Run 51707661681 (dcea31b4, parallel, with the new suites) failed with `not ok 2 - first_scanned_tier_after_first_frame_ms` / `error: 'test timed out after 180000ms'` and `not ok 3 - hi_tier_promotion_max_frame_ms` / same error, and its suites ran slowly (`demo-health live Chromium sweep` 703 s vs 20 s serial). Four headless SwiftShader Chromiums on 4 vCPUs starve each other. The reader-writer lock in `scripts/browser-bench/chromium-lock.js` gives timing benches an `"exclusive"` lock, but parity suites take `"shared"` locks and still overlap. Once the suite count doubled, that overlap was too much. Serializing removed the contention and paid for it in wall time.

**Runner variance is about 1.7x on its own.** The same commit 66f76f22 content ran 66.3 min on `main` and 111.9 min on the PR, and `webgpu-restir-gi` took 768 s on one runner and 1,424 s on the other. Any per-shard cap has to come from the worst pass, not the median.

**The constraints the change must keep** come from `repo-rules/src/ci_workflow_audit.rs` (`check_stage_and_package_jobs`):

- A job with id `browser` must exist.
- One of its run commands must be exactly `sh scripts/check-all.sh browser`.
- It must have the step `Ensure Chromium for WebGL2 shader parity` (`CHROMIUM_SETUP_STEP_NAME`).
- It must set the env keys `SHADOW_PARITY_REQUIRED` and `WEBGPU_PARITY_REQUIRED`.
- `package` must list `browser` in `needs`.

`repo-rules/src/shell_script_tests.rs` (`check_all_stages_and_browser_tests_partition_site_tests`, `extract_browser_tests_list_parses_multiline_inline_and_absent_lists`) checks that `BROWSER_TESTS` plus the site stage partition every `*.test.js`. The YAML reader `parse_ci_workflow` in `repo-rules/src/ci_workflow.rs` is hand-written, and no test today shows that it parses a `strategy: matrix:` block.

## Key Decisions

- **Shard across runners rather than undoing the serialization.** A `strategy.matrix.shard: [1, 2, 3, 4]` on the `browser` job gives each shard its own 4-vCPU runner, and each shard keeps `--test-concurrency=1`. Timing tests get the same uncontended machine 30df9771 gave them, and wall time drops to roughly the largest shard. Reverting to default concurrency is rejected because it is the measured cause of the 180 s timeouts.
- **Four shards, assigned statically by measured cost.** A greedy longest-first packing of the worst-pass column (6,489 s) gives shards of about 1,520–1,650 s, or about 27 minutes plus about 3 minutes of setup on the slowest observed runner. On the median runner (the 3,820 s column) that is about 16 minutes. `webgpu-restir-gi.test.js` alone is 1,424 s and is the floor, so more shards buy almost nothing until that file is split. A proposed assignment, to be re-balanced at build time from the latest log:
  1. restir-gi, worker-offload, webgpu-prototype, demo-health
  2. renderer-parity, indirect-performance, shadow-parity
  3. flagship-scorecard, browser-bench, repeat-visit, p0-shader-parity, clouds-parity, p1-p2-shader-parity
  4. webgpu-photo-parity, gpu-sim-parity, plus the `scripts/check-xtask-browser.sh` cargo run

  `browser-bench.test.js` keeps its "run last, after siblings" placement inside its shard.
- **Select the shard by environment variable so the audited command stays the same.** The step keeps `run: sh scripts/check-all.sh browser` and adds `BROWSER_SHARD: ${{ matrix.shard }}` to its env. `run_browser` filters `BROWSER_TESTS` by a per-file shard number when `BROWSER_SHARD` is set. With it unset (local `sh scripts/check-all.sh browser`, `all`) it runs every file exactly as today. The `ci_workflow_audit` contract needs no relaxation.
- **Every browser test file belongs to exactly one shard, and a repo rule enforces it.** A file added to `BROWSER_TESTS` without a shard, or with two, fails `repo-rules`, so no test can silently drop out of CI.
- **Keep heavy suites on the PR path.** The 51-demo replay (910 s) and the ReSTIR acceptance benchmarks (1,301 s) are the acceptance gates for features that just shipped, and a release PR needs them. Sharding alone restores the 12-21 wall time. Moving or sampling them is a separate decision, to make only if the shard ceiling below is missed.
- **Per-shard timeout.** Set `timeout-minutes: 60` on the matrix job, which is about 2x the worst projected shard. The queued plan `ci-timing-ratios-that-survive-runner-noise-and-a-timeout-on-every-job` proposes `browser: 150` for the unsharded job. Whichever plan lands second sets the final value: this plan replaces 150 with 60 if that plan has landed, and adds 60 if it has not. This is a coordination note, not a `dependsOn`; the two plans ship independently.
- **`fail-fast: false`** on the matrix, so one red shard does not cancel the other three and hide their results.

## Implementation

### 1. Shard-aware `run_browser`

**File**: `scripts/check-all.sh`

Give each `BROWSER_TESTS` entry its shard number (for example `1 site/integration/webgpu-restir-gi.test.js`), or keep a parallel `BROWSER_SHARDS` list, whichever the existing `extract_browser_tests_list` parser in `repo-rules/src/shell_script.rs` can be taught most simply. In `run_browser`:

- When `BROWSER_SHARD` is set, keep only the matching files.
- Run `browser-bench.test.js` and `sh scripts/check-xtask-browser.sh` only in their assigned shard.
- Refuse an out-of-range `BROWSER_SHARD` with a usage error (exit 2).
- When `BROWSER_SHARD` is unset, behave exactly as today.

Print one `check-all.sh: browser shard N/4: <files>` line, so each shard's log says what it ran.

### 2. Matrix the `browser` job

**File**: `.github/workflows/ci.yml`

Add `strategy: { fail-fast: false, matrix: { shard: [1, 2, 3, 4] } }`, `timeout-minutes: 60`, and `BROWSER_SHARD: ${{ matrix.shard }}` in the suite step's env next to `SHADOW_PARITY_REQUIRED` / `WEBGPU_PARITY_REQUIRED`. Leave the job id, `needs: [site]`, the Chromium step name and the run command unchanged. `package` keeps `needs: [..., browser, ...]`, which waits for every shard.

### 3. Teach the CI parser and audit about the matrix

**File**: `repo-rules/src/ci_workflow.rs`

Make `parse_ci_workflow` tolerate a job-level `strategy:` block, and record the matrix shard list on `CiJob` so the audit can see it.

**File**: `repo-rules/src/ci_workflow_tests.rs`

Add a test that parses a `browser` job carrying `strategy.matrix.shard` and still passes `check_stage_and_package_jobs`, plus one that fails when the env var `BROWSER_SHARD` is missing from a matrixed `browser` job.

### 4. Repo rule: every browser test file has exactly one shard, matching the matrix

**File**: `repo-rules/src/shell_script_tests.rs`

Extend the existing browser-partition test so that every `BROWSER_TESTS` file has exactly one shard number, the set of shard numbers equals the `ci.yml` matrix list, and no shard is empty.

### 5. Verify on CI and re-balance

Push, read the four shard durations from `gh api …/runs/<id>/jobs`, and if the gap between the largest and smallest shard is over 10 minutes, move one file and re-run. Record the per-shard minutes in the journal.

## Reused existing code

- `run_browser` and the `BROWSER_TESTS` list in `scripts/check-all.sh`
- `check_stage_and_package_jobs` and `CHROMIUM_SETUP_STEP_NAME` in `repo-rules/src/ci_workflow_audit.rs`
- `parse_ci_workflow` in `repo-rules/src/ci_workflow.rs`
- `extract_browser_tests_list` / `check_all_stages_and_browser_tests_partition_site_tests` in `repo-rules/src/shell_script_tests.rs`
- `withChromiumLock` from `scripts/browser-bench/chromium-lock.js` (unchanged; within a shard it still orders the timing benches)
- Nothing equivalent exists today: no sharding or matrix strategy in `.github/workflows/ci.yml` (surveyed; only `gpu-gallery` sets `timeout-minutes`, and no job uses `strategy:`)

## Reproduction Test

CI wall-time regression on hosted runners: there is no deterministic unit-level repro. The evidence is the per-run table above. The fix is demonstrated by the shard durations on the first CI run after the change and pinned by the repo rules in steps 3–4.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `browser_shard_max_minutes` | ≤ 35 | — | target | longest of the 4 browser shard jobs on the first post-change PR run (was 53–112 unsharded) |
| `browser_shard_balance_minutes` | ≤ 10 | — | advisory | largest minus smallest shard duration |
| `browser_test_files_without_shard` | 0 | 0 | required | repo rule: each `BROWSER_TESTS` file in exactly one shard |

## Scenarios to Demonstrate

- A PR run with four `browser (1..4)` jobs, each log printing its shard line, all green, and the longest at or below 35 minutes
- A deliberately red test in one shard: that shard fails while the other three finish (`fail-fast: false`), and `package` is blocked
- Local `sh scripts/check-all.sh browser` with no `BROWSER_SHARD` runs every file, the same as today
- `BROWSER_SHARD=7 sh scripts/check-all.sh browser` exits 2 with a usage message
- A new browser test file added without a shard number, which turns `repo-rules` red