import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DoubleBufferedBuffer,
  DoubleBufferedTexture,
  FixedStepDispatcher,
  GPU_SIM_SHADERS,
  GpuSimHost,
  acquireGpuSimContext,
  align4,
  describeSimPath,
  dispatchCount2d,
  exposeSimPath,
  fetchComputeWgsl,
  isSoftwareAdapterInfo,
  parseSimOverride,
  readFloat32Buffer,
  readRgba32fTexture,
  readRgba8Texture,
} from "./gpu-sim.js";
import { gpuBufferUsage, gpuMapReadMode, gpuTextureUsage } from "./gpu-sim-buffers.js";

function makeMockComputeDevice({ hasTimestamp = false, compileErrors = [], readBytes = null, failMap = false } = {}) {
  const ops = [];
  const makeBuffer = (desc) => {
    const raw = readBytes ? readBytes.slice() : new ArrayBuffer(desc.size);
    return {
      kind: "buffer",
      desc,
      mapped: false,
      destroyed: false,
      async mapAsync() {
        if (failMap) throw new Error("map failed");
        this.mapped = true;
      },
      getMappedRange() { return raw; },
      unmap() { this.mapped = false; },
      destroy() { this.destroyed = true; ops.push({ op: "destroyBuffer", label: desc.label }); },
    };
  };
  return {
    ops,
    features: new Set(hasTimestamp ? ["timestamp-query"] : []),
    queue: {
      writeBuffer(buf, offset, data) { ops.push({ op: "writeBuffer", label: buf.desc?.label, offset, bytes: data.byteLength }); },
      writeTexture(dst, data, layout, size) { ops.push({ op: "writeTexture", label: dst.texture.desc?.label, bytes: data.byteLength, layout, size }); },
      submit(cmds) { ops.push({ op: "submit", count: cmds.length }); },
    },
    createBuffer: makeBuffer,
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        width: desc.size[0],
        height: desc.size[1],
        destroyed: false,
        createView() { return { kind: "view", label: desc.label }; },
        destroy() { this.destroyed = true; ops.push({ op: "destroyTexture", label: desc.label }); },
      };
    },
    createShaderModule(desc) {
      ops.push({ op: "shaderModule", label: desc.label });
      return {
        kind: "module",
        desc,
        async getCompilationInfo() { return { messages: compileErrors }; },
      };
    },
    createComputePipeline(desc) {
      ops.push({ op: "computePipeline", label: desc.label, entryPoint: desc.compute.entryPoint });
      return { kind: "pipeline", desc };
    },
    createQuerySet(desc) {
      ops.push({ op: "querySet", desc });
      return { kind: "querySet", destroy() { ops.push({ op: "destroyQuerySet" }); } };
    },
    createCommandEncoder() {
      return {
        beginComputePass(desc) {
          ops.push({ op: "beginComputePass", timed: Boolean(desc?.timestampWrites) });
          return {
            setPipeline() {},
            setBindGroup() {},
            dispatchWorkgroups() {},
            end() { ops.push({ op: "endComputePass" }); },
          };
        },
        copyBufferToBuffer(src, so, dst, dOff, len) { ops.push({ op: "copyBufferToBuffer", len }); },
        copyTextureToBuffer(src, dst, size) { ops.push({ op: "copyTextureToBuffer", bytesPerRow: dst.bytesPerRow, size }); },
        resolveQuerySet(qs, first, count) { ops.push({ op: "resolveQuerySet", first, count }); },
        finish() { return { kind: "cmd" }; },
      };
    },
  };
}

describe("parseSimOverride", () => {
  // Returns auto mode and null resolution when search and hash are empty.
  it("defaults to auto mode without overrides", () => {
    assert.deepEqual(parseSimOverride("", ""), { mode: "auto", resolution: null, compare: false });
  });

  // Forces cpu mode when sim=cpu, gpu=0, webgpu=0, or renderer=webgl2 is set.
  it("selects cpu mode for explicit cpu and webgpu disabled parameters", () => {
    assert.equal(parseSimOverride("?sim=cpu", "").mode, "cpu");
    assert.equal(parseSimOverride("", "#gpu=0").mode, "cpu");
    assert.equal(parseSimOverride("?webgpu=0", "#sim=gpu").mode, "cpu");
    assert.equal(parseSimOverride("?renderer=webgl2", "").mode, "cpu");
  });

  // Forces gpu mode, parses clamped grid resolution, and detects compare flag with hash precedence.
  it("selects gpu mode and parses resolution and compare flags", () => {
    assert.deepEqual(parseSimOverride("?res=256", "#sim=gpu&res=1024&compare=1"), {
      mode: "gpu",
      resolution: 1024,
      compare: true,
    });
    assert.equal(parseSimOverride("?res=8", "").resolution, null);
    assert.equal(parseSimOverride("?res=4096", "").resolution, null);
  });
});

