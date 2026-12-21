---
title: "perf -- Real-GPU checks on every pull request: health sweep and flagship walk on the macOS runner, with a before/after screenshot gallery"
mode: ui
createdAt: "2026-12-21T21:08:58Z"
prefix: "perf"
order: 15
source: manual
dependsOn: ["perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during"]
---

## Summary

Each pull request gets a real-GPU check. A new CI job on GitHub's free macOS runner (Apple silicon, Metal) opens every demo in Chrome, runs the demo health sweep and the flagship walk scorecard, and attaches a **before/after gallery**: one screenshot per demo from the latest `main` beside one from the PR, with load time and frame time p95 next to each. The job also writes a short table to the run's summary page and, when the token allows, posts it as a sticky PR comment. Each row shows a demo that turned blank or black, a readout that printed `NaN`, or an interaction p95 that doubled. A reviewer sees broken pictures before merge instead of after, and no longer needs the reference Mac for it.

The open question is whether GitHub's macOS runner gives headless Chrome a usable WebGPU adapter. The plan answers that first. If the adapter is missing or software-only, the job still runs, labels every number "software / not comparable", and drops to a WebGL2-only gallery.

## Key Decisions

- **Prove the GPU before building on it (milestone 0).** This is uncertain, so the first change is a probe step. It launches Chrome the way `launchRealGpuBrowser` in `scripts/browser-bench/walk.js` does (`channel: "chrome"`, `--enable-unsafe-webgpu --ignore-gpu-blocklist`, headless). It records:
  - `navigator.gpu.requestAdapter()` and its `info` (vendor, architecture, description, `isFallbackAdapter`);
  - the WebGL2 `UNMASKED_RENDERER_WEBGL`.

  It writes them to `gpu-probe.json` and the step summary. What is known:
  - GitHub's `macos-14`/`macos-15` arm64 runners are VMs on Apple silicon. Metal reaches them through Apple's paravirtualised GPU (typically reported as "Apple Paravirtual device"), with fewer GPU families than bare metal.
  - Chrome may blocklist that device, or headless may hand back a null adapter or a SwiftShader fallback adapter.
  - A web search on 2026-12-21 found no public confirmation either way.

  The probe classifies the result as one of three outcomes:
  - `hardware`: adapter present, not a fallback, `isSoftwareAdapterDescription` false. Run everything.
  - `webgl-only`: no WebGPU adapter, but WebGL2 is on a non-SwiftShader renderer. Sweep the 65 WebGL2 demos. Mark the 13 WebGPU demos "skipped: no adapter" rather than failed.
  - `software`: both paths software. Produce the gallery with `--allow-software-walk` semantics. Every frame time is labelled diagnostic, and nothing is compared.

  The outcome is recorded in the gallery header. The first PR that adds the job states the observed outcome in its description.
- **Frame times are report-only (advisory), never a gate.** A paravirtualised GPU on a shared VM is not the reference Mac (1440×900 @ DPR 2, Apple Metal), so absolute numbers are not comparable to the status page. The only comparison made is runner against runner: the PR run against the latest `main` run on the same runner label. A demo is marked "slower" only when its interaction p95 ratio is ≥ 1.5 *and* the absolute increase is ≥ 4 ms, so runner noise does not flag every PR. Picture failures (blank, black, frozen, `[object Object]`/`NaN`/`undefined` readouts, page errors, never-ready) are flagged at `target` level. They come from the health sweep's own detectors and do not depend on GPU speed.
- **"Before" comes from `main`'s own artifact, not a second build.** `repo-rules/src/ci_workflow_audit.rs` (`find_ci_parallel_layout_issues`) requires `scripts/build-site.sh` to run exactly once across CI. The job therefore:
  - downloads the `site-pkg` artifact from the `site` job (WASM is platform-independent);
  - on pushes to `main`, uploads its `gpu-gallery` artifact (retention 30 days);
  - on PRs, fetches the newest successful `main` `gpu-gallery` with `gh run download --name gpu-gallery` and the default `GITHUB_TOKEN` (`actions: read`).

  If there is none, the gallery is "after only" and says so.
