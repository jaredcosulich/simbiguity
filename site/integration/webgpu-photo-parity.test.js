// Production integration and acceptance tests for WebGPU Compute Photo Mode.
//
// Exercises the production Rust WASM WGPT scene packer (`simbiguity_render_wasm.wasm`),
// production browser ES modules (`site/js/webgpu-photo*.js`), and production WGSL
// compute shader (`site/js/shaders/pathtrace.wgsl`) in headless Chromium Dawn
// (correctness-only SwiftShader parity; never reported as hardware GPU speed).

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { loadRender } from "../js/engines/render.js";
import {
  cameraMetaFromArray,
  createPhotoRendererSession,
  parseSceneBinHeader,
} from "../js/webgpu-photo.js";
import { runInWebGPUBrowser } from "../../scripts/webgpu-prototype/webgpu-harness.js";
import { compareGpuFrameWithCpu } from "../../scripts/webgpu-prototype/runner.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");
const RENDER_SIMD_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.simd.wasm");
const BUDGET_PATH = path.join(REPO_ROOT, "site/pkg-budget.txt");
const REPORT_PATH = path.join(REPO_ROOT, "docs/webgpu-report.md");
const FLAGSHIP_HTML_PATH = path.join(REPO_ROOT, "site/demos/flagship-room/index.html");

let cachedRenderApiPromise = null;

function getRenderApi() {
  if (!cachedRenderApiPromise) {
    cachedRenderApiPromise = loadRender(fs.readFileSync(RENDER_WASM_PATH));
  }
  return cachedRenderApiPromise;
}

function productionAssetRoutes(extraRoutes = {}) {
  return {
    "/js/webgpu-photo.js": {
      contentType: "application/javascript",
      body: fs.readFileSync(path.join(REPO_ROOT, "site/js/webgpu-photo.js"), "utf8"),
    },
    "/js/webgpu-photo-layout.js": {
      contentType: "application/javascript",
      body: fs.readFileSync(path.join(REPO_ROOT, "site/js/webgpu-photo-layout.js"), "utf8"),
    },
    "/js/webgpu-photo-session.js": {
      contentType: "application/javascript",
      body: fs.readFileSync(path.join(REPO_ROOT, "site/js/webgpu-photo-session.js"), "utf8"),
    },
    "/js/shaders/pathtrace.wgsl": {
      contentType: "text/plain",
      body: fs.readFileSync(path.join(REPO_ROOT, "site/js/shaders/pathtrace.wgsl"), "utf8"),
    },
    ...extraRoutes,
  };
}

async function runProductionWebGpuStill({ sceneBytes, camFloats, width, height, samples, seed = 0 }) {
  const routes = productionAssetRoutes({
    "/scene.bin": { contentType: "application/octet-stream", body: Buffer.from(sceneBytes) },
    "/camera.json": { contentType: "application/json", body: JSON.stringify(Array.from(camFloats)) },
  });

  return runInWebGPUBrowser(
    async (cfg) => {
      const mod = await import("/js/webgpu-photo.js");
      const [sceneRes, camRes] = await Promise.all([fetch("/scene.bin"), fetch("/camera.json")]);
      const sceneBuf = await sceneRes.arrayBuffer();
      const camArr = await camRes.json();
      const meta = mod.cameraMetaFromArray(camArr);

      const exec = await mod.WebGpuPhotoExecutor.create({
        shaderUrl: "/js/shaders/pathtrace.wgsl",
        allowFallback: true,
      });
      try {
        const header = exec.uploadScene(sceneBuf);
        exec.beginFrame({ width: cfg.width, height: cfg.height, meta, seed: cfg.seed });
        const telemetry = await exec.stepPass(cfg.samples);
        const pixels = await exec.readPixels();
        return {
          ok: true,
          header,
          telemetry,
          pixels: Array.from(pixels),
        };
      } finally {
        exec.destroy();
      }
    },
    { width, height, samples, seed },
    { repoRoot: REPO_ROOT, routes, timeoutMs: 300_000 },
  );
}

