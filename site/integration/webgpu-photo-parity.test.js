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
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { runInWebGPUBrowser, siteJsStaticDirs } from "../../scripts/webgpu-prototype/webgpu-harness.js";
import { compareGpuFrameWithCpu } from "../../scripts/webgpu-prototype/runner.js";
import { loadBudgetEntries } from "../../scripts/wasm-size/budget.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");
const HEAVY_PATHTRACE_LOCK_DIR = path.join(os.tmpdir(), "simbiguity-heavy-pathtrace-lock");
const RENDER_SIMD_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.simd.wasm");
const BUDGET_PATH = path.join(REPO_ROOT, "site/pkg-budget");
const REPORT_PATH = path.join(REPO_ROOT, "docs/webgpu-report.md");
const FLAGSHIP_HTML_PATH = path.join(REPO_ROOT, "site/demos/flagship-room/index.html");

let cachedRenderApiPromise = null;

function getRenderApi() {
  if (!cachedRenderApiPromise) {
    cachedRenderApiPromise = loadRender(fs.readFileSync(RENDER_WASM_PATH));
  }
  return cachedRenderApiPromise;
}

async function runProductionWebGpuStill({ sceneBytes, camFloats, width, height, samples, seed = 0 }) {
  const routes = {
    "/scene.bin": { contentType: "application/octet-stream", body: Buffer.from(sceneBytes) },
    "/camera.json": { contentType: "application/json", body: JSON.stringify(Array.from(camFloats)) },
  };

  const runStill = () =>
    runInWebGPUBrowser(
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
      { repoRoot: REPO_ROOT, routes, staticDirs: siteJsStaticDirs(REPO_ROOT), timeoutMs: 900_000 },
    );
  return os.cpus().length <= 8
    ? withChromiumLock("exclusive", runStill, { lockDir: HEAVY_PATHTRACE_LOCK_DIR })
    : runStill();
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
      spectral: "hero",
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
      assert.ok(hdr.triCount > 62530, `expected flagship triCount > 62530, got ${hdr.triCount}`);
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

  // Verifies acceptance value wasm_budget_within_limits: scalar and SIMD render WASM builds remain within site/pkg-budget/ limits.
  it("wasm_budget_within_limits", () => {
    const budgets = new Map(
      loadBudgetEntries(BUDGET_PATH).map(({ file, budgetBytes }) => [file, budgetBytes]),
    );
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

  // Verifies pathtrace.wgsl enforces Material.v7.y alpha_cutoff against Triangle.flags barycentric alpha masks in Dawn WebGPU.
  it("enforces alpha-tested foliage cutoff in production pathtrace WGSL", async () => {
    // Build a 1-triangle WGPT v2 buffer covering the screen at z = 0:
    // p0 = (-2, -2, 0), p1 = (2, -2, 0) [u axis -> +x], p2 = (-2, 4, 0) [v axis -> +y].
    // Left half (iu <= 1) has quantized alpha 7 (1.0 >= 0.45 -> green foliage),
    // right half (iu >= 2) has quantized alpha 0 (0.0 < 0.45 -> passes through to bright red sky).
    const bvhOff = 96;
    const triOff = bvhOff + 32;
    const matOff = triOff + 112;
    const lightOff = matOff + 128;
    const areaOff = lightOff + 80;
    const fresnelOff = areaOff + 64;
    const essOff = fresnelOff + 16;
    const iesOff = essOff + 1024 * 4;
    const spectralOff = iesOff + 16;
    const totalBytes = spectralOff + 16;
    const buf = new ArrayBuffer(totalBytes);
    const u32 = new Uint32Array(buf);
    const f32 = new Float32Array(buf);

    // Header (24 words).
    u32.set([
      0x57475054, 2, 1, 1, 1, 0, 0, 0, 1024, 0,
      bvhOff, triOff, matOff, lightOff, areaOff, fresnelOff, essOff, iesOff, totalBytes,
      spectralOff, 0, 0, 0, 0,
    ], 0);

    // Single leaf BVH node enclosing [-2,-2,-0.1]..[6,6,0.1], start=0, count=1.
    const bi = bvhOff / 4;
    f32[bi] = -2; f32[bi + 1] = -2; f32[bi + 2] = -0.1; u32[bi + 3] = 0;
    f32[bi + 4] = 6; f32[bi + 5] = 6; f32[bi + 6] = 0.1; u32[bi + 7] = 0x80000001;

    // Pack barycentric alpha grid: opaque (7) for iu == 0, transparent (0) for iu >= 1.
    let flags = 1 | 2; // casts_shadow | has_alpha_mask
    for (let iu = 0; iu < 4; iu++) {
      for (let iv = 0; iv < 4 - iu; iv++) {
        const cell = (iu * (9 - iu)) / 2 + iv;
        const q = iu === 0 ? 7 : 0;
        flags |= (q << (2 + cell * 3)) >>> 0;
      }
    }
    const ti = triOff / 4;
    f32[ti] = -2; f32[ti + 1] = -2; f32[ti + 2] = 0; u32[ti + 3] = 0; // p0, mat=0
    f32[ti + 4] = 8; f32[ti + 5] = 0; f32[ti + 6] = 0; u32[ti + 7] = flags >>> 0; // e1, flags
    f32[ti + 8] = 0; f32[ti + 9] = 8; f32[ti + 10] = 0; u32[ti + 11] = 0; // e2, orig_idx
    f32[ti + 14] = 1; f32[ti + 18] = 1; f32[ti + 22] = 1; f32[ti + 26] = 1; // +Z normals

    // Material 0: Lambert pure green emitter (emission=[0, 5, 0]), alpha_cutoff = 0.45 in v7.y (word 29).
    const mi = matOff / 4;
    f32[mi + 0] = 0; // Lambert
    f32[mi + 4] = 0.0; f32[mi + 5] = 0.8; f32[mi + 6] = 0.0;
    f32[mi + 8] = 0.0; f32[mi + 9] = 5.0; f32[mi + 10] = 0.0; // green emission
    f32[mi + 27] = 1.0; // casts_shadow
    f32[mi + 28] = -1.0; // no fresnel LUT
    f32[mi + 29] = 0.45; // Material.v7.y = alpha_cutoff

    // Flat ESS LUT = 1.0, IES = 1.0.
    for (let i = 0; i < 1024; i++) f32[essOff / 4 + i] = 1.0;
    for (let i = 0; i < 4; i++) f32[iesOff / 4 + i] = 1.0;

    // Camera at (0, 0, 2) looking along -Z with bright red sky [5, 0, 0].
    // Perspective inv_vp maps NDC z=-1 -> (ndc_x, ndc_y, 1) and z=+1 -> (3*ndc_x, 3*ndc_y, -1),
    // so ray from eye (0, 0, 2) hits z = 0 at (2*ndc_x, 2*ndc_y, 0).
    const camFloats = new Float32Array([
      0, 0, 2, 1.0,       // eye.xyz, exposure_scale
      0, 0, -1, 0.0,      // fallback_dir, ev100
      5.0, 0.0, 0.0, 0.0, // sky = bright red
      1, 0, 0, 0,
      0, 1, 0, 0,
      0, 0, -2 / 3, -1 / 3,
      0, 0, 1 / 3, 2 / 3,
    ]);

    const run = await runProductionWebGpuStill({
      sceneBytes: new Uint8Array(buf),
      camFloats,
      width: 16,
      height: 8,
      samples: 2,
      seed: 0,
    });
    assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
    assert.equal(run.value.ok, true);
    const px = run.value.pixels;
    // Pixel (1, 4) lies in iu == 0 (opaque green foliage); pixel (13, 4) lies in iu >= 1 (transparent -> red sky).
    const leftIdx = (4 * 16 + 1) * 4;
    const rightIdx = (4 * 16 + 13) * 4;
    assert.ok(
      px[leftIdx + 1] > px[leftIdx] + 80,
      `Opaque foliage cell must render green, got RGBA [${px.slice(leftIdx, leftIdx + 4)}]`,
    );
    assert.ok(
      px[rightIdx] > px[rightIdx + 1] + 80,
      `Transparent foliage cell must pass through to red sky, got RGBA [${px.slice(rightIdx, rightIdx + 4)}]`,
    );
  });

  // Verifies acceptance value hero_gpu_matches_cpu_noon_flip: Hero-wavelength Dawn GPU matches CPU on Flagship Noon within FLIP 0.02 at 64x40, 256 spp.
  it("hero_gpu_matches_cpu_noon_flip", async () => {
    const { cmp, header } = await verifyFlagshipPresetFlip("noon");
    assert.equal(header.spectralMode, 1, "Flagship Noon packTraceScene must enable Hero spectral mode");
    assert.ok(cmp.flipMean <= 0.02, `Expected Hero Noon FLIP <= 0.02, got ${cmp.flipMean}`);
  });

  // Verifies acceptance value hero_gpu_matches_cpu_prism_flip: Hero-wavelength Dawn GPU matches CPU on Materials Prism within FLIP 0.02 at 64x40, 256 spp.
  it("hero_gpu_matches_cpu_prism_flip", async () => {
    const render = await getRenderApi();
    const width = 64;
    const height = 40;
    const samples = 256;
    const mat = new render.Materials({ distance: 1, lights: 1 });
    let sceneBytes;
    let camFloats;
    try {
      mat.setPhotoScene(6);
      sceneBytes = mat.packTraceScene();
      camFloats = mat.traceCamera(width, height);
    } finally {
      mat.free();
    }
    const run = await runProductionWebGpuStill({ sceneBytes, camFloats, width, height, samples, seed: 0 });
    assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
    assert.equal(run.value.ok, true, "Production WebGPU executor failed on materials prism");
    assert.equal(run.value.header.spectralMode, 1, "Prism packTraceScene must enable Hero spectral mode");

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-wgpu-hero-prism-"));
    try {
      const rgbaPath = path.join(tmpDir, "prism.rgba");
      fs.writeFileSync(rgbaPath, Buffer.from(run.value.pixels));
      const cmp = compareGpuFrameWithCpu({
        repoRoot: REPO_ROOT,
        demo: "materials",
        preset: "prism",
        width,
        height,
        cpuSamples: samples,
        cpuSeed: 0,
        spectral: "hero",
        gpuRgbaPath: rgbaPath,
      });
      assert.ok(
        cmp.flipMean <= 0.02,
        `Expected Hero Prism WebGPU vs CPU FLIP <= 0.02, got ${cmp.flipMean}`,
      );
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  // Verifies acceptance value gpu_prism_deviation_sf11_d_line: Dawn fixed-wavelength 589.3 nm SF11 spectroscope slit centroid matches Snell's law 66.343 deg within 0.05 deg.
  it("gpu_prism_deviation_sf11_d_line", async () => {
    const render = await getRenderApi();
    const width = 96;
    const height = 64;
    const samples = 64;
    const mat = new render.Materials({ distance: 1, lights: 1 });
    try {
      mat.setPhotoScene(29);
      mat.setProbeWavelength(589.3);
      const sceneBytes = mat.packTraceScene();
      const camFloats = mat.traceCamera(width, height);
      const routes = {
        "/scene.bin": { contentType: "application/octet-stream", body: Buffer.from(sceneBytes) },
        "/camera.json": { contentType: "application/json", body: JSON.stringify(Array.from(camFloats)) },
      };
      const runFn = () =>
        runInWebGPUBrowser(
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
              exec.beginFrame({ width: cfg.width, height: cfg.height, meta, seed: 0 });
              await exec.stepPass(cfg.samples);
              const img = await exec.readFloatImage();
              return { ok: true, header, rgb: Array.from(img.rgb) };
            } finally {
              exec.destroy();
            }
          },
          { width, height, samples },
          { repoRoot: REPO_ROOT, routes, staticDirs: siteJsStaticDirs(REPO_ROOT), timeoutMs: 900_000 },
        );
      const run = os.cpus().length <= 8
        ? await withChromiumLock("exclusive", runFn, { lockDir: HEAVY_PATHTRACE_LOCK_DIR })
        : await runFn();
      assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
      assert.equal(run.value.ok, true);
      assert.equal(run.value.header.spectralMode, 1);
      mat.setPhotoReadback(Float32Array.from(run.value.rgb), width, height);
      const deg = mat.measuredDeviationDeg();
      assert.ok(
        Math.abs(deg - 66.343) <= 0.05,
        `Expected GPU SF11 d-line deviation 66.343 +/- 0.05 deg, got ${deg}`,
      );
    } finally {
      mat.free();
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