- **Playwright without repo npm deps.** Mirror the `browser` job's pattern: `npm --prefix "$RUNNER_TEMP/playwright-deps" install --no-save playwright` and `NODE_PATH=$RUNNER_TEMP/playwright-deps/node_modules`. `loadPlaywright` in `scripts/browser-bench-runner.js` resolves `playwright` through `NODE_PATH`. Two differences from the Ubuntu job:
  - **No `/usr/lib/node_modules` symlink.** macOS SIP makes `/usr/lib` read-only.
  - **No `playwright install chromium`.** The macOS runner image already ships Google Chrome, which `channel: "chrome"` uses.

  If Chrome is missing, run `playwright install chrome` as a fallback. The step must **not** be named `Ensure Chromium for WebGL2 shader parity`, because `check_job_runners_and_hygiene` forbids that step name outside the `browser` job.
- **Free and bounded runtime.** `macos-latest` is already accepted by `is_free_github_runner`, and the repo is public, so standard macOS minutes are free. They are still the scarcest runner (about 5 concurrent per account versus about 20 Linux).
  - **Sweep estimate.** The 2026-12-21 survey of 78 demos summed 46.7 s of time-to-ready (max 4.0 s, air). The health sweep adds 3 s of interaction plus one capture per demo, so about 78 × ~6 s ≈ 8 min on the reference Mac. Assume up to 2× on a 3-vCPU VM.
  - **Budgets.** The job has `timeout-minutes: 30` and the sweep a 20 min soft budget. It runs with `needs: [site]` in parallel with `browser`/`rust-tests`, so it lengthens wall-clock only if it is the slowest job. The CI target from the completed CI plan is ≤ 15 min, so its runtime is reported as `ci_gpu_gallery_job_minutes`.
  - **Docs-only PRs** skip it via a `paths-ignore`-style guard step (no `site/`, `crates/`, `scripts/` change, so it exits early).
- **Screenshots stay small.** Full-DPR PNGs were 77 MB for 78 demos in the survey. The gallery stores Playwright `page.screenshot({ type: "jpeg", quality: 70, scale: "css" })` at 1440×900 CSS, which is about 12 MB per gallery. A tiny diff thumbnail per demo is computed in plain JS from the before/after pixels.
- **PR comment is optional and safe.** Use only the `pull_request` event, never `pull_request_target`, so fork code never runs with a write token.
  - **Same-repo PRs** (`permissions: pull-requests: write`): post or update one sticky comment with `gh pr comment --edit-last` (fallback: create). It holds the outcome, the counts and the flagged rows table, plus a link to the run's artifacts.
  - **Fork PRs** (read-only token): the comment step is skipped. The same markdown always goes to `$GITHUB_STEP_SUMMARY`.

  Images cannot be inlined from an artifact into a comment, so the comment links to the gallery artifact. The gallery is a self-contained `index.html` with relative `before/`/`after/` JPEGs.
- **Logic stays testable and out of YAML.** All comparison, classification and markdown/HTML generation lives in one pure Node module with unit tests. The workflow only runs commands.
- **Follow-ups (not in this plan):**
  - Publish the `main` gallery to the status page.
  - Gate on picture failures as `required` once the probe has been `hardware` for 20 consecutive `main` runs.
  - Add a Windows/D3D12 leg.

## Implementation

### 1. GPU probe (milestone 0)

**New file**: `scripts/browser-bench/gpu-probe.js`

Exports two functions:

- `probeGpu(browser)`: opens `about:blank`, reads the WebGPU adapter info and the WebGL2 unmasked renderer, and returns `{ webgpu, webgl2 }`.
- `classifyGpuProbe(probe)`: returns `"hardware" | "webgl-only" | "software"`, reusing `isSoftwareAdapterDescription` from `scripts/browser-bench/scorecard.js`.