describe("isSoftwareAdapterInfo", () => {
  // Classifies fallback flags and known software rasterizer strings while leaving hardware adapters false.
  it("identifies software fallback adapters and excludes hardware GPUs", () => {
    assert.equal(isSoftwareAdapterInfo(null), false);
    assert.equal(isSoftwareAdapterInfo({ isFallbackAdapter: true }), true);
    assert.equal(isSoftwareAdapterInfo({ vendor: "Google", description: "SwiftShader Subzero" }), true);
    assert.equal(isSoftwareAdapterInfo({ device: "llvmpipe" }), true);
    assert.equal(isSoftwareAdapterInfo({ vendor: "NVIDIA", description: "RTX 4090" }), false);
  });
});

describe("acquireGpuSimContext", () => {
  // Returns cpu backend immediately when URL overrides force CPU execution.
  it("honors cpu URL override without touching navigator gpu", async () => {
    const ctx = await acquireGpuSimContext({ search: "?webgpu=0", hash: "" });
    assert.equal(ctx.backend, "cpu");
    assert.equal(ctx.sharedDevice, false);
    assert.match(ctx.fallbackReason, /URL parameter/);
  });

  // Shares an existing WebGPUExecutor hardware device and falls back to CPU on software adapters in auto mode.
  it("shares hardware executor device and falls back on software executor in auto mode", async () => {
    const hwExec = { backend: "webgpu", device: { id: "hw" }, adapterInfo: { vendor: "Apple", device: "M3" } };
    const hwCtx = await acquireGpuSimContext({ exec: hwExec, search: "", hash: "" });
    assert.equal(hwCtx.backend, "gpu");
    assert.equal(hwCtx.sharedDevice, true);
    assert.equal(hwCtx.device, hwExec.device);

    const swExec = { backend: "webgpu", device: { id: "sw" }, adapterInfo: { description: "SwiftShader" } };
    const swAuto = await acquireGpuSimContext({ exec: swExec, search: "", hash: "" });
    assert.equal(swAuto.backend, "cpu");
    assert.equal(swAuto.software, true);

    const swForced = await acquireGpuSimContext({ exec: swExec, search: "?sim=gpu", hash: "" });
    assert.equal(swForced.backend, "gpu");
    assert.equal(swForced.software, true);
    assert.equal(swForced.sharedDevice, true);
  });

  // Falls back cleanly when WebGPU is missing, adapter is null, or device creation throws.
  it("falls back cleanly when WebGPU or adapter or device initialization fails", async () => {
    const noGpu = await acquireGpuSimContext({ gpu: null, search: "", hash: "" });
    assert.equal(noGpu.backend, "cpu");
    assert.match(noGpu.fallbackReason, /unavailable/);

    const noAdapter = await acquireGpuSimContext({
      gpu: { async requestAdapter() { return null; } },
      search: "",
      hash: "",
    });
    assert.equal(noAdapter.backend, "cpu");
    assert.match(noAdapter.fallbackReason, /No WebGPU adapter/);

    const devErr = await acquireGpuSimContext({
      gpu: {
        async requestAdapter() {
          return {
            info: { vendor: "AMD" },
            features: new Set(["timestamp-query"]),
            async requestDevice() { throw new Error("boom"); },
          };
        },
      },
      search: "",
      hash: "",
    });
    assert.equal(devErr.backend, "cpu");
    assert.match(devErr.fallbackReason, /boom/);
  });

  // Requests fallback adapter and timestamp-query feature when allowFallback is enabled.
  it("acquires standalone GPU device with timestamp-query when fallback is allowed", async () => {
    let requestedFeatures = null;
    const fakeDevice = { id: "standalone" };
    const ctx = await acquireGpuSimContext({
      allowFallback: true,
      search: "",
      hash: "",
      gpu: {
        async requestAdapter(opts) {
          if (!opts.forceFallbackAdapter) return null;
          return {
            info: { description: "SwiftShader", isFallbackAdapter: true },
            features: new Set(["timestamp-query"]),
            async requestDevice(desc) {
              requestedFeatures = desc?.requiredFeatures ?? null;
              return fakeDevice;
            },
          };
        },
      },
    });
    assert.equal(ctx.backend, "gpu");
    assert.equal(ctx.sharedDevice, false);
    assert.equal(ctx.device, fakeDevice);
    assert.deepEqual(requestedFeatures, ["timestamp-query"]);
  });
});

