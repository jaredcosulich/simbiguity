// Integration and acceptance tests for live WebGPU ReSTIR GI, ray-traced glossy
// reflections, GPU triangle-traced irradiance probes, and SVGF denoising.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  measureFlagshipDefaultPageWebGpu,
  regionMeanRgb,
  tonemapAgxLinearRgb,
  verifyFourGiScenarios,
  verifyGiFireflyAndWalk,
  verifyWebGpuGiBatch,
} from "../../scripts/realism/restir-gi-verify.js";
import {
  runFourScenariosInBrowser,
  runGiBatchInBrowser,
} from "../js/wgpu-gi-verify-page.js";
import { runFireflyClampAndWalkCheckInBrowser } from "../js/wgpu-gi-verify-walk.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

function requireHardwareTimestampResult(t, res) {
  if (!res.available) {
    t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
    return false;
  }
  if (!requireHardwareAdapter(t, res.adapter?.isFallbackAdapter)) return false;
  if (!res.hasTimestampQuery) {
    t.skip("WebGPU adapter does not expose timestamp-query");
    return false;
  }
  return true;
}

function requireHardwareWebGpuPage(t, res) {
  if (!res.available) {
    t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
    return false;
  }
  if (res.renderer !== "webgpu") {
    t.skip(`Flagship page fell back to ${res.renderer} without WebGPU`);
    return false;
  }
  return requireHardwareAdapter(t, res.isFallbackAdapter);
}

describe("ReSTIR GI region photometric helper", () => {
  // Verifies regionMeanRgb linearizes sRGB pixels, averages over normalized crop bounds, and computes luma and R/B ratio.
  it("computes linear mean RGB, luminance, and red-to-blue ratio over a crop", () => {
    const w = 4;
    const h = 4;
    const rgba = new Uint8Array(w * h * 4);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        const warm = y < 2;
        rgba[i] = warm ? 255 : 0;
        rgba[i + 1] = 0;
        rgba[i + 2] = warm ? 0 : 255;
        rgba[i + 3] = 255;
      }
    }
    const top = regionMeanRgb(rgba, w, h, 0, 0, 1, 0.5);
    assert.equal(top.pixels, 8);
    assert.ok(Math.abs(top.r - 1.0) < 1e-6);
    assert.equal(top.b, 0);
    assert.ok(top.rbRatio > 1000);

    const bottom = regionMeanRgb(rgba, w, h, 0, 0.5, 1, 1);
    assert.equal(bottom.pixels, 8);
    assert.equal(bottom.r, 0);
    assert.ok(Math.abs(bottom.b - 1.0) < 1e-6);
    assert.ok(bottom.rbRatio < 1e-3);
  });

  // Verifies tonemapAgxLinearRgb maps black to zero, preserves monotonic luminance, and outputs opaque sRGB RGBA bytes.
  it("tonemaps exposed linear RGB with the engine AgX filmic curve", () => {
    const rgb = new Float32Array([0, 0, 0, 0.18, 0.18, 0.18, 4.0, 4.0, 4.0]);
    const rgba = tonemapAgxLinearRgb(rgb, 3);
    assert.equal(rgba.length, 12);
    assert.equal(rgba[0], 0);
    assert.equal(rgba[3], 255);
    assert.ok(rgba[4] > 40 && rgba[4] < 200);
    assert.ok(rgba[8] > rgba[4] && rgba[8] <= 255);
    assert.equal(rgba[11], 255);
  });

  // Verifies browser page entry points report navigator.gpu unavailable cleanly when run outside a WebGPU browser context.
  it("reports unavailable cleanly from browser verification entry points without navigator.gpu", async () => {
    const batchRes = await runGiBatchInBrowser({ origin: "http://127.0.0.1:0", jobs: [] });
    assert.equal(batchRes.ok, false);
    assert.match(batchRes.error, /navigator\.gpu/);

    const scenRes = await runFourScenariosInBrowser({ origin: "http://127.0.0.1:0", width: 16, height: 16, giFrames: 1 });
    assert.equal(scenRes.ok, false);
    assert.match(scenRes.error, /navigator\.gpu/);

    const walkRes = await runFireflyClampAndWalkCheckInBrowser({ origin: "http://127.0.0.1:0", width: 16, height: 16 });
    assert.equal(walkRes.ok, false);
    assert.match(walkRes.error, /navigator\.gpu/);
  });
});

