// Production integration and Dawn parity tests for automatic WebGPU Photo Mode
// across all four adopting 3D demos (flagship-room, indirect, materials, house).
//
// Correctness-only headless Dawn/SwiftShader verification: hardware GPU speed
// targets (flagship_photo_seconds_to_noise_002, house_photo_seconds_to_noise_002)
// are advisory and recorded separately on reference Apple Metal hardware.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { loadHouse } from "../js/engines/house.js";
import { loadRender } from "../js/engines/render.js";
import { createAutoPhotoMode } from "../js/photo-mode.js";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { median } from "../../scripts/browser-bench/stats.js";
import { runInWebGPUBrowser, siteJsStaticDirs } from "../../scripts/webgpu-prototype/webgpu-harness.js";
import { compareGpuFrameWithCpu } from "../../scripts/webgpu-prototype/runner.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");
const HOUSE_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_house_wasm.wasm");
const HEAVY_PATHTRACE_LOCK_DIR = path.join(os.tmpdir(), "simbiguity-heavy-pathtrace-lock");

let cachedRenderPromise = null;
let cachedHousePromise = null;

function getRenderApi() {
  if (!cachedRenderPromise) {
    cachedRenderPromise = loadRender(fs.readFileSync(RENDER_WASM_PATH));
  }
  return cachedRenderPromise;
}

function getHouseApi() {
  if (!cachedHousePromise) {
    cachedHousePromise = loadHouse(fs.readFileSync(HOUSE_WASM_PATH));
  }
  return cachedHousePromise;
}

function srgbToLinear(c) {
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function meanLinearLumaFromRgba(pixels) {
  const n = Math.floor(pixels.length / 4);
  if (n <= 0) return 0;
  let sum = 0;
  for (let i = 0; i < n * 4; i += 4) {
    const r = srgbToLinear(pixels[i] / 255);
    const g = srgbToLinear(pixels[i + 1] / 255);
    const b = srgbToLinear(pixels[i + 2] / 255);
    sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  return sum / n;
}

async function runDawnCheckpoints({ sceneBytes, camFloats, width, height, checkpoints, seed = 0 }) {
  const routes = {
    "/scene.bin": { contentType: "application/octet-stream", body: Buffer.from(sceneBytes) },
    "/camera.json": { contentType: "application/json", body: JSON.stringify(Array.from(camFloats)) },
  };
  const run = () =>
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
          exec.uploadScene(sceneBuf);
          exec.beginFrame({ width: cfg.width, height: cfg.height, meta, seed: cfg.seed });
          let done = 0;
          const snapshots = [];
          for (const target of cfg.checkpoints) {
            const delta = target - done;
            if (delta > 0) {
              await exec.stepPass(delta);
              done = target;
            }
            const img = await exec.readFloatImage();
            snapshots.push({ spp: done, rgb: Array.from(img.rgb) });
          }
          const pixels = await exec.readPixels();
          return { ok: true, snapshots, pixels: Array.from(pixels) };
        } finally {
          exec.destroy();
        }
      },
      { width, height, checkpoints, seed },
      { repoRoot: REPO_ROOT, routes, staticDirs: siteJsStaticDirs(REPO_ROOT), timeoutMs: 900_000 },
    );
  return os.cpus().length <= 8
    ? withChromiumLock("exclusive", run, { lockDir: HEAVY_PATHTRACE_LOCK_DIR })
    : run();
}