describe("describeSimPath and exposeSimPath", () => {
  // Formats GPU hardware, software, and CPU fallback labels and updates DOM dataset and pill text.
  it("formats path badges and writes body dataset and pill element attributes", () => {
    const gpuDesc = describeSimPath({ backend: "gpu", resolution: "1024²", sharedDevice: true, stepMs: 0.42 });
    assert.match(gpuDesc.label, /WebGPU compute · 1024² · zero-readback · 0\.42 ms\/step/);
    assert.equal(gpuDesc.shortLabel, "GPU · 1024²");

    const pill = { textContent: "", dataset: {}, title: "" };
    const doc = { body: { dataset: {} }, getElementById: (id) => (id === "r-sim-path" ? pill : null) };
    const cpuDesc = exposeSimPath(doc, {
      backend: "cpu",
      resolution: "256²",
      fallbackReason: "WebGPU unavailable",
      stepMs: 3.5,
    });
    assert.equal(cpuDesc.backend, "cpu");
    assert.equal(doc.body.dataset.simBackend, "cpu");
    assert.equal(doc.body.dataset.simResolution, "256²");
    assert.equal(doc.body.dataset.simStepMs, "3.500");
    assert.equal(pill.dataset.backend, "cpu");
    assert.match(pill.textContent, /CPU engine/);
  });
});

describe("gpu-sim-buffers primitives", () => {
  // Verifies align4, dispatchCount2d, usage helpers, DoubleBufferedTexture, DoubleBufferedBuffer, and FixedStepDispatcher.
  it("handles alignment dispatch sizing ping-pong textures buffers and fixed-step accumulation", () => {
    assert.equal(GPU_SIM_SHADERS.ocean, "ocean_fft.wgsl");
    assert.equal(align4(0), 4);
    assert.equal(align4(5), 8);
    assert.equal(align4(16), 16);
    assert.deepEqual(dispatchCount2d(17, 32, 16, 16), [2, 2]);
    assert.deepEqual(dispatchCount2d(0, 0), [1, 1]);
    assert.ok(gpuTextureUsage().STORAGE_BINDING > 0);
    assert.ok(gpuBufferUsage().STORAGE > 0);
    assert.ok(gpuMapReadMode() > 0);

    const dev = makeMockComputeDevice();
    const tex = new DoubleBufferedTexture(dev, { width: 4, height: 4, label: "t" });
    const firstTex = tex.currentTexture;
    tex.upload(new Float32Array(4 * 4 * 4), 16);
    tex.swap();
    assert.notEqual(tex.currentTexture, firstTex);
    assert.equal(tex.nextTexture, firstTex);
    tex.destroy();

    const buf = new DoubleBufferedBuffer(dev, { byteLength: 10, label: "b" });
    assert.equal(buf.byteLength, 12);
    const firstBuf = buf.current;
    buf.upload(new Float32Array([1, 2, 3]));
    buf.swap();
    assert.notEqual(buf.current, firstBuf);
    assert.equal(buf.next, firstBuf);
    buf.destroy();

    const disp = new FixedStepDispatcher({ fixedDt: 0.1, maxSubsteps: 3 });
    const seen = [];
    assert.equal(disp.advance(-1, () => {}), 0);
    assert.equal(disp.advance(0.25, (dt, idx) => seen.push([dt, idx])), 2);
    assert.equal(disp.advance(10.0, (dt, idx) => seen.push([dt, idx])), 3);
    assert.equal(seen.length, 5);
    disp.reset(2.0);
    assert.equal(disp.totalTime, 2.0);
    assert.equal(disp.totalSteps, 0);
  });
});