A CLI entry (`node scripts/browser-bench/gpu-probe.js --out gpu-probe.json`) launches via `launchRealGpuBrowser` and prints the classification.

### 2. Sweep driver for CI

**File**: `scripts/browser-bench-runner.js`

Add `--health-gallery <dir>` and `--gpu-mode <hardware|webgl-only|software>`. The flag calls the demo health runner from the dependency plan (`scripts/browser-bench/demo-health.js`), which:

- saves one CSS-scale JPEG per demo into `<dir>/after/<demo>.jpg`;
- writes `<dir>/after/health.json`;
- skips WebGPU demos in `webgl-only` mode.

It then runs the existing `--walk 10` flagship scorecard into `<dir>/after/flagship-scorecard.json`. `--allow-software-walk` is passed only in `software` mode.

### 3. Before/after comparison and gallery

**New file**: `scripts/browser-bench/pr-gallery.js`

Pure functions:

- `compareHealth(before, after)` returns per-demo rows with status `new-failure | fixed | slower | faster | unchanged | skipped | new-demo`. The slower rule is ratio ≥ 1.5 and Δ ≥ 4 ms.
- `renderGalleryHtml(rows, meta)` builds a self-contained page with escaped text and relative image paths.
- `renderSummaryMarkdown(rows, meta)` builds the outcome line, the counts, the flagged rows first, and a collapsed full table.
- `pixelDiffFraction(rgbaA, rgbaB)` returns the share of pixels whose luminance changed by more than 8/255.

A CLI writes `index.html` and `summary.md` into the gallery dir.

### 4. Unit tests

**New file**: `site/integration/gpu-pr-gallery.test.js`

`node:test` cases over synthetic `health.json` pairs and synthetic RGBA buffers, each with a description comment for a learner. It also covers `classifyGpuProbe` with a recorded Apple Metal adapter, a null adapter, and a SwiftShader fallback. The file is added to the list in `scripts/check-all.sh` that the `site` stage runs, so it executes on Linux without a browser.

### 5. CI job

**File**: `.github/workflows/ci.yml`

Add the `gpu-gallery` job:

- `runs-on: macos-latest`, `needs: [site]`, `timeout-minutes: 30`;
- `permissions: { contents: read, actions: read, pull-requests: write }`.

Its steps run in order:

1. Checkout.
2. Set up Node 22.
3. Download `site-pkg`.
4. "Install Playwright for the real-GPU gallery" (`RUNNER_TEMP` + `NODE_PATH`, no symlink).
5. "Probe the runner GPU" (`gpu-probe.js`).
6. On PRs, "Fetch the main gallery" (`gh run download` of the newest successful `main` run of `ci.yml`, `continue-on-error: true`, into `gallery/before`).
7. "Real-GPU health sweep and flagship walk" (`node scripts/browser-bench-runner.js --health-gallery gallery --gpu-mode "$MODE"`).
8. "Build before/after gallery" (`pr-gallery.js`), then `cat gallery/summary.md >> "$GITHUB_STEP_SUMMARY"`.
9. `actions/upload-artifact@v4` `gpu-gallery` (`if: always()`, retention 30 days on `main`, 7 on PRs).
10. "Comment on the PR", only `if: github.event_name == 'pull_request' && github.event.pull_request.head.repo.full_name == github.repository`.

The job is not added to `package.needs`, because it is advisory.

### 6. Keep the CI rules aware of the new job

**File**: `repo-rules/src/ci_workflow_tests.rs`

Extend `find_ci_parallel_layout_issues_accepts_valid_and_flags_regressions` with a fixture containing the `gpu-gallery` job. It proves that:

- the job is accepted (free runner, no `build-site.sh` re-run, no Chromium-setup step name);
- a variant that calls `sh scripts/build-site.sh` in it is flagged by the run-once rule.

## Reused existing code

