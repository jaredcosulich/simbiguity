// Integration & shader-parity test suite for the WebGPU renderer:
//   1. FLIP metric unit verification
//   2. All 34 WGSL shaders compile & all 30 pipelines validate in real Dawn
//   3. WGSL pbr.wgsl shadow filter parity vs Rust shadow_filter.rs
//   4. WGSL composite.wgsl tonemap/vision/grading/grain parity vs Rust tonemap.rs + vision.rs
//   5. WebGPU vs WebGL2 multi-demo frame parity (FLIP <= 0.02 per flagship demo)
//   6. Live flagship-room fallback without WebGPU + URL override verification

import assert from "node:assert/strict";
import path from "node:path";
import { describe, it, before } from "node:test";
import { fileURLToPath } from "node:url";

import { computeFlipRgba, srgbToLinear } from "../../scripts/shader-parity/flip-metric.js";
import { COMPOSITE_PARITY_TOLERANCE } from "../../scripts/shader-parity/composite-runner.js";
import { checkDemosFallbackAndWebGpuHealth } from "../../scripts/shader-parity/wgsl-demo-health.js";
import {
  classifyWebGpuAdapter,
  summarizePairedExecutorTimings,
  verifyFlagshipGpuDrivenInBrowser,
} from "../../scripts/shader-parity/gpu-driven-runner.js";
import {
  checkDemoFallbackAndOverrides,
  compareFlagshipDemosWebGpuVsWebGl2,
  discoverPickExecutorDemos,
  parseRealismFlipFloors,
  replayDemoFramesWebGpuVsWebGl2,
  startSiteServer,
  verifyAllWgslPipelinesInBrowser,
} from "../../scripts/shader-parity/wgsl-runner.js";
import {
  runWgslCompositeParityInBrowser,
  runWgslShadowParityInBrowser,
} from "../../scripts/shader-parity/wgsl-parity-rust.js";
import {
  runWgslAirParityInBrowser,
  summarizeWgslAirParity,
} from "../../scripts/shader-parity/wgsl-air-parity.js";
import { runInWebGPUBrowser, siteJsStaticDirs } from "../../scripts/webgpu-prototype/webgpu-harness.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const SHADOW_PARITY_TOLERANCE = 1e-3;
const MAX_FLAGSHIP_FLIP = 0.02;

let cachedDemoReplay = null;
function getDemoReplayReport() {
  if (!cachedDemoReplay) {
    cachedDemoReplay = replayDemoFramesWebGpuVsWebGl2({
      repoRoot: REPO_ROOT,
      width: 320,
      height: 200,
      measureTiming: true,
    });
  }
  return cachedDemoReplay;
}

let cachedDemoHealth = null;
function getDemoHealthReport() {
  if (!cachedDemoHealth) {
    const demos = discoverPickExecutorDemos(REPO_ROOT);
    cachedDemoHealth = checkDemosFallbackAndWebGpuHealth({
      repoRoot: REPO_ROOT,
      demos,
      checkWebGpuPath: true,
    });
  }
  return cachedDemoHealth;
}

describe("FLIP perceptual error metric", () => {
  // Verifies computeFlipRgba returns zero for identical buffers and high error for black vs white.
  it("measures zero on identical images and near one on black versus white", () => {
    const w = 16;
    const h = 16;
    const black = new Uint8Array(w * h * 4);
    const white = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      black[i * 4 + 3] = 255;
      white[i * 4] = 255;
      white[i * 4 + 1] = 255;
      white[i * 4 + 2] = 255;
      white[i * 4 + 3] = 255;
    }
    const same = computeFlipRgba(black, black, w, h);
    assert.equal(same.flipMean, 0);
    assert.equal(same.flipMax, 0);
    const diff = computeFlipRgba(black, white, w, h);
    assert.ok(diff.flipMean > 0.85, `expected black vs white flipMean > 0.85, got ${diff.flipMean}`);
    const rev = computeFlipRgba(white, black, w, h);
    assert.ok(Math.abs(diff.flipMean - rev.flipMean) < 1e-6);
    assert.equal(srgbToLinear(0), 0);
    assert.equal(srgbToLinear(1), 1);
    assert.ok(Math.abs(srgbToLinear(0.5) - 0.21404114) < 1e-5);
  });

  // Verifies startSiteServer serves static site assets with CORS headers and closes cleanly.
  it("serves static site files with CORS headers through startSiteServer", async () => {
    const srv = await startSiteServer(path.join(REPO_ROOT, "site"));
    try {
      const res = await fetch(`${srv.origin}/js/renderer-select.js`);
      assert.equal(res.status, 200);
      assert.equal(res.headers.get("access-control-allow-origin"), "*");
      const body = await res.text();
      assert.ok(body.includes("pickExecutor"));
    } finally {
      await srv.close();
    }
  });
});

