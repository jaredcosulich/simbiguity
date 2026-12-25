// Unit tests for site/js/webgpu-photo.js and site/js/webgpu-photo-session.js:
// WebGpuPhotoExecutor lifecycle, shader compile error handling, timestamp-query
// telemetry, intentional destroy vs unexpected device.lost, and automatic CPU
// fallback session routing.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAMERA_UNIFORM_FLOATS,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  WebGpuPhotoExecutor,
  buildCpuTelemetry,
  compileComputePipeline,
  createPhotoRendererSession,
  destroyGpuResources,
  loadPathtraceWgsl,
} from "./webgpu-photo.js";

function installGpuGlobals() {
  const prevUsage = globalThis.GPUBufferUsage;
  const prevMap = globalThis.GPUMapMode;
  globalThis.GPUBufferUsage = {
    MAP_READ: 1,
    COPY_SRC: 4,
    COPY_DST: 8,
    UNIFORM: 64,
    STORAGE: 128,
    QUERY_RESOLVE: 512,
  };
  globalThis.GPUMapMode = { READ: 1 };
  return () => {
    if (prevUsage === undefined) delete globalThis.GPUBufferUsage;
    else globalThis.GPUBufferUsage = prevUsage;
    if (prevMap === undefined) delete globalThis.GPUMapMode;
    else globalThis.GPUMapMode = prevMap;
  };
}

function makeSyntheticSceneBin() {
  const buf = new ArrayBuffer(576);
  const hdr = new Uint32Array(buf, 0, 24);
  hdr.set([
    SCENE_BIN_MAGIC, SCENE_BIN_VERSION, 1, 1, 1, 1, 0, 0, 4, 0,
    96, 128, 240, 368, 448, 512, 528, 544, 576, 560, 0, 0, 0, 0,
  ]);
  return new Uint8Array(buf);
}

function makeCameraFloats() {
  const arr = new Float32Array(CAMERA_UNIFORM_FLOATS);
  arr.set([0, 1, 2, 1.0, 0, 0, -1, 8.0, 0.5, 0.5, 0.5, 0], 0);
  arr[12] = 1;
  arr[17] = 1;
  arr[22] = 1;
  arr[27] = 1;
  return arr;
}

function makeMockGpu({ isFallback = false, hasTs = true, compileError = null, failPass = false } = {}) {
  let resolveLost = null;
  const lostPromise = new Promise((r) => {
    resolveLost = r;
  });
  let deviceDestroyed = false;
  let dispatches = 0;
  let querySetsCreated = 0;
  const createdBuffers = [];
  const pixelBytes = new Uint8ClampedArray(8 * 4 * 4);
  pixelBytes.set([12, 34, 56, 255], 0);

  const device = {
    lost: lostPromise,
    queue: {
      writeBuffer() {},
      submit() {
        if (failPass) throw new Error("gpu submit failed");
      },
      async onSubmittedWorkDone() {},
    },
    createShaderModule() {
      return {
        async getCompilationInfo() {
          return {
            messages: compileError ? [{ type: "error", message: compileError }] : [],
          };
        },
      };
    },
    createComputePipeline() {
      return {
        getBindGroupLayout() {
          return { tag: "bgl0" };
        },
      };
    },
    createBuffer(desc) {
      const isQueryRead = desc.size === 16 && (desc.usage & globalThis.GPUBufferUsage.MAP_READ) !== 0;
      const buf = {
        desc,
        destroyed: false,
        async mapAsync() {},
        getMappedRange(off = 0, len) {
          if (isQueryRead) {
            const ts = new BigUint64Array([1_000_000n, 3_500_000n]);
            return ts.buffer;
          }
          return pixelBytes.buffer.slice(off, len ? off + len : undefined);
        },
        unmap() {},
        destroy() {
          this.destroyed = true;
        },
      };
      createdBuffers.push(buf);
      return buf;
    },
    createQuerySet() {
      querySetsCreated += 1;
      return { destroyed: false, destroy() { this.destroyed = true; } };
    },
    createBindGroup(desc) {
      return desc;
    },
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            dispatchWorkgroups() {
              dispatches += 1;
            },
            end() {},
          };
        },
        resolveQuerySet() {},
        copyBufferToBuffer() {},
        finish() {
          return {};
        },
      };
    },
    destroy() {
      deviceDestroyed = true;
      resolveLost({ reason: "destroyed", message: "Device was destroyed" });
    },
  };

  const gpu = {
    async requestAdapter() {
      return {
        info: {
          vendor: isFallback ? "google" : "nvidia",
          architecture: isFallback ? "swiftshader" : "ampere",
          description: isFallback ? "SwiftShader" : "RTX 3060",
          isFallbackAdapter: isFallback,
        },
        features: new Set(hasTs ? ["timestamp-query"] : []),
        async requestDevice() {
          return device;
        },
      };
    },
  };

  return {
    gpu,
    device,
    triggerUnexpectedLoss(msg = "GPU reset") {
      resolveLost({ reason: "unknown", message: msg });
    },
    stats: () => ({
      deviceDestroyed,
      dispatches,
      querySetsCreated,
      buffersDestroyed: createdBuffers.filter((b) => b.destroyed).length,
      buffersCreated: createdBuffers.length,
    }),
  };
}