async function verifyFlagshipPresetFlip(preset) {
  const render = await getRenderApi();
  const width = 64;
  const height = 40;
  const samples = 256;
  const view = new render.Flagship({ preset, mode: "room", seed: 101, baked: true });
  let sceneBytes;
  let camFloats;
  try {
    sceneBytes = view.packTraceScene();
    camFloats = view.traceCamera(width, height);
  } finally {
    view.free();
  }

  const run = await runProductionWebGpuStill({ sceneBytes, camFloats, width, height, samples, seed: 0 });
  assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
  assert.equal(run.value.ok, true, `Production WebGPU executor failed on ${preset}`);
  assert.equal(run.value.telemetry.passesCompleted, samples);
  assert.equal(run.value.pixels.length, width * height * 4);

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), `simbiguity-wgpu-prod-${preset}-`));
  try {
    const rgbaPath = path.join(tmpDir, `${preset}.rgba`);
    fs.writeFileSync(rgbaPath, Buffer.from(run.value.pixels));
    const cmp = compareGpuFrameWithCpu({
      repoRoot: REPO_ROOT,
      demo: "flagship-room",
      preset,
      width,
      height,
      cpuSamples: samples,
      cpuSeed: 0,
      gpuRgbaPath: rgbaPath,
    });
    assert.ok(
      cmp.flipMean <= 0.02,
      `Expected production WebGPU vs CPU FLIP <= 0.02 on ${preset}, got ${cmp.flipMean}`,
    );
    return { cmp, telemetry: run.value.telemetry, header: run.value.header };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

describe("production WebGPU compute Photo Mode acceptance checks", () => {
  // Verifies acceptance value gpu_pack_is_deterministic: WASM packTraceScene returns identical bytes across runs with 16-byte aligned sections.
  it("gpu_pack_is_deterministic", async () => {
    const render = await getRenderApi();
    const view = new render.Flagship({ preset: "noon", mode: "room", seed: 101, baked: true });
    try {
      const a = view.packTraceScene();
      const b = view.packTraceScene();
      const diffBytes = Buffer.compare(Buffer.from(a), Buffer.from(b)) === 0 ? 0 : 1;
      assert.equal(diffBytes, 0, "two packTraceScene runs must be byte-for-byte identical");
      const hdr = parseSceneBinHeader(a);
      assert.equal(hdr.triCount, 56338);
      assert.ok(
        hdr.bvhNodeCount >= 32767 && hdr.bvhNodeCount <= hdr.triCount,
        `unexpected BVH node count: ${hdr.bvhNodeCount}`,
      );
      assert.equal(hdr.totalBytes, a.byteLength);
      for (const off of [
        hdr.bvhOff, hdr.triOff, hdr.matOff, hdr.lightOff,
        hdr.areaOff, hdr.fresnelOff, hdr.essOff, hdr.iesOff, hdr.totalBytes,
      ]) {
        assert.equal(off % 16, 0, `section offset ${off} must be 16-byte aligned`);
      }
      const cam = view.traceCamera(64, 40);
      const meta = cameraMetaFromArray(cam);
      assert.ok(meta.exposureScale > 0 && Number.isFinite(meta.exposureScale));
    } finally {
      view.free();
    }

    const mat = new render.Materials({ distance: 1, lights: 1 });
    try {
      const m1 = mat.packTraceScene();
      const m2 = mat.packTraceScene();
      assert.equal(Buffer.compare(Buffer.from(m1), Buffer.from(m2)), 0);
    } finally {
      mat.free();
    }
  });

  // Verifies acceptance value webgpu_fallback_when_unavailable: missing or software WebGPU adapters cleanly fall back to WASM CPU PhotoRenderer.
  it("webgpu_fallback_when_unavailable", async () => {
    const render = await getRenderApi();
    const view = new render.Flagship({ preset: "noon", mode: "room", seed: 101, baked: true });
    try {
      const swGpu = {
        async requestAdapter() {
          return {
            info: { vendor: "google", architecture: "swiftshader", description: "SwiftShader", isFallbackAdapter: true },
            features: new Set(),
          };
        },
      };
      const s1 = await createPhotoRendererSession({ wasmView: view, width: 16, height: 10, gpu: null });
      assert.equal(s1.backend, "cpu");
      const t1 = await s1.step({ cpuBudgetMs: 20 });
      assert.equal(t1.backend, "cpu");
      assert.ok(t1.passesCompleted > 0);
      const px1 = await s1.readPixels();
      assert.equal(px1.length, 16 * 10 * 4);
      s1.destroy();

      const s2 = await createPhotoRendererSession({ wasmView: view, width: 16, height: 10, gpu: swGpu });
      assert.equal(s2.backend, "cpu");
      assert.match(s2.fallbackReason, /Software fallback/);
      const okFlag = s1.backend === "cpu" && s2.backend === "cpu" ? 1 : 0;
      assert.equal(okFlag, 1);
      s2.destroy();
    } finally {
      view.free();
    }
  });

  // Verifies acceptance value wasm_budget_within_limits: scalar and SIMD render WASM builds remain within site/pkg-budget.txt limits.
  it("wasm_budget_within_limits", () => {
    const budgets = new Map();
    for (const line of fs.readFileSync(BUDGET_PATH, "utf8").split(/\r?\n/)) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#")) continue;
      const [name, limit] = trimmed.split(/\s+/);
      budgets.set(name, Number(limit));
    }
    const scalarLimit = budgets.get("simbiguity_render_wasm.wasm");
    const simdLimit = budgets.get("simbiguity_render_wasm.simd.wasm");
    assert.ok(scalarLimit > 0 && simdLimit > 0, "render WASM budgets must be present");
    const scalarBytes = fs.statSync(RENDER_WASM_PATH).size;
    const simdBytes = fs.statSync(RENDER_SIMD_WASM_PATH).size;
    const within = scalarBytes <= scalarLimit && simdBytes <= simdLimit ? 1 : 0;
    assert.equal(
      within,
      1,
      `render WASM over budget: scalar=${scalarBytes}/${scalarLimit}, simd=${simdBytes}/${simdLimit}`,
    );
  });

  // Verifies acceptance value webgpu_photo_matches_cpu_noon: production WASM + WebGpuPhotoExecutor + pathtrace.wgsl matches CPU PhotoRenderer within FLIP 0.02 on Noon.
  it("webgpu_photo_matches_cpu_noon", async () => {
    const { cmp } = await verifyFlagshipPresetFlip("noon");
    assert.ok(cmp.flipMean <= 0.02, `Expected Noon FLIP <= 0.02, got ${cmp.flipMean}`);
    for (let c = 0; c < 3; c++) {
      const diff = Math.abs(cmp.gpuMeanSrgb[c] - cmp.refMeanSrgb[c]);
      assert.ok(diff < 0.01, `Noon mean sRGB channel ${c} diverged by ${diff}`);
    }
  });

  // Verifies acceptance value webgpu_photo_matches_cpu_lamplight: production WASM + WebGpuPhotoExecutor + pathtrace.wgsl matches CPU PhotoRenderer within FLIP 0.02 on Evening Lamplight.
  it("webgpu_photo_matches_cpu_lamplight", async () => {
    const { cmp } = await verifyFlagshipPresetFlip("lamplight");
    assert.ok(cmp.flipMean <= 0.02, `Expected Lamplight FLIP <= 0.02, got ${cmp.flipMean}`);
    for (let c = 0; c < 3; c++) {
      const diff = Math.abs(cmp.gpuMeanSrgb[c] - cmp.refMeanSrgb[c]);
      assert.ok(diff < 0.015, `Lamplight mean sRGB channel ${c} diverged by ${diff}`);
    }
  });

  // Verifies AnisoGgx and Subsurface random-walk BSDF scenes packed via WASM execute cleanly in pathtrace.wgsl on Dawn.
  it("renders AnisoGgx and Subsurface materials cleanly in production pathtrace WGSL", async () => {
    const render = await getRenderApi();
    // Preset 11 = AnisoGgx brushed metal, Preset 19 = Subsurface milk vs water.
    for (const preset of [11, 19]) {
      const mat = new render.Materials({ distance: 1, lights: 1 });
      let sceneBytes;
      let camFloats;
      try {
        mat.setPhotoScene(preset);
        sceneBytes = mat.packTraceScene();
        camFloats = mat.traceCamera(24, 16);
      } finally {
        mat.free();
      }
      const run = await runProductionWebGpuStill({
        sceneBytes,
        camFloats,
        width: 24,
        height: 16,
        samples: 8,
        seed: 0,
      });
      assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
      assert.equal(run.value.ok, true);
      const nonZero = run.value.pixels.filter((v, i) => i % 4 !== 3 && v > 0).length;
      assert.ok(nonZero > 20, `Preset ${preset} produced an empty/black WGSL image`);
    }
  });

  // Verifies advisory gpu_still_1440p_time_to_flip_002 hardware reporting and flagship Photo Mode UI telemetry hooks.
  it("gpu_still_1440p_time_to_flip_002", () => {
    const report = fs.readFileSync(REPORT_PATH, "utf8");
    assert.match(report, /gpu_still_1440p_time_to_flip_002/);
    assert.match(report, /WebGpuPhotoExecutor/);
    assert.match(report, /timestamp-query/);
    const html = fs.readFileSync(FLAGSHIP_HTML_PATH, "utf8");
    assert.match(html, /id="photo-toggle"/);
    assert.match(html, /id="photo-view"/);
    assert.match(html, /id="r-photo-backend"/);
    assert.match(html, /id="r-photo-spp"/);
    assert.match(html, /id="r-photo-time"/);
  });
});