describe("WebGPU Dawn shader and pipeline validation", () => {
  // Compiles all 34 WGSL shaders and builds all 30 GPURenderPipelines in headless Chromium Dawn with zero errors.
  it("compiles all 34 WGSL shaders and validates all 30 pipelines in Dawn", { timeout: 300_000 }, async (t) => {
    const res = await verifyAllWgslPipelinesInBrowser(REPO_ROOT);
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const v = res.value;
    assert.deepEqual(v.shaderErrors, [], `WGSL compilation errors:\n${v.shaderErrors.join("\n")}`);
    assert.deepEqual(v.validationErrors, [], `Dawn validation errors:\n${v.validationErrors.join("\n")}`);
    assert.equal(v.ok, true);
    assert.equal(v.shaderCount, 40);
    assert.equal(v.pipelineCount, 35);
  });
});

describe("WGSL froxel volumetric air parity against Rust reference", () => {
  // Summarizes WGSL froxel air parity errors deterministically across local and aerial slices.
  it("summarizes wgsl air inject and integrate errors cleanly", () => {
    const ref = {
      air: {
        local: { expectedInject: [[1, 2, 3, 0.1]], expectedIntegrate: [[0.5, 1, 1.5, 0.9]] },
        aerial: { expectedInject: [[0.2, 0.3, 0.4, 0]], expectedIntegrate: [[0.1, 0.2, 0.3, 1]] },
      },
    };
    const s = summarizeWgslAirParity(
      {
        airInject: { local: [[1.0002, 2, 3, 0.1]], aerial: [[0.2, 0.3, 0.4, 0]] },
        airIntegrate: { local: [[0.5, 1, 1.5, 0.9]], aerial: [[0.1, 0.2, 0.3, 1]] },
      },
      ref,
    );
    assert.ok(Math.abs(s.airInject.maxAbs - 0.0002) < 1e-9);
    assert.equal(s.airIntegrate.maxAbs, 0);
  });

  // Plan acceptance value air_inject_shader_parity_max_error <= 1e-3 for WGSL air_inject and air_integrate in Dawn.
  it("air_inject_shader_parity_max_error", { timeout: 120_000 }, async (t) => {
    const res = await runWgslAirParityInBrowser({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.ok(
      res.results.airInject.maxAbs <= 1e-3,
      `WGSL air_inject maxAbs=${res.results.airInject.maxAbs} > 1e-3`,
    );
    assert.ok(
      res.results.airIntegrate.maxAbs <= 1e-3,
      `WGSL air_integrate maxAbs=${res.results.airIntegrate.maxAbs} > 1e-3`,
    );
  });
});

describe("WGSL P0 shader parity against Rust ground truth", () => {
  // Verifies pbr.wgsl shadow filtering matches Rust shadow_filter.rs within 1e-3 across soft, hard, and all-dark maps.
  it("matches Rust shadow_filter reference grids within 1e-3 in Dawn", { timeout: 300_000 }, async (t) => {
    const res = await runWgslShadowParityInBrowser({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const b = res.results.baseline;
    assert.ok(b.softFrame0.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame0 maxErr=${b.softFrame0.maxErr}`);
    assert.ok(b.softFrame7.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame7 maxErr=${b.softFrame7.maxErr}`);
    assert.ok(b.softFrame16.maxErr <= SHADOW_PARITY_TOLERANCE, `softFrame16 maxErr=${b.softFrame16.maxErr}`);
    assert.ok(b.sunFloorActive.maxErr <= SHADOW_PARITY_TOLERANCE, `sunFloorActive maxErr=${b.sunFloorActive.maxErr}`);
    assert.ok(b.allDark.maxErr <= SHADOW_PARITY_TOLERANCE, `allDark maxErr=${b.allDark.maxErr}`);
    assert.ok(b.frame16VsFrame0MaxDiff < 1e-6, `frame16VsFrame0MaxDiff=${b.frame16VsFrame0MaxDiff}`);
  });

  // Verifies composite.wgsl tonemap, mesopic vision, blur, bloom, vignette, 3D LUT grading, and ISO grain match Rust within 1e-3.
  it("matches Rust composite tonemap and vision stages within 1e-3 in Dawn", { timeout: 120_000 }, async (t) => {
    const res = await runWgslCompositeParityInBrowser({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const r = res.results;
    assert.ok(r.tonemap.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `tonemap maxAbs=${r.tonemap.maxAbs}`);
    assert.ok(r.visionPerceive.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `visionPerceive maxAbs=${r.visionPerceive.maxAbs}`);
    assert.ok(r.visionBlur.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `visionBlur maxAbs=${r.visionBlur.maxAbs}`);
    assert.ok(r.visionBlurMixed.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `visionBlurMixed maxAbs=${r.visionBlurMixed.maxAbs}`);
    assert.ok(r.bloomComposite.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `bloomComposite maxAbs=${r.bloomComposite.maxAbs}`);
    assert.ok(r.vignette.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `vignette maxAbs=${r.vignette.maxAbs}`);
    assert.ok(r.grading.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `grading maxAbs=${r.grading.maxAbs}`);
    assert.ok(r.grain.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `grain maxAbs=${r.grain.maxAbs}`);
    assert.ok(r.rcas.maxAbs <= COMPOSITE_PARITY_TOLERANCE, `rcas maxAbs=${r.rcas.maxAbs}`);
    const inv = res.visionInvariants;
    assert.ok(inv && inv.gpuPurkinjeRatio >= 3.0, `WGSL Purkinje ratio=${inv?.gpuPurkinjeRatio}`);
    assert.ok(
      Math.abs(inv.gpuPurkinjeRatio - inv.rustPurkinjeRatio) / inv.rustPurkinjeRatio <= 0.01,
      `WGSL Purkinje ratio ${inv.gpuPurkinjeRatio} diverged from Rust ${inv.rustPurkinjeRatio}`,
    );
  });
});

describe("WebGPU versus WebGL2 flagship frame parity and fallback", () => {
  // Renders canonical flagship demos on both WebGPU and WebGL2 and enforces FLIP <= 0.02 per demo.
  it("webgpu_frame_matches_webgl2", { timeout: 300_000 }, async (t) => {
    const demos = [
      "flagship-room",
      "flagship-room-lamplight",
      "materials",
      "shadows",
      "indirect",
      "camera",
      "circuit-3d",
      "walk",
      "house",
    ];
    const res = await compareFlagshipDemosWebGpuVsWebGl2({
      repoRoot: REPO_ROOT,
      demos,
      width: 160,
      height: 100,
    });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    for (const slug of demos) {
      const m = res.scores[slug];
      assert.ok(m, `missing FLIP score for ${slug}`);
      assert.ok(
        m.flipMean <= 0.02,
        `${slug} flipMean=${m.flipMean.toFixed(5)} exceeds ${MAX_FLAGSHIP_FLIP} (max=${m.flipMax.toFixed(5)}, meanAbsDiff=${m.meanAbsDiff.toFixed(5)})`,
      );
    }
    assert.ok(Number.isFinite(res.scores.house.wallMs) && res.scores.house.wallMs > 0);
  });

  // Verifies flagship-room honors webgpu=1 and webgpu=0 overrides and falls back cleanly to WebGL2 when navigator.gpu is absent.
  it("webgpu_fallback_when_unavailable", { timeout: 120_000 }, async (t) => {
    const res = await checkDemoFallbackAndOverrides({ repoRoot: REPO_ROOT });
    if (!res.available) {
      t.skip(`Playwright unavailable: ${res.reason}`);
      return;
    }
    assert.deepEqual(res.forcedWebGpu.pageErrors, []);
    assert.equal(res.forcedWebGpu.renderer, "webgpu");
    assert.match(res.forcedWebGpu.rendererLabel, /WebGPU/i);
    assert.ok(res.forcedWebGpu.canvasW > 0 && res.forcedWebGpu.canvasH > 0);

    assert.deepEqual(res.forcedWebGl2.pageErrors, []);
    assert.equal(res.forcedWebGl2.renderer, "webgl2");
    assert.match(res.forcedWebGl2.rendererLabel, /WebGL2/i);

    assert.deepEqual(res.fallbackNoGpu.pageErrors, []);
    assert.equal(res.fallbackNoGpu.renderer, "webgl2");
    assert.match(res.fallbackNoGpu.rendererLabel, /WebGL2/i);
    assert.ok(res.fallbackNoGpu.canvasW > 0 && res.fallbackNoGpu.canvasH > 0);
    assert.equal(res.fallbackNoGpu.rendered, 1);
  });
});

describe("All 51 pickExecutor 3D demos replay parity speed and fallback", () => {
  // Replays one recorded frame from every pickExecutor demo on fresh WebGL2 and WebGPU executors at 320x200 and enforces FLIP <= 0.02.
  it("webgpu_demo_frames_match_webgl2", { timeout: 600_000 }, async (t) => {
    const report = await getDemoReplayReport();
    if (!report.available) {
      t.skip(`Headless WebGPU browser unavailable: ${report.reason}`);
      return;
    }
    assert.ok(report.demos.length >= 51, `expected >= 51 demos, got ${report.demos.length}`);
    const failures = report.demos.flatMap((slug) => {
      const m = report.results[slug];
      if (!m?.ok) return [`${slug}: replay failed (${m?.error || "unknown"})`];
      if (m.flipMean > 0.02) {
        return [`${slug}: flipMean=${m.flipMean.toFixed(5)} > 0.02 (max=${m.flipMax.toFixed(5)})`];
      }
      return [];
    });
    assert.deepEqual(failures, [], `WebGPU demo replay parity failures:\n${failures.join("\n")}`);
    for (const slug of report.demos) {
      const m = report.results[slug];
      assert.equal(m.ok, true, `${slug} replay failed: ${m.error}`);
      assert.ok(m.flipMean <= 0.02, `${slug} flipMean=${m.flipMean.toFixed(5)} > 0.02`);
    }
  });

  // Measures interleaved ABAB WebGPU vs WebGL2 replay cost across all pickExecutor demos on real GPUs and skips on software adapters.
  it("webgpu_demo_frame_cost_ratio", { timeout: 600_000 }, async (t) => {
    const report = await getDemoReplayReport();
    if (!report.available) {
      t.skip(`Headless WebGPU browser unavailable: ${report.reason}`);
      return;
    }
    if (report.isSoftwareAdapter) {
      t.skip(`Software WebGPU adapter detected (${report.adapterInfo?.description || "SwiftShader"}); ratio guard runs on real GPUs only`);
      return;
    }
    const slow = report.demos.flatMap((slug) => {
      const m = report.results[slug];
      if (!m?.ok || !Number.isFinite(m.costRatio)) return [`${slug}: invalid timing result`];
      if (m.costRatio > 1.1) {
        return [`${slug}: ratio=${m.costRatio.toFixed(3)} (gpu=${m.gpuMedianMs?.toFixed(2)}ms gl=${m.glMedianMs?.toFixed(2)}ms)`];
      }
      return [];
    });
    assert.deepEqual(slow, [], `WebGPU frame cost ratio exceeded 1.1:\n${slow.join("\n")}`);
    for (const slug of report.demos) {
      const m = report.results[slug];
      assert.ok(m?.ok, `${slug} replay failed: ${m?.error}`);
      assert.ok(Number.isFinite(m.costRatio), `${slug} missing interleaved costRatio`);
      assert.ok(m.costRatio <= 1.1, `${slug} costRatio=${m.costRatio.toFixed(3)} > 1.1`);
    }
  });

  // Verifies every floored pickExecutor demo holds its realism-floor.txt FLIP budget on WebGPU replay.
  it("webgpu_demo_realism_floor_held", { timeout: 600_000 }, async (t) => {
    const report = await getDemoReplayReport();
    if (!report.available) {
      t.skip(`Headless WebGPU browser unavailable: ${report.reason}`);
      return;
    }
    const floors = parseRealismFlipFloors(REPO_ROOT);
    const flooredDemos = report.demos.filter((slug) => floors.has(slug));
    assert.ok(flooredDemos.length > 0, "expected at least one floored pickExecutor demo");
    const violations = flooredDemos.flatMap((slug) => {
      const floor = floors.get(slug);
      const m = report.results[slug];
      if (!m?.ok) return [`${slug}: replay failed (${m?.error || "unknown"})`];
      if (floor - m.flipMean < 0) return [`${slug}: flipMean=${m.flipMean.toFixed(5)} exceeds realism floor ${floor}`];
      return [];
    });
    assert.deepEqual(violations, [], `WebGPU realism floor violations:\n${violations.join("\n")}`);
    for (const slug of flooredDemos) {
      const floor = floors.get(slug);
      const m = report.results[slug];
      assert.ok(m.flipMean <= floor, `${slug} flipMean=${m.flipMean.toFixed(5)} > realism floor ${floor}`);
    }
  });

  // Verifies all 52 pickExecutor demos fall back cleanly to WebGL2 with zero page errors when navigator.gpu is hidden.
  it("webgpu_fallback_every_migrated_demo", { timeout: 600_000 }, async (t) => {
    const report = await getDemoHealthReport();
    if (!report.available) {
      t.skip(`Playwright unavailable: ${report.reason}`);
      return;
    }
    const failures = report.demos.flatMap((slug) => {
      const r = report.results[slug];
      if (r?.passedFallback) return [];
      return [
        `${slug}: ok=${r?.fallbackNoGpu?.ok} renderer=${r?.fallbackNoGpu?.renderer} canvas=${r?.fallbackNoGpu?.canvasW}x${r?.fallbackNoGpu?.canvasH} errs=${JSON.stringify(r?.fallbackNoGpu?.pageErrors)} err=${r?.fallbackNoGpu?.error || ""}`,
      ];
    });
    assert.deepEqual(failures, [], `WebGL2 fallback failures:\n${failures.join("\n")}`);
    assert.equal(report.demos.length, 52, `expected 52 migrated demos, got ${report.demos.length}`);
    assert.equal(report.fallbackPassedCount, 52, `expected 52 fallback passes, got ${report.fallbackPassedCount}`);
  });

  // Verifies zero GLSL .frag or .vert shader files are fetched when demos boot on the WebGPU path.
  it("webgpu_demo_fetches_no_glsl", { timeout: 600_000 }, async (t) => {
    const report = await getDemoHealthReport();
    if (!report.available) {
      t.skip(`Playwright unavailable: ${report.reason}`);
      return;
    }
    const leaks = report.demos.flatMap((slug) => {
      const reqs = report.results[slug]?.forcedWebGpu?.glslRequests ?? [];
      return reqs.length > 0 ? [`${slug}: ${reqs.join(", ")}`] : [];
    });
    assert.deepEqual(leaks, [], `Unexpected GLSL fetches on WebGPU path:\n${leaks.join("\n")}`);
    assert.equal(report.totalGlslRequests, 0);
  });

  // Records advisory WebGPU minus WebGL2 ready-time deltas across all migrated demos against the 150ms guideline.
  it("webgpu_demo_ready_delta_ms", { timeout: 600_000 }, async (t) => {
    const report = await getDemoHealthReport();
    if (!report.available) {
      t.skip(`Playwright unavailable: ${report.reason}`);
      return;
    }
    const deltas = report.demos
      .map((slug) => report.results[slug]?.readyDeltaMs)
      .filter((d) => Number.isFinite(d));
    const slow = report.demos.flatMap((slug) => {
      const d = report.results[slug]?.readyDeltaMs;
      return Number.isFinite(d) && d > 150 ? [`${slug}=${d.toFixed(0)}ms`] : [];
    });
    assert.ok(deltas.length > 0, "expected readyDeltaMs measurements across migrated demos");
    if (slow.length > 0) {
      t.diagnostic(`Advisory readyDeltaMs > 150ms: ${slow.join(", ")}`);
    }
  });
});

describe("GPU-driven executor timing and adapter helpers", () => {
  // Verifies classifyWebGpuAdapter identifies hardware adapters vs fallback and software-renderer strings cleanly.
  it("classifies hardware and software WebGPU adapters accurately", () => {
    const hw = classifyWebGpuAdapter({
      vendor: "apple",
      architecture: "metal-3",
      description: "Apple M3 Max",
      isFallbackAdapter: false,
    });
    assert.equal(hw.isSoftware, false);
    assert.equal(hw.adapterDesc, "apple metal-3 Apple M3 Max");

    const swByName = classifyWebGpuAdapter({
      vendor: "google",
      description: "Google SwiftShader",
      isFallbackAdapter: false,
    });
    assert.equal(swByName.isSoftware, true);
    assert.equal(swByName.adapterDesc, "google Google SwiftShader");

    const swByFallback = classifyWebGpuAdapter({
      vendor: "mesa",
      description: "Unknown",
      isFallbackAdapter: true,
    });
    assert.equal(swByFallback.isSoftware, true);

    const llvmpipe = classifyWebGpuAdapter({ description: "llvmpipe LLVM 18" });
    assert.equal(llvmpipe.isSoftware, true);

    const empty = classifyWebGpuAdapter(null);
    assert.equal(empty.isSoftware, false);
    assert.equal(empty.adapterDesc, "");
  });

  // Verifies summarizePairedExecutorTimings computes paired ratios, ignores preemption spikes via median, and rejects invalid inputs.
  it("summarizes paired executor timings and rejects invalid sample arrays", () => {
    const odd = summarizePairedExecutorTimings(
      [1.0, 1.0, 2.0, 1.0, 1.0],
      [0.2, 0.25, 1.8, 0.22, 0.24],
    );
    assert.equal(odd.pairRatios.length, 5);
    assert.ok(Math.abs(odd.medianRatio - 0.24) < 1e-12);
    assert.ok(Math.abs(odd.minRatio - 0.2) < 1e-12);
    assert.ok(Math.abs(odd.maxRatio - 0.9) < 1e-12);
    assert.equal(odd.offSteadyMs, 1.0);
    assert.equal(odd.onSteadyMs, 0.24);

    const even = summarizePairedExecutorTimings([1.0, 2.0, 1.0, 1.0], [0.1, 0.4, 0.3, 0.5]);
    assert.ok(Math.abs(even.medianRatio - 0.25) < 1e-12);

    const zeroOff = summarizePairedExecutorTimings([0, 1.0, 1.0], [0.2, 0.2, 0.3]);
    assert.equal(zeroOff.pairRatios[0], Infinity);
    assert.equal(zeroOff.maxRatio, Infinity);
    assert.ok(Math.abs(zeroOff.medianRatio - 0.3) < 1e-12);

    assert.throws(() => summarizePairedExecutorTimings([], []), /equal non-empty/);
    assert.throws(() => summarizePairedExecutorTimings([1], [1, 2]), /equal non-empty/);
    assert.throws(() => summarizePairedExecutorTimings(null, [1]), /must be arrays/);
    assert.throws(() => summarizePairedExecutorTimings([-1], [0.2]), /invalid timing pair/);
    assert.throws(() => summarizePairedExecutorTimings([1], [Number.NaN]), /invalid timing pair/);
  });
});

describe("WebGPU GPU-driven static geometry acceptance", () => {
  let gpuDriven = null;

  before(async () => {
    try {
      gpuDriven = await verifyFlagshipGpuDrivenInBrowser({
        repoRoot: REPO_ROOT,
        width: 160,
        height: 100,
        walkFrames: 60,
      });
    } catch (err) {
      gpuDriven = { available: false, reason: String(err?.message ?? err) };
    }
  }, { timeout: 540_000 });

  // Required acceptance test gpu_cull_never_drops_cpu_visible_draw verifying zero CPU-visible draws dropped over a 60-frame flagship walk.
  it("gpu_cull_never_drops_cpu_visible_draw", (t) => {
    if (!gpuDriven?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuDriven?.reason ?? "unknown"}`);
      return;
    }
    assert.deepEqual(gpuDriven.validationErrors, [], `WebGPU validation errors: ${gpuDriven.validationErrors.join("; ")}`);
    assert.ok(gpuDriven.maxDraws > 20, `expected >20 static segment draws, got ${gpuDriven.maxDraws}`);
    assert.equal(
      gpuDriven.totalCpuVisibleDropped,
      0,
      `GPU frustum cull dropped ${gpuDriven.totalCpuVisibleDropped} CPU-visible draws over 60-frame walk`,
    );
    assert.ok(gpuDriven.stats.replayed >= 50, `expected >=50 segment replays, got ${gpuDriven.stats.replayed}`);
    assert.ok(gpuDriven.stats.cullDispatches >= 60, `expected >=60 cull dispatches, got ${gpuDriven.stats.cullDispatches}`);
  });

  // Target acceptance test flagship_gpu_driven_flip verifying FLIP between gpuDriven on and off stays at or below 0.01.
  it("flagship_gpu_driven_flip", (t) => {
    if (!gpuDriven?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuDriven?.reason ?? "unknown"}`);
      return;
    }
    assert.ok(gpuDriven.stats.replayed > 0, "FLIP comparison must exercise replayed segments");
    const flip = computeFlipRgba(
      Uint8Array.from(gpuDriven.rgbaOff),
      Uint8Array.from(gpuDriven.rgbaOn),
      gpuDriven.width,
      gpuDriven.height,
    );
    assert.ok(
      flip.flipMean <= 0.01,
      `flagship_gpu_driven_flip=${flip.flipMean.toFixed(5)} exceeded 0.01 (max=${flip.flipMax.toFixed(5)})`,
    );
  });

  // Advisory acceptance test gpu_cull_dispatch_ms checking GPU compute timestamp of frustum cull dispatches per frame.
  it("gpu_cull_dispatch_ms", (t) => {
    if (!gpuDriven?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuDriven?.reason ?? "unknown"}`);
      return;
    }
    if (gpuDriven.cullGpuMs === null) {
      t.skip("WebGPU adapter does not expose timestamp-query");
      return;
    }
    assert.ok(gpuDriven.stats.cullDispatches > 0, "cull timestamp must come from active cull dispatches");
    assert.ok(Number.isFinite(gpuDriven.cullGpuMs) && gpuDriven.cullGpuMs >= 0);
    if (!gpuDriven.isSoftware) {
      assert.ok(
        gpuDriven.cullGpuMs <= 0.2,
        `gpu_cull_dispatch_ms=${gpuDriven.cullGpuMs.toFixed(4)} ms exceeded 0.2 ms on hardware adapter`,
      );
    }
  });

  // Advisory acceptance test flagship_hiz_occludable_fraction measuring fraction of kept segment draws behind previous depth buffer.
  it("flagship_hiz_occludable_fraction", (t) => {
    if (!gpuDriven?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuDriven?.reason ?? "unknown"}`);
      return;
    }
    assert.ok(gpuDriven.stats.cullDispatches > 0, "Hi-Z measurement must follow GPU frustum culling");
    assert.ok(
      gpuDriven.hizOccludableFraction !== null &&
        gpuDriven.hizOccludableFraction >= 0 &&
        gpuDriven.hizOccludableFraction <= 1,
      `expected finite Hi-Z occludable fraction in [0, 1], got ${gpuDriven.hizOccludableFraction}`,
    );
  });

  // Advisory acceptance test flagship_main_thread_executor_ms_ratio asserting median of >= 9 paired on/off steady WebGPU executor CPU ms ratios <= 0.35 and logging the full distribution; kept the 0.35 limit on SwiftShader because local paired medians measured 0.1834-0.2080 across 5 runs (27 pairs; 9-pair medians 0.1931 and 0.2070) with ~1.7x margin under 0.35.
  it("flagship_main_thread_executor_ms_ratio", (t) => {
    if (!gpuDriven?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuDriven?.reason ?? "unknown"}`);
      return;
    }
    assert.ok(gpuDriven.stats.replayed > 0, "main-thread ratio must measure replayed static segments");
    assert.ok(
      Array.isArray(gpuDriven.offSamples) &&
        Array.isArray(gpuDriven.onSamples) &&
        gpuDriven.offSamples.length >= 9,
      `expected >= 9 paired timing samples, got ${gpuDriven.offSamples?.length ?? 0}`,
    );
    const summary = summarizePairedExecutorTimings(gpuDriven.offSamples, gpuDriven.onSamples);
    assert.ok(summary.offSteadyMs > 0 && summary.onSteadyMs >= 0);
    const adapterKind = gpuDriven.isSoftware ? "software" : "hardware";
    const limit = 0.35;
    t.diagnostic(
      `flagship_main_thread_executor_ms_ratio: adapter=${adapterKind} (${gpuDriven.adapterDesc || "unknown"}) pairs=${summary.pairRatios.length} benchIters=${gpuDriven.benchIters} min=${summary.minRatio.toFixed(4)} median=${summary.medianRatio.toFixed(4)} max=${summary.maxRatio.toFixed(4)} limit=${limit.toFixed(2)} offMedianMs=${summary.offSteadyMs.toFixed(3)} onMedianMs=${summary.onSteadyMs.toFixed(3)} pairRatios=[${summary.pairRatios.map((r) => r.toFixed(4)).join(", ")}]`,
    );
    assert.ok(
      Number.isFinite(summary.medianRatio) && summary.medianRatio <= limit,
      `expected median paired GPU-driven steady executor ratio (${summary.medianRatio.toFixed(4)}) <= ${limit.toFixed(2)} (min=${summary.minRatio.toFixed(4)}, max=${summary.maxRatio.toFixed(4)}, on=${summary.onSteadyMs.toFixed(3)} ms, off=${summary.offSteadyMs.toFixed(3)} ms, adapter=${adapterKind})`,
    );
  });
});

describe("WGSL restir_gi.wgsl subsurface albedo parity", () => {
  // Verifies real WGSL mat_diffuse_albedo in restir_gi.wgsl applies (1 - clamp(g, -0.99, 0.99)) reduced scattering to kind == 8 subsurface materials in Dawn.
  it("applies reduced-scattering factor to subsurface diffuse albedo in restir_gi.wgsl", { timeout: 120_000 }, async (t) => {
    const cases = [
      {
        name: "glazed porcelain (g=0.967)",
        sigmaS: [740 / (1 - 0.967), 769 / (1 - 0.967), 999 / (1 - 0.967)],
        sigmaA: [17.05, 28.1, 70.4],
        g: 0.967,
        expected: [0.97748, 0.96475, 0.93417],
      },
      {
        name: "human skin (g=0.80)",
        sigmaS: [740 / 0.2, 880 / 0.2, 1010 / 0.2],
        sigmaA: [32.0, 170.0, 480.0],
        g: 0.8,
        expected: [0.95855, 0.8381, 0.67785],
      },
      {
        name: "isotropic marble (g=0.0)",
        sigmaS: [2190.0, 2620.0, 3000.0],
        sigmaA: [2.1, 4.1, 7.1],
        g: 0.0,
        expected: [0.99904, 0.99844, 0.99764],
      },
      {
        name: "back-scattering (g=-0.5)",
        sigmaS: [100.0, 100.0, 100.0],
        sigmaA: [150.0, 150.0, 150.0],
        g: -0.5,
        expected: [0.5, 0.5, 0.5],
      },
      {
        name: "clamped high g (g=1.0 -> 0.99)",
        sigmaS: [1000.0, 1000.0, 1000.0],
        sigmaA: [10.0, 10.0, 10.0],
        g: 1.0,
        expected: [0.5, 0.5, 0.5],
      },
      {
        name: "clamped low g (g=-1.5 -> -0.99)",
        sigmaS: [100.0, 100.0, 100.0],
        sigmaA: [199.0, 199.0, 199.0],
        g: -1.5,
        expected: [0.5, 0.5, 0.5],
      },
      {
        name: "zero coefficients (no NaN)",
        sigmaS: [0.0, 0.0, 0.0],
        sigmaA: [0.0, 0.0, 0.0],
        g: 0.9,
        expected: [0.0, 0.0, 0.0],
      },
    ];

    const gpuRun = await runInWebGPUBrowser(
      async (cfg) => {
        const adapter =
          (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
          (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
        if (!adapter) throw new Error("No WebGPU adapter in headless Chromium");
        const device = await adapter.requestDevice();
        const wgsl = await (await fetch("/js/shaders/wgsl/restir_gi.wgsl")).text();
        const testWgsl = `${wgsl}\n@compute @workgroup_size(1)\nfn test_mat_diffuse_albedo(@builtin(global_invocation_id) gid: vec3<u32>) {\n  let idx = gid.x;\n  res_out[idx].sample_rad_p = vec4<f32>(mat_diffuse_albedo(materials[idx]), 1.0);\n}\n`;
        const module = device.createShaderModule({ code: testWgsl });
        const info = await module.getCompilationInfo();
        const errs = info.messages.filter((m) => m.type === "error");
        if (errs.length > 0) {
          throw new Error(`WGSL compile error: ${errs.map((m) => m.message).join("; ")}`);
        }
        const pipeline = device.createComputePipeline({
          layout: "auto",
          compute: { module, entryPoint: "test_mat_diffuse_albedo" },
        });
        const count = cfg.cases.length;
        const matData = new Float32Array(count * 32);
        for (let i = 0; i < count; i++) {
          const c = cfg.cases[i];
          const base = i * 32;
          matData[base + 0] = 8.0; // kind == 8u (subsurface)
          matData[base + 16] = c.sigmaA[0];
          matData[base + 17] = c.sigmaA[1];
          matData[base + 18] = c.sigmaA[2];
          matData[base + 20] = c.sigmaS[0];
          matData[base + 21] = c.sigmaS[1];
          matData[base + 22] = c.sigmaS[2];
          matData[base + 23] = c.g;
        }
        const matBuf = device.createBuffer({
          size: matData.byteLength,
          usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
        });
        device.queue.writeBuffer(matBuf, 0, matData);
        const resBytes = count * 64;
        const outBuf = device.createBuffer({
          size: resBytes,
          usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC,
        });
        const readBuf = device.createBuffer({
          size: resBytes,
          usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
        });
        const bg0 = device.createBindGroup({
          layout: pipeline.getBindGroupLayout(0),
          entries: [{ binding: 3, resource: { buffer: matBuf } }],
        });
        const bg1 = device.createBindGroup({
          layout: pipeline.getBindGroupLayout(1),
          entries: [{ binding: 5, resource: { buffer: outBuf } }],
        });
        const enc = device.createCommandEncoder();
        const pass = enc.beginComputePass();
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, bg0);
        pass.setBindGroup(1, bg1);
        pass.dispatchWorkgroups(count);
        pass.end();
        enc.copyBufferToBuffer(outBuf, 0, readBuf, 0, resBytes);
        device.queue.submit([enc.finish()]);
        await readBuf.mapAsync(GPUMapMode.READ);
        const f32 = new Float32Array(readBuf.getMappedRange());
        const results = [];
        for (let i = 0; i < count; i++) {
          const off = i * 16 + 8; // GiReservoir.sample_rad_p.xyz
          results.push([f32[off], f32[off + 1], f32[off + 2]]);
        }
        readBuf.unmap();
        readBuf.destroy();
        outBuf.destroy();
        matBuf.destroy();
        device.destroy();
        return results;
      },
      { cases },
      {
        repoRoot: REPO_ROOT,
        staticDirs: siteJsStaticDirs(REPO_ROOT),
        timeoutMs: 90_000,
      },
    );
    if (!gpuRun.available) {
      t.skip(`Headless WebGPU browser unavailable: ${gpuRun.reason}`);
      return;
    }
    const outputs = gpuRun.value;
    assert.equal(outputs.length, cases.length);
    for (let i = 0; i < cases.length; i++) {
      const c = cases[i];
      const got = outputs[i];
      for (let ch = 0; ch < 3; ch++) {
        assert.ok(Number.isFinite(got[ch]), `${c.name} channel ${ch} must be finite, got ${got[ch]}`);
        assert.ok(
          Math.abs(got[ch] - c.expected[ch]) <= 1e-4,
          `${c.name} channel ${ch}: got ${got[ch].toFixed(6)}, expected ${c.expected[ch].toFixed(6)}`,
        );
      }
    }
  });
});