function makeMockWasmView() {
  const calls = [];
  let steps = 0;
  return {
    calls,
    packTraceScene() {
      calls.push("packTraceScene");
      return makeSyntheticSceneBin();
    },
    traceCamera(w, h) {
      calls.push(`traceCamera:${w}x${h}`);
      return makeCameraFloats();
    },
    photoBegin(w, h) {
      calls.push(`photoBegin:${w}x${h}`);
      steps = 0;
    },
    photoStep(budgetMs) {
      calls.push(`photoStep:${budgetMs}`);
      steps += 0.25;
      return 1;
    },
    photoProgress() {
      return steps;
    },
    photoPixels() {
      const px = new Uint8ClampedArray(8 * 4 * 4);
      px.set([90, 80, 70, 255], 0);
      return px;
    },
  };
}

describe("WebGpuPhotoExecutor and helpers", () => {
  // Verifies loadPathtraceWgsl prefers inline shaderCode and reports HTTP failures on fetch.
  it("loads inline WGSL or fetches shader text and rejects HTTP errors", async () => {
    assert.equal(await loadPathtraceWgsl("@compute fn main() {}", "http://x/s.wgsl", null), "@compute fn main() {}");
    const okText = await loadPathtraceWgsl(null, "http://x/s.wgsl", async () => ({
      ok: true,
      async text() {
        return "// fetched";
      },
    }));
    assert.equal(okText, "// fetched");
    await assert.rejects(
      () => loadPathtraceWgsl(null, "http://x/s.wgsl", async () => ({ ok: false, status: 404 })),
      /404/,
    );
  });

  // Verifies compileComputePipeline surfaces WGSL compilation errors cleanly.
  it("rejects WGSL compilation errors in compileComputePipeline", async () => {
    const restore = installGpuGlobals();
    try {
      const mock = makeMockGpu({ compileError: "unknown identifier foo" });
      await assert.rejects(
        () => compileComputePipeline(mock.device, "bad wgsl"),
        /WGSL compilation error: unknown identifier foo/,
      );
    } finally {
      restore();
    }
  });

  // Verifies destroyGpuResources tolerates throwing destroy methods without aborting cleanup.
  it("cleans up all buffers and query set even when one destroy throws", () => {
    let secondDestroyed = false;
    let queryDestroyed = false;
    destroyGpuResources(
      [
        { destroy() { throw new Error("already destroyed"); } },
        { destroy() { secondDestroyed = true; } },
      ],
      { destroy() { queryDestroyed = true; } },
    );
    assert.equal(secondDestroyed, true);
    assert.equal(queryDestroyed, true);
  });

  // Verifies WebGpuPhotoExecutor runs passes, reads timestamp-query GPU ms, reads pixels, and ignores intentional destroy in device.lost.
  it("runs compute passes with timestamp telemetry and ignores intentional destroy device loss", async () => {
    const restore = installGpuGlobals();
    try {
      const mock = makeMockGpu({ hasTs: true });
      const lostEvents = [];
      const exec = await WebGpuPhotoExecutor.create({
        shaderCode: "@compute fn main() {}",
        gpu: mock.gpu,
        onDeviceLost: (info) => lostEvents.push(info),
      });
      assert.throws(() => exec.beginFrame({ width: 8, height: 4, meta: {} }), /uploadScene/);
      exec.uploadScene(makeSyntheticSceneBin());
      await assert.rejects(() => exec.stepPass(1), /beginFrame/);

      const meta = {
        eye: [0, 1, 2],
        exposureScale: 1,
        fallbackDir: [0, 0, -1],
        ev100: 8,
        sky: [0.5, 0.5, 0.5],
        invVp: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
      };
      exec.beginFrame({ width: 8, height: 4, meta, seed: 7 });
      const tel = await exec.stepPass(2);
      assert.equal(tel.backend, "webgpu");
      assert.equal(tel.passesCompleted, 2);
      assert.equal(tel.hasTimestampQuery, true);
      assert.equal(tel.lastPassGpuMs, 2.5);
      assert.equal(tel.gpuTimeMsTotal, 5.0);

      const px = await exec.readPixels();
      assert.equal(px[0], 12);
      assert.equal(px[1], 34);
      assert.equal(px[2], 56);

      exec.destroy();
      await Promise.resolve();
      assert.equal(exec.lost, false);
      assert.equal(lostEvents.length, 0);
      assert.equal(mock.stats().deviceDestroyed, true);
      assert.equal(mock.stats().buffersDestroyed, mock.stats().buffersCreated);
    } finally {
      restore();
    }
  });

  // Verifies unexpected device loss marks the executor lost and blocks subsequent passes.
  it("marks executor lost on unexpected device loss and invokes callback", async () => {
    const restore = installGpuGlobals();
    try {
      const mock = makeMockGpu({ hasTs: false });
      const lostEvents = [];
      const exec = await WebGpuPhotoExecutor.create({
        shaderCode: "@compute fn main() {}",
        gpu: mock.gpu,
        onDeviceLost: (info) => lostEvents.push(info),
      });
      mock.triggerUnexpectedLoss("driver TDR");
      await Promise.resolve();
      assert.equal(exec.lost, true);
      assert.equal(lostEvents.length, 1);
      assert.match(lostEvents[0].message, /driver TDR/);
      assert.throws(() => exec.uploadScene(makeSyntheticSceneBin()), /driver TDR/);
    } finally {
      restore();
    }
  });
});