describe("gpu-sim-readback helpers", () => {
  // Unpads 256-byte row-aligned GPU texture staging buffers and destroys staging buffers even on error.
  it("reads float32 buffers rgba32f and rgba8 textures and cleans up staging buffers", async () => {
    const fbuf = new Float32Array([1.5, -2.25, 3.75, 4.0]).buffer;
    const devF = makeMockComputeDevice({ readBytes: fbuf });
    const outF = await readFloat32Buffer(devF, { kind: "buffer" }, 4);
    assert.deepEqual([...outF], [1.5, -2.25, 3.75, 4.0]);
    assert.ok(devF.ops.some((o) => o.op === "destroyBuffer"));

    // 2x2 rgba32f: rowBytes = 32, bytesPerRow = 256 -> total 512 bytes.
    const raw32 = new ArrayBuffer(512);
    const f32View = new Float32Array(raw32);
    f32View[0] = 10;
    f32View[64] = 20; // row 1 starts at 256 bytes = 64 floats
    const dev32 = makeMockComputeDevice({ readBytes: raw32 });
    const out32 = await readRgba32fTexture(dev32, { kind: "tex" }, 2, 2);
    assert.equal(out32[0], 10);
    assert.equal(out32[8], 20);

    // 2x2 rgba8: rowBytes = 8, bytesPerRow = 256 -> total 512 bytes.
    const raw8 = new ArrayBuffer(512);
    const u8View = new Uint8Array(raw8);
    u8View[0] = 99;
    u8View[256] = 177;
    const dev8 = makeMockComputeDevice({ readBytes: raw8 });
    const out8 = await readRgba8Texture(dev8, { kind: "tex" }, 2, 2);
    assert.equal(out8[0], 99);
    assert.equal(out8[8], 177);

    // Failure path must still destroy staging buffer.
    const devFail = makeMockComputeDevice({ failMap: true });
    await assert.rejects(() => readFloat32Buffer(devFail, { kind: "buffer" }, 4), /map failed/);
    assert.ok(devFail.ops.some((o) => o.op === "destroyBuffer"));
  });
});

describe("fetchComputeWgsl and GpuSimHost", () => {
  // Fetches WGSL text, caches compiled modules and pipelines, hands off external textures, and resolves timestamps.
  it("loads caches shaders pipelines manages external texture handoff and resolves timestamps", async () => {
    const code = await fetchComputeWgsl("ocean_fft.wgsl", {
      baseUrl: "http://127.0.0.1/js/gpu-sim.js",
      fetchImpl: async () => ({ ok: true, text: async () => "@compute fn main() {}" }),
    });
    assert.match(code, /@compute/);
    await assert.rejects(
      () => fetchComputeWgsl("missing.wgsl", { baseUrl: "http://127.0.0.1/js/gpu-sim.js", fetchImpl: async () => ({ ok: false, status: 404 }) }),
      /HTTP 404/,
    );

    assert.throws(() => new GpuSimHost(null), /GPUDevice/);

    const tsBytes = new BigUint64Array([1_000_000n, 3_500_000n]).buffer;
    const dev = makeMockComputeDevice({ hasTimestamp: true, readBytes: tsBytes });
    const host = new GpuSimHost(dev, { shaderSources: { "test.wgsl": "@compute fn cs() {}" } });
    const p1 = await host.getPipeline("test.wgsl", "cs");
    const p2 = await host.getPipeline("test.wgsl", "cs");
    assert.equal(p1, p2);

    const attached = new Map();
    const attachedVols = new Map();
    const exec = {
      backend: "webgpu",
      attachExternalTexture(id, tex) { attached.set(id, tex); },
      detachExternalTexture(id) { attached.delete(id); },
      attachExternalVolume(id, tex, view, w, h, d) { attachedVols.set(id, { tex, view, w, h, d }); },
      detachExternalVolume(id) { attachedVols.delete(id); },
    };
    const rtex = host.createRenderStorageTexture(8, 8);
    assert.equal(host.handOffTexture(exec, 2, rtex), true);
    assert.equal(attached.has(2), true);
    assert.equal(host.handOffTexture({ backend: "webgl2" }, 2, rtex), false);

    const rvol = host.createRenderStorageVolume(8, 12, 8, "s3d-vol", "rgba16float");
    assert.equal(rvol.depth, 8);
    assert.equal(rvol.format, "rgba16float");
    assert.equal(host.handOffVolume(exec, 0, rvol), true);
    assert.equal(host.handOffVolume(exec, 0, rvol), true);
    assert.equal(host.attachedVolumes.size, 1);
    assert.equal(attachedVols.get(0).h, 12);
    assert.equal(host.handOffVolume({ backend: "webgl2" }, 0, rvol), false);

    const enc = dev.createCommandEncoder();
    const { pass, timed } = host.beginTimedComputePass(enc, true);
    assert.equal(timed, true);
    pass.end();
    host.submitEncoder(enc, timed);
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(host.lastGpuStepMs, 2.5);

    host.detachAllFrom(exec);
    assert.equal(attached.has(2), false);
    assert.equal(attachedVols.has(0), false);
    host.destroy();
    assert.ok(dev.ops.some((o) => o.op === "destroyQuerySet"));

    // Shader compilation error rejects loadModule.
    const errDev = makeMockComputeDevice({ compileErrors: [{ type: "error", lineNum: 3, linePos: 1, message: "bad syntax" }] });
    const errHost = new GpuSimHost(errDev, { shaderSources: { "bad.wgsl": "???" } });
    await assert.rejects(() => errHost.loadModule("bad.wgsl"), /bad syntax/);
  });
});