describe("WebGPU ReSTIR GI physical scenarios", () => {
  // Verifies all four plan GI scenarios plus compact WGRF BVH refit and timestamp-query telemetry in real headless Chromium Dawn.
  it("verifies ceiling bounce, red sofa bleed, moving lamp refit, and glossy floor reflections", { timeout: 480_000 }, async (t) => {
    const res = await verifyFourGiScenarios({ repoRoot: REPO_ROOT, width: 160, height: 100, giFrames: 10 });
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.equal(res.fullKind, "full");
    assert.equal(res.refitLeftKind, "refit");
    assert.equal(res.refitRightKind, "refit");
    assert.ok(res.refitByteLength < res.fullByteLength, "WGRF refit must be smaller than full WGPT");
    assert.ok(res.refitCount >= 2);
    // 1. Sunlight through window bounces warm light onto ceiling.
    assert.ok(
      res.ceilingRt.luma > res.ceilingDirect.luma * 1.15,
      `RT GI ceiling luma ${res.ceilingRt.luma.toFixed(4)} must exceed direct-only ${res.ceilingDirect.luma.toFixed(4)}`,
    );
    assert.ok(res.ceilingRt.r > res.ceilingRt.b, "sunlit rug ceiling bounce should be warm");
    // 2. Crimson sofa bleeds red colour onto the white plaster wall.
    assert.ok(
      res.wallAboveSofaRt.rbRatio > res.wallAboveSofaDirect.rbRatio * 1.1,
      `red sofa wall bleed R/B ${res.wallAboveSofaRt.rbRatio.toFixed(3)} must exceed direct-only ${res.wallAboveSofaDirect.rbRatio.toFixed(3)}`,
    );
    // 3. Moving pendant lamp shifts bounce lighting across the room within 5 frames.
    assert.ok(
      res.lampShiftFlip.flipMean > 0.03 && res.lampShiftFlip.flipMax > 0.30,
      `moving lamp FLIP delta mean=${res.lampShiftFlip.flipMean.toFixed(4)} max=${res.lampShiftFlip.flipMax.toFixed(4)} must shift visibly within 5 frames`,
    );
    // 4. Glossy walnut floor reflects the lit room.
    assert.ok(
      res.floorRt.luma > res.floorDirect.luma * 1.1 && res.floorReflectionFlip.flipMean > 0.04,
      `glossy floor reflection luma ${res.floorRt.luma.toFixed(4)} vs direct ${res.floorDirect.luma.toFixed(4)}`,
    );
  });
});