describe("createPhotoRendererSession and CPU fallback", () => {
  // Verifies buildCpuTelemetry formats CPU fallback counters and clamps elapsed wall time.
  it("formats CPU telemetry record cleanly in buildCpuTelemetry", () => {
    const tel = buildCpuTelemetry({
      fallbackReason: "Software fallback rejected",
      width: 64,
      height: 40,
      progress: 0.75,
      wallMs: 18,
      cpuStartMs: 100,
      nowMs: 350,
    });
    assert.equal(tel.backend, "cpu");
    assert.equal(tel.passesCompleted, 0.75);
    assert.equal(tel.wallTimeMsTotal, 250);
    assert.equal(tel.lastPassGpuMs, null);
  });

  // Verifies software fallback or missing WebGPU adapters route cleanly to CPU WASM PhotoRenderer.
  it("routes software fallback and missing WebGPU cleanly to CPU PhotoRenderer", async () => {
    const restore = installGpuGlobals();
    try {
      const swMock = makeMockGpu({ isFallback: true });
      const wasmView = makeMockWasmView();
      const reasons = [];
      const session = await createPhotoRendererSession({
        wasmView,
        width: 8,
        height: 4,
        shaderCode: "@compute fn main() {}",
        gpu: swMock.gpu,
        onFallback: (r) => reasons.push(r),
      });
      assert.equal(session.backend, "cpu");
      assert.equal(reasons.length, 1);
      assert.match(session.fallbackReason, /Software fallback/);
      assert.ok(wasmView.calls.includes("photoBegin:8x4"));

      const tel = await session.step({ cpuBudgetMs: 16 });
      assert.equal(tel.backend, "cpu");
      assert.equal(tel.passesCompleted, 0.25);
      const px = await session.readPixels();
      assert.equal(px[0], 90);
      session.destroy();
    } finally {
      restore();
    }
  });

  // Verifies hardware WebGPU session destroys cleanly without firing CPU fallback on intentional close, and falls back on pass failure.
  it("does not trigger CPU fallback on intentional destroy and falls back on GPU pass error", async () => {
    const restore = installGpuGlobals();
    try {
      const okMock = makeMockGpu({ isFallback: false, hasTs: true });
      const view1 = makeMockWasmView();
      let fallbacks1 = 0;
      const s1 = await createPhotoRendererSession({
        wasmView: view1,
        width: 8,
        height: 4,
        shaderCode: "@compute fn main() {}",
        gpu: okMock.gpu,
        onFallback: () => { fallbacks1 += 1; },
      });
      assert.equal(s1.backend, "webgpu");
      s1.destroy();
      await Promise.resolve();
      assert.equal(fallbacks1, 0);
      assert.ok(!view1.calls.some((c) => c.startsWith("photoBegin")));

      const errMock = makeMockGpu({ isFallback: false, failPass: true });
      const view2 = makeMockWasmView();
      const s2 = await createPhotoRendererSession({
        wasmView: view2,
        width: 8,
        height: 4,
        shaderCode: "@compute fn main() {}",
        gpu: errMock.gpu,
      });
      assert.equal(s2.backend, "webgpu");
      const tel = await s2.step({ passes: 1, cpuBudgetMs: 12 });
      assert.equal(s2.backend, "cpu");
      assert.equal(tel.backend, "cpu");
      assert.match(s2.fallbackReason, /gpu submit failed/);
      s2.destroy();
    } finally {
      restore();
    }
  });
});
