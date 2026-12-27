---
title: "CI timing ratios that survive runner noise, and a timeout on every job"
mode: backend
createdAt: "2026-12-26T12:19:13Z"
source: manual
---

## Summary

CI goes red on two timing ratios whose measurement is noisier than their thresholds allow. In both, the true value sits close to the limit, so a slow or busy runner fails a version-bump-only PR. `photo_mode_idle_cost_while_moving` (limit 1.02) fails at 1.0207. `flagship_main_thread_executor_ms_ratio` (limit 0.35, measured 0.252 when it was tightened) fails at 0.399. Separately, no CI job except `gpu-gallery` sets `timeout-minutes`, so a stuck run would hold a runner until GitHub's 6-hour default. This plan has three parts. Each ratio measures the cost it is about directly, from enough paired samples that one preemption cannot move the verdict. Each ratio logs its raw samples, so the next red comes with its distribution. Every job gets a timeout derived from observed durations. The thresholds stay as they are unless the new estimator's measured spread shows they cannot hold (decision rule below).

## Investigation

Evidence gathered 2026-12-26 from GitHub Actions (times UTC):

- **Main run 51870783960, job `site`: the timing ratio caused only one of the two reds.** Attempt 1 (job 160367333571): `ok 1 - photo_mode_idle_cost_while_moving`. The job failed on `not ok 3 - speed_realism_history_fetch_kb_10_releases` and `not ok 3 - speed_realism_section_render_ms`, both with `ENOENT: no such file or directory, open '.../site/status/history/next.jsonl'` (that file no longer exists). Attempt 2 (job 160392894193) repeated those two failures and also printed `not ok 1 - photo_mode_idle_cost_while_moving` / `error: 'photo_mode_idle_cost_while_moving median ratio 1.0207 exceeded 1.02'`. The ENOENT is deterministic: release commit 41290218 snapshotted `site/status/history/next.jsonl` into `v0.6.0.jsonl`, and `site/status/perf-history.test.js:256` still reads `next.jsonl`. **That is a separate bug with its own plan. It is out of scope here.** Fixing the ratio alone will not turn main green.
- **`LLVM ERROR: IO failure on output stream: Broken pipe`** appears in both site attempts, just before `LTO check passed`. It is `scripts/build-site.sh:221`: `"$cmb_objdump" -d "$cmb_file" | grep -q 'memory\.atomic\.'`. `grep -q` exits on the first match and llvm-objdump gets SIGPIPE. It is harmless noise and not timing-related, so it is out of scope (noted for a one-line follow-up).
- **PR #20 run 51840034503, job `browser`, attempt 1** (job 160272794852, 53 min): `not ok 5 - flagship_main_thread_executor_ms_ratio` / `error: 'expected GPU-driven steady executor ms (0.458 ms) <= 0.35x legacy (1.150 ms), ratio=0.399'`. The legacy figure was 1.150 ms. 0.402 ms was not part of this failure.
- **Attempt 2 (job 160292924100) was not hung. It was a runner about 2.3x slower that was still making progress when it was cancelled.** The log advanced through 22:48:22 (`cold_load_unused_preload_warnings`), and cancellation came at 22:48:53. The first `node --test --test-concurrency=1` block alone reported `duration_ms 6038399` (100.6 min). The longest log silences, attempt 1 vs attempt 2, scale together: ReSTIR GI block 558 s vs 1266 s, GPU compute sim parity 299 s vs 734 s, the 51-demo replay 206 s vs 363 s. Attempt 3 passed in 86 min.
- **Observed job durations** (latest attempt of the last 40 `ci.yml` runs, success or failure, minutes): browser 15–111 (it grew from ~18 on 12-21 to 53–111 on 12-25; run 51797258697 *passed* at 111). site 5–19. rust-tests 7–20. budgets 4–8. lint 1–3. timing-ratio-arm64 2–5. gpu-gallery 12–15 (already `timeout-minutes: 30`). package 0–2.
- **How `photo_mode_idle_cost_while_moving` measures** (`site/integration/photo-mode.test.js:142-210`): 9 pairs, each pair being one batch of 10 `runLiveFrame()` calls off and one batch of 10 with `ctrl.stepFrame()` on. Order alternates. It takes the median of on/off batch ratios. The extra work being measured is one `photoStill()` WASM call per frame (`site/js/photo-mode.js:311` `stepFrame`), which is tiny beside a 640x400 `Flagship.frame()`. The test therefore divides two large, noisy wall-clock totals to detect a difference near zero. The ±2% band is about the same size as batch-to-batch jitter. It also runs in `run_site_node_tests` (`scripts/check-all.sh`) under `node --test` at default concurrency, alongside every other non-browser test file, so CPU contention is the expected condition. Only the failing median is printed. No passing run records a value, so no variance history exists.
- **How `flagship_main_thread_executor_ms_ratio` measures** (`scripts/shader-parity/gpu-driven-runner.js:95-123`): 3 trials of `measureBurst` (12 `exec.execute(words)` calls each, queue drained before and after). It takes the median off sample and the median on sample *separately* (`offSamples[1]`, `onSamples[1]`) and divides them in the test (`site/integration/webgpu-renderer-parity.test.js:485`). With n=3 the median is just the middle sample. Off and on are not paired, so a slow moment in one trial lands on one side only. SwiftShader runs GPU work on the same 4 vCPUs as the timed main thread. The original plan's acceptance row was `| flagship_main_thread_executor_ms_ratio | ≤ 0.35 | — | advisory |` (`.codeyam/plans/completed/perf--gpu-driven-static-geometry-render-bundles-recorded-once-and-replayed-with-gpu-frustum-culling-via-indirect-draws.md:122`), yet the test hard-asserts it. Sibling tests in the same file already exempt software adapters from timing limits: `gpu_cull_dispatch_ms` asserts its 0.2 ms limit only `if (!gpuDriven.isSoftware)`, and `webgpu_demo_frame_cost_ratio` SKIPs on SwiftShader.