describe("WebGPU ReSTIR GI acceptance benchmarks", () => {
  let batch = null;

  before(async () => {
    batch = await verifyWebGpuGiBatch({
      repoRoot: REPO_ROOT,
      jobs: [
        { scene: "foyer", width: 64, height: 40, giFrames: 64, refSamples: 512, flatTextures: false, giScale: 1.0, amortise: false },
        { scene: "house", width: 64, height: 40, giFrames: 64, refSamples: 256, flatTextures: true },
        { scene: "flagship-room", width: 64, height: 40, giFrames: 64, refSamples: 256, flatTextures: true },
        { key: "flagship-room-native", scene: "flagship-room", width: 64, height: 40, giFrames: 64, refSamples: 256, flatTextures: true, giScale: 1.0 },
      ],
      timeoutMs: 1_800_000,
    });
  }, { timeout: 1_860_000 });

  // Verifies acceptance target restir_gi_converges_to_path_tracer: 64 still frames of live WebGPU ReSTIR GI converge within FLIP 0.03 of pathtrace.wgsl.
  it("restir_gi_converges_to_path_tracer", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene.foyer;
    assert.ok(r.pack_trace_scene.triCount > 0 && r.pack_trace_scene.bvhNodeCount > 0, "foyer WGPT BVH must be populated");
    assert.ok(
      r.giPipelines.probe_trace && r.giPipelines.restir_initial && r.giPipelines.restir_temporal &&
      r.giPipelines.restir_spatial && r.giPipelines.denoise_temporal && r.giPipelines.denoise_atrous,
      "all restir_gi.wgsl and denoise.wgsl compute pipelines must be active",
    );
    assert.ok(
      r.frameNVsRef.flipMean < r.frame1VsRef.flipMean * 0.6,
      `64-frame ReSTIR GI FLIP=${r.frameNVsRef.flipMean.toFixed(4)} must converge strongly from frame1=${r.frame1VsRef.flipMean.toFixed(4)}`,
    );
    assert.ok(
      r.frameNVsRef.flipMean <= 0.03,
      `64-frame ReSTIR GI vs pathtrace.wgsl FLIP=${r.frameNVsRef.flipMean.toFixed(4)} exceeded 0.03 (frame1=${r.frame1VsRef.flipMean.toFixed(4)})`,
    );
  });

  // Verifies acceptance target house_flip_vs_reference_webgpu: WebGPU ReSTIR GI house scene scores within FLIP 0.08 of the path tracer reference.
  it("house_flip_vs_reference_webgpu", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene.house;
    assert.ok(r.pack_trace_scene.triCount > 100 && r.pack_trace_scene.bvhNodeCount > 0, "house WGPT BVH must be populated");
    assert.ok(
      r.giPipelines.probe_trace && r.giPipelines.restir_initial && r.giPipelines.restir_temporal &&
      r.giPipelines.restir_spatial && r.giPipelines.denoise_temporal && r.giPipelines.denoise_atrous,
      "all restir_gi.wgsl and denoise.wgsl compute pipelines must be active",
    );
    assert.ok(
      r.frameNVsRef.flipMean <= 0.08,
      `House WebGPU ReSTIR GI FLIP=${r.frameNVsRef.flipMean.toFixed(4)} exceeded 0.08 (liveHDR=${r.liveHdrVsRef.flipMean.toFixed(4)})`,
    );
    assert.ok(
      r.liveHdrVsRef.flipMean <= 0.10,
      `House full live HDR FLIP=${r.liveHdrVsRef.flipMean.toFixed(4)} must stay well below the 0.15 CPU probe floor`,
    );
  });

  // Verifies acceptance target flagship_room_flip_vs_reference_webgpu: WebGPU ReSTIR GI flagship room scores within FLIP 0.05 of the path tracer reference.
  it("flagship_room_flip_vs_reference_webgpu", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene["flagship-room"];
    assert.ok(r.pack_trace_scene.triCount > 1000 && r.pack_trace_scene.bvhNodeCount > 0, "flagship-room WGPT BVH must be populated");
    assert.ok(
      r.giPipelines.probe_trace && r.giPipelines.restir_initial && r.giPipelines.restir_temporal &&
      r.giPipelines.restir_spatial && r.giPipelines.denoise_temporal && r.giPipelines.denoise_atrous,
      "all restir_gi.wgsl and denoise.wgsl compute pipelines must be active",
    );
    assert.ok(
      r.frameNVsRef.flipMean <= 0.05,
      `Flagship room WebGPU ReSTIR GI FLIP=${r.frameNVsRef.flipMean.toFixed(4)} exceeded 0.05 (frame1=${r.frame1VsRef.flipMean.toFixed(4)})`,
    );
  });

  // Verifies acceptance target flagship_still_realism_flip: after standing still at Full quality, flagship-room WebGPU ReSTIR GI converges within FLIP 0.05 and matches scorecard target metadata.
  it("flagship_still_realism_flip", (t) => {
    const scorecard = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/flagship-scorecard.json"), "utf8"),
    );
    assert.equal(scorecard.axes.realism.targetFlip, 0.05);
    assert.equal(scorecard.axes.realism.stillConverged, true);
    assert.equal(scorecard.axes.usability.governorStillRung, "full");
    assert.equal(scorecard.axes.usability.rtGiRestoredWhenStill, true);
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const r = batch.byScene["flagship-room"];
    assert.ok(
      r.frameNVsRef.flipMean <= 0.05,
      `Flagship room still-frame FLIP=${r.frameNVsRef.flipMean.toFixed(4)} exceeded 0.05 target`,
    );
  });

  // Verifies acceptance target flagship_realism_flip_after_gi_scale: default half-res GI and native giScale 1 both stay within FLIP 0.05 of reference.
  it("flagship_realism_flip_after_gi_scale", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    const half = batch.byScene["flagship-room"];
    const native = batch.byScene["flagship-room-native"];
    assert.equal(half.giScale, 0.5);
    assert.ok(half.giW * half.giH <= 230400, "half-res flagship GI target must stay <= 230400 px");
    assert.equal(native.giScale, 1.0);
    assert.equal(native.giW, native.width);
    assert.equal(native.giH, native.height);
    assert.ok(
      half.frameNVsRef.flipMean <= 0.05,
      `Half-res flagship room WebGPU ReSTIR GI FLIP=${half.frameNVsRef.flipMean.toFixed(4)} exceeded 0.05`,
    );
    assert.ok(
      native.frameNVsRef.flipMean <= 0.05,
      `Native #giScale=1 flagship room WebGPU ReSTIR GI FLIP=${native.frameNVsRef.flipMean.toFixed(4)} exceeded 0.05`,
    );
  });

  // Verifies advisory target gi_gpu_ms_flagship_default: real GPU timestamp-query telemetry records all GI stages cleanly.
  it("gi_gpu_ms_flagship_default", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    if (!batch.hasTimestampQuery) {
      t.skip("WebGPU adapter does not expose timestamp-query");
      return;
    }
    const r = batch.byScene["flagship-room"];
    assert.ok(r.giStageMs && r.giStageMs.totalMs > 0, "timestamp-query must report positive GI frame cost");
    assert.ok(r.giStageMs.restirMs > 0 && r.giStageMs.denoiseMs > 0, "ReSTIR and SVGF denoiser stages must report positive ms");
  });

  // Verifies hardware budget for gi_gpu_ms_flagship_default: flagship GI frame cost stays <= 4.0 ms on a hardware WebGPU adapter and skips on software fallback.
  it("gi_gpu_ms_flagship_default_hardware_budget", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!requireHardwareTimestampResult(t, batch)) return;
    const r = batch.byScene["flagship-room"];
    assert.ok(
      r.giStageMs.totalMs <= 4.0,
      `Hardware WebGPU GI frame cost ${r.giStageMs.totalMs.toFixed(2)} ms exceeded 4.0 ms target`,
    );
  });

  // Verifies acceptance target flagship_frame_ms_default_webgpu and advisory flagship_ready_s_default_webgpu on the live Flagship Period Room page.
  let flagshipPagePromise = null;
  const getFlagshipPage = () => {
    if (!flagshipPagePromise) {
      flagshipPagePromise = measureFlagshipDefaultPageWebGpu({ repoRoot: REPO_ROOT });
    }
    return flagshipPagePromise;
  };

  // Verifies acceptance target flagship_frame_ms_default_webgpu: default Flagship page runs WebGPU ReSTIR GI at half-res and reports a positive frame readout.
  it("flagship_frame_ms_default_webgpu", { timeout: 240_000 }, async (t) => {
    const res = await getFlagshipPage();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.deepEqual(res.pageErrors, []);
    if (res.renderer !== "webgpu") {
      t.skip(`Flagship page fell back to ${res.renderer} without WebGPU`);
      return;
    }
    assert.equal(res.giScale, 0.5);
    assert.ok(res.giW * res.giH <= 230400, `expected default half-res GI <= 230400 px, got ${res.giW}x${res.giH}`);
    assert.match(res.indirectLabel, /WebGPU ReSTIR GI/);
    assert.ok(res.frameMs !== null && res.frameMs > 0, `expected numeric frame time readout, got ${res.frameText}`);
  });

  // Verifies hardware budget for flagship_frame_ms_default_webgpu: default Flagship page stays <= 50 ms on a hardware WebGPU adapter and skips on software fallback.
  it("flagship_frame_ms_default_webgpu_hardware_budget", { timeout: 240_000 }, async (t) => {
    const res = await getFlagshipPage();
    if (!requireHardwareWebGpuPage(t, res)) return;
    assert.ok(
      res.frameMs <= 50.0,
      `Flagship WebGPU default frame time ${res.frameMs.toFixed(1)} ms exceeded 50 ms target`,
    );
  });

  // Verifies advisory target flagship_ready_s_default_webgpu: default Flagship page reaches dataset.ready cleanly with positive ready duration.
  it("flagship_ready_s_default_webgpu", { timeout: 240_000 }, async (t) => {
    const res = await getFlagshipPage();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.deepEqual(res.pageErrors, []);
    if (res.renderer !== "webgpu") {
      t.skip(`Flagship page fell back to ${res.renderer} without WebGPU`);
      return;
    }
    assert.ok(res.readySec > 0, `expected positive ready duration, got ${res.readySec}`);
  });

  // Verifies hardware budget for flagship_ready_s_default_webgpu: default Flagship page reaches ready in <= 5 s on a hardware WebGPU adapter and skips on software fallback.
  it("flagship_ready_s_default_webgpu_hardware_budget", { timeout: 240_000 }, async (t) => {
    const res = await getFlagshipPage();
    if (!requireHardwareWebGpuPage(t, res)) return;
    assert.ok(
      res.readySec <= 5.0,
      `Flagship WebGPU default ready time ${res.readySec.toFixed(2)} s exceeded 5 s advisory`,
    );
  });

  // Verifies advisory target gi_frame_cost_webgpu: real GPU timestamp-query telemetry records all GI pipelines and stages cleanly.
  it("gi_frame_cost_webgpu", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!batch.available) {
      t.skip(`Headless WebGPU browser unavailable: ${batch.reason}`);
      return;
    }
    if (!batch.hasTimestampQuery) {
      t.skip("WebGPU adapter does not expose timestamp-query");
      return;
    }
    const r = batch.byScene["flagship-room"];
    assert.ok(r.pack_trace_scene.triCount > 1000 && r.pack_trace_scene.bvhNodeCount > 0, "timed scene BVH must be populated");
    assert.ok(
      r.giPipelines.probe_trace && r.giPipelines.restir_initial && r.giPipelines.restir_temporal &&
      r.giPipelines.restir_spatial && r.giPipelines.denoise_temporal && r.giPipelines.denoise_atrous,
      "all timed restir_gi.wgsl and denoise.wgsl compute pipelines must be active",
    );
    assert.ok(r.giStageMs && r.giStageMs.totalMs > 0, "timestamp-query must report positive GI frame cost");
    assert.ok(r.giStageMs.restirMs > 0 && r.giStageMs.denoiseMs > 0, "ReSTIR and SVGF denoiser stages must report positive ms");
  });

  // Verifies hardware budget for gi_frame_cost_webgpu: GI frame cost stays <= 4.0 ms on a hardware WebGPU adapter and skips on software fallback.
  it("gi_frame_cost_webgpu_hardware_budget", (t) => {
    assert.ok(batch, "WebGPU GI batch setup must complete");
    if (!requireHardwareTimestampResult(t, batch)) return;
    const r = batch.byScene["flagship-room"];
    assert.ok(
      r.giStageMs.totalMs <= 4.0,
      `Hardware WebGPU GI frame cost ${r.giStageMs.totalMs.toFixed(2)} ms exceeded 4.0 ms target`,
    );
  });
});

