import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { loadRender } from "./engines/render.js";
import { WebGPUExecutor } from "./webgpu-executor.js";
import {
  defaultPrewarmPipelineKeys,
  parsePipelineKey,
  prewarmPipelines,
  startExecutorPrewarm,
} from "./wgpu-pipeline-prewarm.js";
import {
  WGSL_PROGRAMS,
  buildPipelineDescriptor,
  buildPipelineKey,
  getOrCreatePipeline,
} from "./wgpu-pipelines.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");

function installMockGpuGlobals() {
  globalThis.GPUBufferUsage = {
    MAP_READ: 0x0001,
    COPY_SRC: 0x0004,
    COPY_DST: 0x0008,
    INDEX: 0x0010,
    VERTEX: 0x0020,
    UNIFORM: 0x0040,
    STORAGE: 0x0080,
    QUERY_RESOLVE: 0x0200,
  };
  globalThis.GPUTextureUsage = {
    COPY_SRC: 0x01,
    COPY_DST: 0x02,
    TEXTURE_BINDING: 0x04,
    RENDER_ATTACHMENT: 0x10,
  };
  globalThis.GPUShaderStage = { VERTEX: 1, FRAGMENT: 2, COMPUTE: 4 };
  globalThis.GPUMapMode = { READ: 1, WRITE: 2 };
}

function makeMockPrewarmEnv({ asyncHandler = null } = {}) {
  installMockGpuGlobals();
  const asyncCreates = [];
  const syncCreates = [];
  const device = {
    features: new Set(),
    queue: {
      writeBuffer() {},
      writeTexture() {},
      submit() {},
      async onSubmittedWorkDone() {},
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createBuffer(desc) { return { kind: "buffer", desc, destroy() {} }; },
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        createView(vdesc) { return { kind: "view", desc, vdesc }; },
        destroy() {},
      };
    },
    createShaderModule(desc) {
      return {
        kind: "module",
        desc,
        async getCompilationInfo() { return { messages: [] }; },
      };
    },
    createRenderPipeline(desc) {
      syncCreates.push(desc.label);
      return { kind: "pipeline", sync: true, desc };
    },
    createRenderPipelineAsync(desc) {
      asyncCreates.push(desc.label);
      if (asyncHandler) return asyncHandler(desc);
      return Promise.resolve({ kind: "pipeline", async: true, desc });
    },
    createBindGroup(desc) { return { kind: "bg", desc }; },
    createCommandEncoder() {
      return {
        beginRenderPass() {
          return {
            setPipeline() {},
            setViewport() {},
            setBindGroup() {},
            setVertexBuffer() {},
            setIndexBuffer() {},
            draw() {},
            drawIndexed() {},
            end() {},
          };
        },
        copyTextureToTexture() {},
        finish() { return { kind: "cmdbuf" }; },
      };
    },
  };
  const context = {
    configure() {},
    getCurrentTexture() { return { createView() { return { kind: "screenView" }; } }; },
  };
  const canvas = {
    width: 640,
    height: 400,
    getContext(kind) { return kind === "webgpu" ? context : null; },
  };
  const sources = Object.fromEntries(
    [...new Set(WGSL_PROGRAMS.flat())].map((name) => [name, "// mock wgsl"]),
  );
  return { device, canvas, sources, asyncCreates, syncCreates };
}

describe("parsePipelineKey", () => {
  // Parses valid eight-field pipeline keys back into normalized descriptor tuples across blend, depth, and cull flags.
  it("parses valid pipeline keys into descriptor specs", () => {
    const key = buildPipelineKey(4, "rgba16float", 4, true, 1, true, false, 2);
    assert.deepEqual(parsePipelineKey(key), {
      programId: 4,
      colorFormat: "rgba16float",
      colorCount: 4,
      hasDepth: true,
      blendMode: 1,
      depthTest: true,
      depthWrite: false,
      cullMode: 2,
    });
    const passKey = buildPipelineKey(7, "bgra8unorm", 1, false, 0, false, false, 0);
    assert.deepEqual(parsePipelineKey(passKey), {
      programId: 7,
      colorFormat: "bgra8unorm",
      colorCount: 1,
      hasDepth: false,
      blendMode: 0,
      depthTest: false,
      depthWrite: false,
      cullMode: 0,
    });
  });

  // Rejects non-strings, wrong field counts, out-of-range program ids, empty color formats, and zero target counts.
  it("returns null for malformed or out of range pipeline keys", () => {
    assert.equal(parsePipelineKey(null), null);
    assert.equal(parsePipelineKey(42), null);
    assert.equal(parsePipelineKey("4:rgba16float:4"), null);
    assert.equal(parsePipelineKey("-1:rgba16float:4:1:0:1:1:0"), null);
    assert.equal(parsePipelineKey(`${WGSL_PROGRAMS.length}:rgba16float:4:1:0:1:1:0`), null);
    assert.equal(parsePipelineKey("4::4:1:0:1:1:0"), null);
    assert.equal(parsePipelineKey("4:rgba16float:0:1:0:1:1:0"), null);
    assert.equal(parsePipelineKey("4:rgba16float:1:1:bad:1:1:0"), null);
    assert.equal(parsePipelineKey("4:rgba16float:1:1:0:1:1:1.5"), null);
  });
});