## Key Decisions

- **Measure the added cost directly instead of differencing two noisy totals (photo mode).** Time each `ctrl.stepFrame()` call on its own inside the interleaved loop, and each `runLiveFrame()` on its own. Use about 90+ per-call samples, and report `1 + median(stepMs) / median(frameMs)`. Medians of per-call samples ignore a preemption spike. A preemption that lands in one of ten frames of a batch can no longer move the ratio by 2%. The limit of 1.02 and the "one photoStill per frame, zero GPU sessions" assertions stay exactly as they are. The quantity is the same one the acceptance row names ("frame-time ratio with the module on vs off"), now estimated without subtraction noise. If `performance.now()` resolution makes a single `stepFrame` read as 0, time a run of K consecutive `stepFrame` calls between frames and divide by K, keeping the cadence of one call per frame.
- **Pair off/on samples and take the median of per-pair ratios, with more trials (executor).** Go from 3 trials to at least 9 alternating pairs. Use more iterations per burst so each burst lasts well over 10 ms (about 48 instead of 12, confirmed against measured burst length at build time). Return the per-pair ratio list and both sample arrays from `verifyFlagshipGpuDrivenInBrowser`. Contention then hits both halves of a pair together.
- **Print the samples on every run, pass or fail.** Use `t.diagnostic(...)` from `node:test` for the ratio list, min/median/max, and the limit. Today nothing records a passing value, so nobody can tell how close to the limit the system runs. This is also what makes the threshold decision below evidence-based.
- **Threshold decision rule: do not loosen without evidence.** At build time, run each rewritten test at least 10 times on this machine, and once in CI, and record the spread in the journal. Keep the current limit if the worst observed value is below it with margin. If the robust executor estimator on SwiftShader still regularly crosses 0.35, apply the advisory Level the original plan assigned. That means the 0.35 assertion applies only on hardware adapters (`!isSoftware`), and on software adapters it is a diagnostic, exactly like `gpu_cull_dispatch_ms`. On software adapters it keeps a coarse sanity bound that still proves GPU-driven replay is cheaper (ratio < 1.0). Photo mode's 1.02 is a `target` row. If the direct estimator still crosses it, that is a real cost to investigate, not a reason to relax the limit.
- **Timeouts per job, from observed maxima.** Each limit is roughly 1.3–2x the worst observed success, rounded: browser 150 (worst pass 111; attempt 2's slow-but-live run proves a lower cap would kill genuine passes), site 35 (19), rust-tests 40 (20), budgets 20 (8), lint 15 (3), timing-ratio-arm64 15 (5), package 15 (2). gpu-gallery keeps 30 (15). A per-step `timeout-minutes` adds nothing beyond the job limit, because each job has one dominant step, so none are added. A `node --test --test-timeout` is not added either: the slow-runner log shows a legitimate 21-minute silence inside one ReSTIR suite, so any per-test cap that never kills a real pass is too loose to matter.
- **The "hang" framing is corrected, not accepted.** The 1h45m attempt was a slow runner that was still progressing. The browser job's growth from ~18 min to up to 111 min in four days is the real exposure. Shrinking that wall time is a separate, larger plan and is not attempted here. The 150-minute cap is the backstop that turns a genuine hang into a fast red.
- **Out of scope (separate plans):** the deterministic `next.jsonl` ENOENT in `site/status/perf-history.test.js` that keeps main red, the `grep -q` SIGPIPE noise in `scripts/build-site.sh`, and browser-job duration reduction.

## Implementation

### 1. Photo mode idle cost: per-call direct measurement

**File**: `site/integration/photo-mode.test.js`

In `photo_mode_idle_cost_while_moving`, replace the paired 10-frame batch timing with per-call timing inside one interleaved loop. Each iteration times `runLiveFrame()` and then `ctrl.stepFrame()` separately, with at least 90 samples of each after the existing 6-frame warmup. Compute `ratio = 1 + median(stepMs) / median(frameMs)`. Keep every existing assertion (`stillCalls === samples`, `sessionCalls === 0`, `status === "live"`, `ratio <= 1.02`). Emit `t.diagnostic` with sample count, both medians, the ratio, and the limit. Update the `//` description comment above the `it()` so it describes the new estimator, as the audit requires.

### 2. Executor ratio: paired trials and returned samples

**File**: `scripts/shader-parity/gpu-driven-runner.js`

In the steady-ms block, raise the trial count to at least 9 alternating pairs and raise `benchIters` so a burst lasts well over 10 ms. Record `pairRatios.push(on / off)` per pair. Return `pairRatios`, `offSamples` and `onSamples` alongside the existing `offSteadyMs` / `onSteadyMs`, and set those two to the medians of the larger sample sets so other consumers keep working.

### 3. Executor ratio test: assert on the median paired ratio, log the distribution

**File**: `site/integration/webgpu-renderer-parity.test.js`

In `flagship_main_thread_executor_ms_ratio`, assert on `median(gpuDriven.pairRatios)` instead of `onSteadyMs / offSteadyMs`, and emit `t.diagnostic` with every pair ratio, min/median/max and the adapter kind. Apply the Key Decisions threshold rule after the measured spread is in hand. Whichever branch is taken, the reason and the measured numbers go in the journal and in the test's `//` description comment.

### 4. Job timeouts

**File**: `.github/workflows/ci.yml`

Add `timeout-minutes` to `lint` (15), `site` (35), `rust-tests` (40), `browser` (150), `budgets` (20), `timing-ratio-arm64` (15) and `package` (15). Leave `gpu-gallery` at 30. Put a one-line YAML comment on `browser` naming the observed 111-minute worst pass, so whoever next adjusts it knows the basis.

## Reused existing code

- `createAutoPhotoMode` / `stepFrame` from `site/js/photo-mode.js` (the call whose cost is measured)
- `verifyFlagshipGpuDrivenInBrowser` from `scripts/shader-parity/gpu-driven-runner.js` (consumed in `site/integration/webgpu-renderer-parity.test.js`)
- The software-adapter precedent in `gpu_cull_dispatch_ms` (`site/integration/webgpu-renderer-parity.test.js`, the `!gpuDriven.isSoftware` guard)
- The existing `timeout-minutes: 30` on `gpu-gallery` in `.github/workflows/ci.yml` as the pattern
- Nothing equivalent exists for per-sample timing diagnostics in these two tests (surveyed both files: only the failing value is printed)

## Reproduction Test

Timing noise on a shared CI runner: no deterministic red-first unit repro is writable. The fix is demonstrated by the per-run diagnostics and by repeated runs staying under the limit (Key Decisions rule).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `photo_mode_idle_cost_while_moving` | ≤ 1.02 | — | target | 1 + median(stepFrame ms) / median(frame ms), ≥ 90 per-call samples; limit unchanged |
| `flagship_main_thread_executor_ms_ratio` | ≤ 0.35 | — | advisory | median of ≥ 9 paired on/off ratios; software-adapter handling per the Key Decisions rule |

## Scenarios to Demonstrate

- A green `site` job whose log shows the photo-mode diagnostic line (samples, medians, ratio, limit)
- A green `browser` job whose log shows all executor pair ratios and the adapter kind
- A deliberately slowed `stepFrame` (local only, not committed) that the direct estimator flags over 1.02, proving the rewrite still catches a real regression
- `ci.yml` with a `timeout-minutes` on every job