describe("WebGPU ReSTIR GI walking speed and firefly suppression", () => {
  let walkCheckPromise = null;
  const getWalkCheck = () => {
    if (!walkCheckPromise) {
      walkCheckPromise = verifyGiFireflyAndWalk({ repoRoot: REPO_ROOT, width: 320, height: 200 });
    }
    return walkCheckPromise;
  };

  // Verifies real WGSL restir_spatial firefly clamping in Dawn clamps a 1000x outlier sample to the reservoir bound with zero violations.
  it("gi_firefly_clamp_bounds_outlier_webgpu", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.equal(res.firefly.violations, 0, `expected 0 firefly clamp violations, got ${res.firefly.violations} (maxLuma=${res.firefly.maxLuma})`);
    assert.ok(
      res.firefly.maxLuma <= res.firefly.bound + 0.02,
      `GPU firefly maxLuma ${res.firefly.maxLuma.toFixed(4)} exceeded bound ${res.firefly.bound}`,
    );
  });

  // Verifies acceptance target gi_gpu_ms_flagship_walking_rung: walking-rung per-pass timestamps record cleanly and run faster than full-quality still.
  it("gi_gpu_ms_flagship_walking_rung", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    if (!res.hasTimestampQuery) {
      t.skip("WebGPU adapter does not expose timestamp-query");
      return;
    }
    assert.ok(res.walk.giGpuMs > 0, `expected positive walking GI GPU ms, got ${res.walk.giGpuMs}`);
    assert.ok(res.walk.perPassMs && res.walk.perPassMs["gi-restir-initial"] >= 0, "expected named per-pass GI timings while walking");
    if (res.still.giGpuMs > 0) {
      assert.ok(
        res.walk.giGpuMs < res.still.giGpuMs,
        `expected walking GI (${res.walk.giGpuMs.toFixed(1)} ms) to be faster than full-quality still (${res.still.giGpuMs.toFixed(1)} ms)`,
      );
    }
  });

  // Verifies hardware budget for gi_gpu_ms_flagship_walking_rung: walking-rung GI stays <= 8.0 ms on a hardware WebGPU adapter and skips on software fallback.
  it("gi_gpu_ms_flagship_walking_rung_hardware_budget", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!requireHardwareTimestampResult(t, res)) return;
    assert.ok(
      res.walk.giGpuMs <= 8.0,
      `Hardware walking-rung GI cost ${res.walk.giGpuMs.toFixed(2)} ms exceeded 8.0 ms target`,
    );
  });

  // Verifies advisory target gi_gpu_ms_flagship_full_quality: full-quality still per-pass timestamps record cleanly.
  it("gi_gpu_ms_flagship_full_quality", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    if (!res.hasTimestampQuery) {
      t.skip("WebGPU adapter does not expose timestamp-query");
      return;
    }
    assert.ok(res.still.giGpuMs > 0, `expected positive still GI GPU ms, got ${res.still.giGpuMs}`);
    assert.ok(res.still.perPassMs && res.still.perPassMs["gi-restir-initial"] >= 0, "expected named per-pass GI timings when still");
  });

  // Verifies hardware budget for gi_gpu_ms_flagship_full_quality: full-quality still GI stays <= 25.0 ms on a hardware WebGPU adapter and skips on software fallback.
  it("gi_gpu_ms_flagship_full_quality_hardware_budget", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!requireHardwareTimestampResult(t, res)) return;
    assert.ok(
      res.still.giGpuMs <= 25.0,
      `Hardware full-quality GI cost ${res.still.giGpuMs.toFixed(2)} ms exceeded 25.0 ms advisory`,
    );
  });

  // Verifies acceptance target flagship_walk_speckle_fraction: walking-frame pixel fraction over 4x 5x5 neighborhood median stays at or below 0.001.
  it("flagship_walk_speckle_fraction", { timeout: 240_000 }, async (t) => {
    const res = await getWalkCheck();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.ok(
      res.walk.speckleFraction <= 0.001,
      `Walking-frame speckle fraction ${res.walk.speckleFraction.toFixed(6)} exceeded 0.001 target`,
    );
  });
});