async function runDawnFlipCompare({ demo, sceneBytes, camFloats, width, height, samples }) {
  const run = await runDawnCheckpoints({
    sceneBytes,
    camFloats,
    width,
    height,
    checkpoints: [samples],
    seed: 0,
  });
  assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
  assert.equal(run.value.ok, true, `Dawn path tracer failed on ${demo}`);
  assert.equal(run.value.pixels.length, width * height * 4);

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), `simbiguity-photo-${demo}-`));
  try {
    const rgbaPath = path.join(tmpDir, `${demo}.rgba`);
    fs.writeFileSync(rgbaPath, Buffer.from(run.value.pixels));
    const cmp = compareGpuFrameWithCpu({
      repoRoot: REPO_ROOT,
      demo,
      preset: "default",
      width,
      height,
      cpuSamples: samples,
      cpuSeed: 0,
      spectral: "hero",
      gpuRgbaPath: rgbaPath,
    });
    return { cmp, pixels: run.value.pixels };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function measureIdleStepRatio(runLiveFrame, stepFrame, samples) {
  let sink = 0;
  const frameMs = [];
  const stepMs = [];
  for (let i = 0; i < samples; i++) {
    const f0 = performance.now();
    sink += runLiveFrame();
    frameMs.push(performance.now() - f0);

    const s0 = performance.now();
    stepFrame();
    stepMs.push(performance.now() - s0);
  }
  const medianFrameMs = median(frameMs);
  const medianStepMs = median(stepMs);
  return {
    sink,
    medianFrameMs,
    medianStepMs,
    ratio: 1 + medianStepMs / medianFrameMs,
  };
}

describe("automatic WebGPU Photo Mode integration across four demos", () => {
  // Verifies acceptance value photo_mode_idle_cost_while_moving: per-call interleaved timing over 90+ Flagship WASM frames confirms 1 + median(stepFrame ms) / median(frame ms) <= 1.02 with zero GPU work.
  it("photo_mode_idle_cost_while_moving", async (t) => {
    const render = await getRenderApi();
    const wasmView = new render.Flagship({ preset: "noon", mode: "room", seed: 101 });
    try {
      let stillCalls = 0;
      let sessionCalls = 0;
      const ctrl = createAutoPhotoMode({
        view: {
          photoStill: () => {
            stillCalls += 1;
            return wasmView.photoStill();
          },
        },
        photoCanvas: { width: 640, height: 400, hidden: true, style: {} },
        autoStart: false,
        probeGpu: async () => ({ supported: true }),
        createSession: async () => {
          sessionCalls += 1;
          return null;
        },
      });
      const runLiveFrame = () => {
        wasmView.step(0, 0, 1 / 60);
        wasmView.look(0.01, 0);
        return wasmView.frame(640, 400).length;
      };
      let warmupSink = 0;
      for (let i = 0; i < 6; i++) {
        warmupSink += runLiveFrame();
        ctrl.stepFrame();
      }
      stillCalls = 0;

      const samples = 90;
      const limit = 1.02;
      const { sink, medianFrameMs, medianStepMs, ratio } = measureIdleStepRatio(
        runLiveFrame,
        () => ctrl.stepFrame(),
        samples,
      );
      assert.ok(medianFrameMs > 0 && medianStepMs >= 0);
      t.diagnostic(
        `photo_mode_idle_cost_while_moving: samples=${samples} medianFrameMs=${medianFrameMs.toFixed(4)} medianStepMs=${medianStepMs.toFixed(4)} ratio=${ratio.toFixed(6)} limit=${limit.toFixed(2)}`,
      );
      assert.ok(warmupSink + sink > 0);
      assert.equal(stillCalls, samples, "must issue one photoStill call per frame");
      assert.equal(sessionCalls, 0, "must perform zero GPU session allocations while moving");
      assert.equal(ctrl.getState().status, "live");
      assert.ok(
        ratio <= limit,
        `photo_mode_idle_cost_while_moving direct ratio ${ratio.toFixed(6)} exceeded ${limit.toFixed(2)} (medianStepMs=${medianStepMs.toFixed(4)}, medianFrameMs=${medianFrameMs.toFixed(4)}, samples=${samples})`,
      );
    } finally {
      wasmView.free();
    }
  });

  // Verifies the Rust stillness gate reaches Ready after 12 still frames and drops to Moving on edits across all four WASM demos.
  it("stillness gate settles after 12 frames and resets on change in all four demos", async () => {
    const [render, house] = await Promise.all([getRenderApi(), getHouseApi()]);
    const views = [
      {
        name: "flagship-room",
        view: new render.Flagship({ preset: "noon", mode: "room", seed: 101, baked: true }),
        mutate: (v) => v.look(0.05, 0),
      },
      {
        name: "indirect",
        view: new render.Indirect({ shot: 0 }),
        mutate: (v) => v.setLampX(0.4),
      },
      {
        name: "materials",
        view: new render.Materials({ distance: 1.5, lights: 1 }),
        mutate: (v) => v.orbit(8, 0),
      },
      {
        name: "house",
        view: new house.House(),
        mutate: (v) => v.setDoor(0, false),
      },
    ];

    for (const { name, view, mutate } of views) {
      try {
        assert.equal(view.photoNoiseTarget(), 0.02, `${name} noise target`);
        assert.equal(view.photoMaxSpp(), 256, `${name} max spp`);
        for (let i = 1; i < 12; i++) {
          assert.equal(view.photoStill(), 1, `${name} frame ${i} should be Settling`);
        }
        assert.equal(view.photoStill(), 2, `${name} frame 12 should be Ready`);
        mutate(view);
        assert.equal(view.photoStill(), 0, `${name} should drop to Moving immediately after edit`);
      } finally {
        view.free();
      }
    }
  });

  // Verifies doubling noise estimate decreases monotonically from 8-16 spp to 32-64 spp in Dawn WebGPU at 64x40.
  it("doubling noise estimate decreases monotonically with sample count in Dawn", async () => {
    const render = await getRenderApi();
    const width = 64;
    const height = 40;
    const view = new render.Materials({ distance: 1.5, lights: 1 });
    try {
      const sceneBytes = view.packTraceScene();
      const camFloats = view.traceCamera(width, height);
      const run = await runDawnCheckpoints({
        sceneBytes,
        camFloats,
        width,
        height,
        checkpoints: [8, 16, 32, 64],
        seed: 0,
      });
      assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
      const snaps = run.value.snapshots.map((s) => ({
        spp: s.spp,
        rgb: Float32Array.from(s.rgb),
      }));
      const n16 = view.photoNoise(snaps[0].rgb, snaps[1].rgb, width, height);
      const n32 = view.photoNoise(snaps[1].rgb, snaps[2].rgb, width, height);
      const n64 = view.photoNoise(snaps[2].rgb, snaps[3].rgb, width, height);
      assert.ok(n16 > 0 && Number.isFinite(n16), `expected positive noise at 16 spp, got ${n16}`);
      assert.ok(n32 < n16, `expected noise(32)=${n32} < noise(16)=${n16}`);
      assert.ok(n64 < n32, `expected noise(64)=${n64} < noise(32)=${n32}`);
      console.log(`[photo-mode] materials doubling noise: 16spp=${n16.toFixed(5)} 32spp=${n32.toFixed(5)} 64spp=${n64.toFixed(5)}`);
    } finally {
      view.free();
    }
  });

  // Verifies acceptance value photo_converged_flip_vs_cpu_indirect: Dawn 256 spp matches CPU PhotoRenderer within FLIP 0.02 at 64x40.
  it("photo_converged_flip_vs_cpu_indirect", async () => {
    const render = await getRenderApi();
    const width = 64;
    const height = 40;
    const view = new render.Indirect({ shot: 0 });
    let sceneBytes;
    let camFloats;
    try {
      sceneBytes = view.packTraceScene();
      camFloats = view.traceCamera(width, height);
    } finally {
      view.free();
    }
    const { cmp } = await runDawnFlipCompare({
      demo: "indirect",
      sceneBytes,
      camFloats,
      width,
      height,
      samples: 256,
    });
    assert.ok(
      cmp.flipMean <= 0.02,
      `Expected indirect WebGPU vs CPU FLIP <= 0.02, got ${cmp.flipMean}`,
    );
    console.log(`[photo-mode] indirect 256spp 64x40 FLIP=${cmp.flipMean.toFixed(5)} max=${cmp.flipMax.toFixed(5)}`);
  });

  // Verifies acceptance value photo_converged_flip_vs_cpu_house: Dawn 256 spp matches CPU PhotoRenderer within FLIP 0.02 at 64x40.
  it("photo_converged_flip_vs_cpu_house", async () => {
    const house = await getHouseApi();
    const width = 64;
    const height = 40;
    const view = new house.House();
    let sceneBytes;
    let camFloats;
    try {
      sceneBytes = view.packTraceScene();
      camFloats = view.traceCamera(width, height);
    } finally {
      view.free();
    }
    const { cmp } = await runDawnFlipCompare({
      demo: "house",
      sceneBytes,
      camFloats,
      width,
      height,
      samples: 256,
    });
    assert.ok(
      cmp.flipMean <= 0.02,
      `Expected house WebGPU vs CPU FLIP <= 0.02, got ${cmp.flipMean}`,
    );
    console.log(`[photo-mode] house 256spp 64x40 FLIP=${cmp.flipMean.toFixed(5)} max=${cmp.flipMax.toFixed(5)}`);
  });

  // Verifies acceptance value photo_live_mean_luma_ratio: flagship Noon WebGPU photo matches the live WebGPU renderer frame mean luminance within 10 percent at the same camera.
  it("photo_live_mean_luma_ratio", async () => {
    const width = 64;
    const height = 40;
    const run = await runInWebGPUBrowser(
      async (cfg) => {
        if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
        const adapter =
          (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
          (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
        if (!adapter) return { ok: false, error: "WebGPU adapter unavailable" };
        const device = await adapter.requestDevice();

        const { loadRender } = await import("/js/engines/render.js");
        const { WebGPUExecutor } = await import("/js/webgpu-executor.js");
        const photoMod = await import("/js/webgpu-photo.js");

        const { Flagship } = await loadRender("/pkg/simbiguity_render_wasm.wasm");
        const view = new Flagship({ preset: "noon", mode: "room", seed: 101 });
        let liveExec = null;
        let photoExec = null;
        try {
          // 1. Render the live WebGPU flagship Noon frame at the exact same camera.
          const canvas = document.createElement("canvas");
          canvas.width = cfg.width;
          canvas.height = cfg.height;
          document.body.appendChild(canvas);
          liveExec = await WebGPUExecutor.create(canvas, adapter, device);
          for (const m of view.meshes()) {
            liveExec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null, m.skin ?? null, m.wear ?? null);
          }
          if (typeof view.textures === "function") {
            for (const t of view.textures()) {
              liveExec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
            }
          }
          const words = view.frame(cfg.width, cfg.height);
          liveExec.execute(words);
          const tex = liveExec.context.getCurrentTexture();
          const bpr = Math.ceil((cfg.width * 4) / 256) * 256;
          const readBuf = liveExec.device.createBuffer({
            size: bpr * cfg.height,
            usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
          });
          const enc = liveExec.device.createCommandEncoder();
          enc.copyTextureToBuffer({ texture: tex }, { buffer: readBuf, bytesPerRow: bpr }, [cfg.width, cfg.height, 1]);
          liveExec.device.queue.submit([enc.finish()]);
          await readBuf.mapAsync(GPUMapMode.READ);
          const mapped = new Uint8Array(readBuf.getMappedRange());
          const livePixels = new Uint8Array(cfg.width * cfg.height * 4);
          const isBgra = liveExec.format === "bgra8unorm";
          for (let y = 0; y < cfg.height; y++) {
            const srcRow = y * bpr;
            const dstRow = y * cfg.width * 4;
            for (let x = 0; x < cfg.width; x++) {
              const s = srcRow + x * 4;
              const d = dstRow + x * 4;
              livePixels[d] = isBgra ? mapped[s + 2] : mapped[s];
              livePixels[d + 1] = mapped[s + 1];
              livePixels[d + 2] = isBgra ? mapped[s] : mapped[s + 2];
              livePixels[d + 3] = mapped[s + 3];
            }
          }
          readBuf.unmap();
          readBuf.destroy();

          // 2. Render the WebGPU path-traced Photo Mode frame from the same view & camera.
          const sceneBytes = view.packTraceScene();
          const camFloats = view.traceCamera(cfg.width, cfg.height);
          const meta = photoMod.cameraMetaFromArray(camFloats);
          photoExec = await photoMod.WebGpuPhotoExecutor.create({
            shaderUrl: "/js/shaders/pathtrace.wgsl",
            allowFallback: true,
          });
          photoExec.uploadScene(sceneBytes);
          photoExec.beginFrame({ width: cfg.width, height: cfg.height, meta, seed: 0 });
          await photoExec.stepPass(64);
          const photoPixels = await photoExec.readPixels();
          return {
            ok: true,
            livePixels: Array.from(livePixels),
            photoPixels: Array.from(photoPixels),
          };
        } finally {
          photoExec?.destroy?.();
          liveExec?.destroy?.();
          view.free();
        }
      },
      { width, height },
      { repoRoot: REPO_ROOT, staticDirs: { "/": path.join(REPO_ROOT, "site") }, timeoutMs: 900_000 },
    );
    assert.equal(run.available, true, `Headless WebGPU unavailable: ${run.reason || ""}`);
    assert.equal(run.value.ok, true, `Live vs photo luma capture failed: ${run.value.error || ""}`);
    const liveLuma = meanLinearLumaFromRgba(run.value.livePixels);
    const photoLuma = meanLinearLumaFromRgba(run.value.photoPixels);
    const ratio = photoLuma / Math.max(liveLuma, 1e-6);
    assert.ok(liveLuma > 0.02, `expected non-black live flagship luminance, got ${liveLuma}`);
    assert.ok(photoLuma > 0.02, `expected non-black flagship photo luminance, got ${photoLuma}`);
    assert.ok(
      ratio >= 0.9 && ratio <= 1.1,
      `photo_live_mean_luma_ratio ${ratio.toFixed(4)} outside 1.0 +/- 0.10 (photo=${photoLuma.toFixed(5)} live=${liveLuma.toFixed(5)})`,
    );
    console.log(`[photo-mode] flagship noon live-vs-photo mean luma ratio=${ratio.toFixed(4)} (photo=${photoLuma.toFixed(5)} live=${liveLuma.toFixed(5)})`);
  });
});