describe("defaultPrewarmPipelineKeys", () => {
  // Generates a unique, parseable canonical pipeline key list honoring the requested swapchain color format.
  it("returns unique parseable canonical prewarm keys with custom screen format", () => {
    const bgraKeys = defaultPrewarmPipelineKeys();
    const rgbaKeys = defaultPrewarmPipelineKeys("rgba8unorm");
    assert.equal(bgraKeys.length, 20);
    assert.equal(new Set(bgraKeys).size, bgraKeys.length);
    for (const key of bgraKeys) {
      assert.ok(parsePipelineKey(key), `expected valid pipeline key: ${key}`);
    }
    assert.equal(bgraKeys[bgraKeys.length - 1], buildPipelineKey(7, "bgra8unorm", 1, true, 0, false, false, 0));
    assert.equal(rgbaKeys[rgbaKeys.length - 1], buildPipelineKey(7, "rgba8unorm", 1, true, 0, false, false, 0));
    assert.equal(
      defaultPrewarmPipelineKeys("")[bgraKeys.length - 1],
      buildPipelineKey(7, "bgra8unorm", 1, true, 0, false, false, 0),
    );
  });
});

describe("prewarmPipelines and startExecutorPrewarm", () => {
  // Stores pending promises during async compilation, swaps resolved pipelines into cache, and falls back synchronously if drawn early.
  it("compiles pipelines asynchronously reuses ready entries and falls back while pending", async () => {
    const deferred = new Map();
    const env = makeMockPrewarmEnv({
      asyncHandler(desc) {
        return new Promise((resolve) => {
          deferred.set(desc.label, () => resolve({ kind: "pipeline", async: true, desc }));
        });
      },
    });
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, {
      sources: env.sources,
      format: "bgra8unorm",
      prewarm: false,
    });
    const keyPbr = buildPipelineKey(4, "rgba16float", 4, true, 0, true, true, 0);
    const keyPass = buildPipelineKey(7, "bgra8unorm", 1, true, 0, false, false, 0);
    const specDesc = buildPipelineDescriptor(exec, parsePipelineKey(keyPbr), keyPbr);
    assert.equal(specDesc.fragment.targets.length, 4);
    assert.equal(specDesc.depthStencil.depthCompare, "less");

    const batchPromise = prewarmPipelines(exec, [
      keyPbr,
      { programId: 7, colorFormat: "bgra8unorm", colorCount: 1, hasDepth: true, blendMode: 0, depthTest: false, depthWrite: false, cullMode: 0 },
      keyPbr,
      "malformed-key",
      null,
    ]);
    assert.equal(typeof exec.pipelines.get(keyPbr).then, "function");
    assert.equal(typeof exec.pipelines.get(keyPass).then, "function");

    // Drawing keyPbr before its async promise resolves falls back synchronously without blocking.
    const syncPipe = getOrCreatePipeline(
      exec,
      4,
      { colorFormat: "rgba16float", colorCount: 4, hasDepth: true },
      { ...exec.state, blendMode: 0, depthTest: true, depthWrite: true, cullMode: 0 },
    );
    assert.equal(syncPipe.sync, true);
    assert.equal(exec.syncPipelineCreateCount, 1);

    // Resolve all pending async creations: keyPass becomes async-ready, keyPbr preserves its sync pipeline.
    for (const resolveFn of deferred.values()) resolveFn();
    const summary = await batchPromise;
    assert.equal(summary.warmed, 3);
    assert.equal(summary.failed, 0);
    assert.equal(exec.pipelines.get(keyPbr), syncPipe);
    assert.equal(exec.pipelines.get(keyPass).async, true);
    assert.equal(exec.asyncPipelineCreateCount, 1);

    // Subsequent draw of prewarmed keyPass reuses the async pipeline with zero extra sync creates.
    const cachedPass = getOrCreatePipeline(
      exec,
      7,
      { colorFormat: "bgra8unorm", colorCount: 1, hasDepth: true },
      { ...exec.state, blendMode: 0, depthTest: false, depthWrite: false, cullMode: 0 },
    );
    assert.equal(cachedPass.async, true);
    assert.equal(exec.syncPipelineCreateCount, 1);

    // Calling prewarmPipelines again for already-warmed keys skips redundant async creates.
    const beforeAsyncCount = env.asyncCreates.length;
    const second = await prewarmPipelines(exec, [keyPbr, keyPass]);
    assert.deepEqual(second, { warmed: 2, failed: 0, total: 2 });
    assert.equal(env.asyncCreates.length, beforeAsyncCount);
    exec.destroy();
  });

  // Handles missing createRenderPipelineAsync, thrown/rejected compiles, destroy races, and chained startExecutorPrewarm calls safely.
  it("handles unsupported async devices failures destroy races and chained executor prewarm", async () => {
    assert.deepEqual(await prewarmPipelines(null), { warmed: 0, failed: 0, total: 0 });
    assert.deepEqual(await prewarmPipelines({ device: {} }), { warmed: 0, failed: 0, total: 0 });

    let callIndex = 0;
    const env = makeMockPrewarmEnv({
      asyncHandler(desc) {
        callIndex += 1;
        if (callIndex === 1) throw new Error("sync throw from createRenderPipelineAsync");
        if (callIndex === 2) return Promise.reject(new Error("async compile failure"));
        return Promise.resolve({ kind: "pipeline", async: true, desc });
      },
    });
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, {
      sources: env.sources,
      format: "bgra8unorm",
      prewarm: false,
    });
    const k1 = buildPipelineKey(5, "rgba16float", 1, false, 0, false, false, 0);
    const k2 = buildPipelineKey(6, "rgba16float", 1, false, 0, false, false, 0);
    const k3 = buildPipelineKey(9, "rgba16float", 1, false, 0, false, false, 0);
    const res = await prewarmPipelines(exec, [k1, k2, k3]);
    assert.deepEqual(res, { warmed: 1, failed: 2, total: 3 });
    assert.equal(exec.pipelines.has(k1), false);
    assert.equal(exec.pipelines.has(k2), false);
    assert.equal(exec.pipelines.get(k3).async, true);

    // startExecutorPrewarm chains overlapping batches and marks prewarmSettled once all finish.
    assert.deepEqual(await exec.waitForPrewarm(), { warmed: 0, failed: 0, total: 0 });
    const k4 = buildPipelineKey(14, "rgba16float", 1, false, 0, false, false, 0);
    const k5 = buildPipelineKey(15, "rgba16float", 1, false, 0, false, false, 0);
    const p1 = startExecutorPrewarm(exec, [k4]);
    const p2 = exec.prewarmPipelines([k5]);
    assert.equal(exec.prewarmSettled, false);
    await Promise.all([p1, p2, exec.waitForPrewarm()]);
    assert.equal(exec.prewarmSettled, true);
    assert.equal(exec.pipelines.get(k4).async, true);
    assert.equal(exec.pipelines.get(k5).async, true);

    // Resolving after destroy does not populate the cleared pipeline map.
    let resolveLate = null;
    env.device.createRenderPipelineAsync = () => new Promise((r) => { resolveLate = r; });
    const k6 = buildPipelineKey(17, "rgba16float", 1, false, 0, false, false, 0);
    const latePromise = prewarmPipelines(exec, [k6]);
    exec.destroy();
    resolveLate({ kind: "pipeline", late: true });
    await latePromise;
    assert.equal(exec.pipelines.size, 0);
  });

  // Target acceptance test prewarm_covers_first_frame_pipelines: executes real Flagship WASM first-frame commands after waitForPrewarm with zero synchronous pipeline creates.
  it("prewarm_covers_first_frame_pipelines", async () => {
    const env = makeMockPrewarmEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: { vendor: "mock" } }, env.device, {
      sources: env.sources,
      format: "bgra8unorm",
    });
    const prewarmResult = await exec.waitForPrewarm();
    assert.equal(prewarmResult.failed, 0);
    assert.equal(prewarmResult.warmed, defaultPrewarmPipelineKeys("bgra8unorm").length);
    assert.equal(exec.prewarmSettled, true);

    const { Flagship } = await loadRender(fs.readFileSync(RENDER_WASM_PATH));
    const view = new Flagship({ preset: "noon", mode: "room", probes: "lazy" });
    try {
      for (const m of view.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs ?? null);
      }
      for (const t of view.textures()) {
        exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      }
      const words = view.frame(640, 400);
      assert.ok(words.length > 0, "expected real Flagship WASM first-frame command buffer");
      exec.execute(words);
      assert.equal(
        exec.syncPipelineCreateCount,
        0,
        `expected 0 synchronous pipeline creates on first flagship frame, got ${exec.syncPipelineCreateCount}: ${env.syncCreates.join(", ")}`,
      );
      assert.ok(
        exec.asyncPipelineCreateCount >= 10,
        `expected at least 10 prewarmed async pipelines, got ${exec.asyncPipelineCreateCount}`,
      );
    } finally {
      view.free();
      exec.destroy();
    }
  });
});