- `launchRealGpuBrowser`, `measureFlagshipWalk` and `parseFrameReadoutMs` in `scripts/browser-bench/walk.js`; `runFlagshipWalkBench` in `scripts/browser-bench/walk-runner.js`.
- `isSoftwareAdapterDescription` and `buildFlagshipScorecard` in `scripts/browser-bench/scorecard.js`; `summarizeSamples` in `scripts/browser-bench/stats.js`; `startStaticServer` in `scripts/browser-bench/server.js`; `withChromiumLock` in `scripts/browser-bench/chromium-lock.js`.
- `loadPlaywright` and the CLI parsing in `scripts/browser-bench-runner.js` / `scripts/browser-bench/args.js`.
- The demo health sweep, picture detectors and `[interaction]` declarations from plan `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during`. That plan builds on the picture metrics from `perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner`.
- The `site-pkg` artifact, the `RUNNER_TEMP` Playwright install pattern, and the `concurrency` group already in `.github/workflows/ci.yml`. The existing `timing-ratio-arm64` job is the precedent for a `macos-latest` job; today it only runs `cargo run -p xtask -- timing-survey` (arm64 timing ratios).
- `is_free_github_runner` and `find_ci_parallel_layout_issues` in `repo-rules/src/ci_workflow_audit.rs` (from completed plan `ci-runs-its-checks-as-parallel-jobs-on-free-runners-each-once-with-the-timing-suites-on-a-runner-of-their-own`).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `classify_gpu_probe_apple_metal_is_hardware` | 1 | 0 | required | recorded Apple Metal adapter info → `hardware` |
| `classify_gpu_probe_swiftshader_fallback_is_software` | 1 | 0 | required | `isFallbackAdapter: true` or SwiftShader renderer → `software` |
| `classify_gpu_probe_null_adapter_real_webgl_is_webgl_only` | 1 | 0 | required | null WebGPU adapter + non-software WebGL2 renderer → `webgl-only` |
| `compare_health_flags_new_blank_demo` | 1 | 0 | required | synthetic pair: demo healthy before, blank after → one `new-failure` row |
| `compare_health_ignores_runner_noise` | 0 | 0 | required | p95 16.7 → 19.0 ms (ratio 1.14) is not flagged `slower` |
| `compare_health_flags_doubled_interaction_p95` | 1 | 0 | required | p95 16.7 → 33.4 ms flagged `slower` |
| `pixel_diff_fraction_of_identical_frames` | 0 | 0 | required | identical RGBA buffers |
| `gallery_html_escapes_readout_text` | 0 | 0 | required | unescaped `<` from a readout string in output |
| `gpu_gallery_job_passes_ci_layout_rules` | 0 | 0 | required | `find_ci_parallel_layout_issues` on the real `ci.yml` |
| `gpu_probe_outcome_on_macos_runner` | 1 | 0 | advisory | 1 = `hardware`; recorded from the first real run, unknown until then |
| `gpu_gallery_demos_new_failures` | 0 | 0 | target | per PR, against latest `main` |
| `gpu_gallery_screenshot_mb` | ≤ 15 | — | advisory | 78 CSS-scale JPEGs at q70 (77 MB as DPR-2 PNG) |
| `ci_gpu_gallery_job_minutes` | ≤ 20 | — | advisory | estimate ~8 min sweep on the reference Mac, up to 2× on the VM |

## Scenarios to Demonstrate

- A PR's run summary shows "Runner GPU: Apple Paravirtual device (Metal), hardware" (or the honest fallback label), counts of healthy / new failures / slower / skipped, and a link to the `gpu-gallery` artifact.
- The gallery `index.html` shows the flagship room and all demos side by side, before (main) and after (PR), with load ms, interaction p95 and a diff thumbnail. A demo whose readout was deliberately broken in the PR sorts to the top in red.
- A fork PR gets the summary and artifact but no comment; a same-repo PR gets one sticky comment that updates on each push.
- With no `main` gallery yet, the page reads "after only — no baseline".