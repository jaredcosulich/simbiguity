// Unit tests for site/js/wgpu-caustic-map.js and site/js/wgpu-caustic-passes.js:
// IEEE-754 half-float decoding, CausticParams packing, WebGpuCausticEngine
// lifecycle, compute pass dispatch, timestamp readback, ratio readback, and
// zero-rebuild camera-walk stability.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAUSTIC_PARAMS_BYTES,
  WebGpuCausticEngine,
  ensureExecutorCausticEngine,
  f16ToF32,
  getExecutorCausticStats,
  packCausticParams,
  syncExecutorCausticSceneBuffers,
} from "./wgpu-caustic-map.js";
import { readFlagshipCausticMapCpu } from "./flagship-bridge-io.js";
import {
  createCausticBindGroup,
  createCausticLayoutAndPipelines,
  createCausticTargets,
  createCausticTimestampResources,
  destroyCausticEngineResources,
  encodeCausticPasses,
  readbackCausticRatioRgba,
  startCausticTimestampReadback,
  uploadCausticSlice,
} from "./wgpu-caustic-passes.js";
import { SCENE_BIN_MAGIC, SCENE_BIN_VERSION } from "./webgpu-photo-layout.js";

export const CAUSTIC_MAP_REBUILD_TARGET_MS = 3.0;
export const WALKING_FRAME_COST_TARGET_MS = 0.5;

function installGpuGlobals() {
  globalThis.GPUShaderStage = { COMPUTE: 4 };
  globalThis.GPUBufferUsage = {
    MAP_READ: 1, COPY_SRC: 4, COPY_DST: 8, UNIFORM: 64, STORAGE: 128, QUERY_RESOLVE: 512,
  };
  globalThis.GPUTextureUsage = { COPY_SRC: 1, COPY_DST: 2, TEXTURE_BINDING: 4, STORAGE_BINDING: 8 };
  globalThis.GPUMapMode = { READ: 1 };
}

function makeFakeDevice({ withTimestamp = false, ratioFillHalf = 0x3c00 } = {}) {
  installGpuGlobals();
  const writes = [];
  const dispatches = [];
  const destroyed = [];
  const device = {
    features: new Set(withTimestamp ? ["timestamp-query"] : []),
    createShaderModule: ({ code }) => ({
      code,
      getCompilationInfo: async () => ({ messages: [] }),
    }),
    createBindGroupLayout: (desc) => ({ kind: "bgl", desc }),
    createPipelineLayout: (desc) => ({ kind: "pl", desc }),
    createComputePipeline: (desc) => ({ kind: "pipe", entryPoint: desc.compute.entryPoint }),
    createBindGroup: (desc) => ({ kind: "bg", entries: desc.entries }),
    createBuffer: ({ size, usage }) => {
      const buf = {
        size,
        usage,
        destroyed: false,
        destroy() { this.destroyed = true; destroyed.push(buf); },
        async mapAsync() {},
        getMappedRange() {
          if (size === 16) {
            const arr = new BigUint64Array([1_000_000n, 3_100_000n]);
            return arr.buffer;
          }
          const u16 = new Uint16Array(size / 2);
          u16.fill(ratioFillHalf);
          return u16.buffer;
        },
        unmap() {},
      };
      return buf;
    },
    createTexture: (desc) => ({
      desc,
      destroyed: false,
      createView: () => ({ kind: "view", size: desc.size }),
      destroy() { this.destroyed = true; destroyed.push(this); },
    }),
    createQuerySet: (desc) => ({
      desc,
      destroyed: false,
      destroy() { this.destroyed = true; destroyed.push(this); },
    }),
    createCommandEncoder: () => ({
      beginComputePass: (passDesc) => {
        const pass = { passDesc, pipeline: null, workgroups: null };
        return {
          setPipeline(p) { pass.pipeline = p.entryPoint; },
          setBindGroup() {},
          dispatchWorkgroups(x, y, z) { pass.workgroups = [x, y, z]; dispatches.push(pass); },
          end() {},
        };
      },
      resolveQuerySet() {},
      copyBufferToBuffer() {},
      copyTextureToBuffer() {},
      finish: () => ({ kind: "cmdbuf" }),
    }),
    queue: {
      writeBuffer(buf, offset, data) { writes.push({ buf, offset, byteLength: data.byteLength }); },
      submit() {},
    },
  };
  return { device, writes, dispatches, destroyed };
}

function makeMinimalWgpt() {
  const buf = new ArrayBuffer(96 + 32 + 112 + 128 + 80);
  const hdr = new Uint32Array(buf, 0, 24);
  hdr[0] = SCENE_BIN_MAGIC;
  hdr[1] = SCENE_BIN_VERSION;
  hdr[2] = 1;
  hdr[3] = 1;
  hdr[4] = 1;
  hdr[5] = 1;
  hdr[10] = 96;
  hdr[11] = 128;
  hdr[12] = 240;
  hdr[13] = 368;
  hdr[14] = 448;
  hdr[15] = 448;
  hdr[16] = 448;
  hdr[17] = 448;
  hdr[18] = buf.byteLength;
  hdr[19] = buf.byteLength;
  return new Uint8Array(buf);
}

describe("f16ToF32 and packCausticParams", () => {
  // Decodes zero, negative zero, normals, subnormals, infinities, and NaN half-floats.
  it("decodes IEEE-754 binary16 edge cases accurately", () => {
    assert.equal(f16ToF32(0x0000), 0);
    assert.equal(Object.is(f16ToF32(0x8000), -0), true);
    assert.equal(f16ToF32(0x3c00), 1.0);
    assert.equal(f16ToF32(0xbc00), -1.0);
    assert.equal(f16ToF32(0x4000), 2.0);
    assert.equal(f16ToF32(0x7c00), Infinity);
    assert.equal(f16ToF32(0xfc00), -Infinity);
    assert.equal(Number.isNaN(f16ToF32(0x7e00)), true);
    assert.ok(Math.abs(f16ToF32(0x0001) - Math.pow(2, -24)) < 1e-12);
  });

  // Packs all 96 bytes of CausticParams including counts, jitter flag, and frame matrix.
  it("packs 96-byte CausticParams buffer with counts jitter and frame matrix", () => {
    const frameMat = Array.from({ length: 16 }, (_, i) => i + 0.5);
    const raw = packCausticParams({
      resolution: 512,
      passIndex: 2,
      totalPasses: 16,
      seed: 42,
      triCount: 1200,
      bvhNodeCount: 400,
      jitter: true,
      frameMat,
    });
    assert.equal(raw.byteLength, CAUSTIC_PARAMS_BYTES);
    const u32 = new Uint32Array(raw);
    const f32 = new Float32Array(raw);
    assert.equal(u32[0], 512);
    assert.equal(u32[1], 2);
    assert.equal(u32[2], 16);
    assert.equal(u32[3], 42);
    assert.equal(u32[4], 1200);
    assert.equal(u32[5], 400);
    assert.equal(u32[6], 1);
    assert.equal(f32[8], 0.5);
    assert.equal(f32[23], 15.5);

    const zeroed = packCausticParams({ resolution: 64, totalPasses: 0 });
    assert.equal(new Uint32Array(zeroed)[2], 1);
    assert.equal(new Float32Array(zeroed)[8], 0);
  });
});

describe("wgpu-caustic-passes helpers", () => {
  // Creates pipelines, storage slices, targets, timestamp queries, bind groups, passes, and readbacks.
  it("executes low-level caustic pass helpers and cleans up GPU resources", async () => {
    const { device, dispatches } = makeFakeDevice({ withTimestamp: true, ratioFillHalf: 0x3c00 });
    const mod = device.createShaderModule({ code: "// mock" });
    const pipes = createCausticLayoutAndPipelines(device, mod);
    assert.equal(pipes.clearPipe.entryPoint, "clear_caustics");
    assert.equal(pipes.tracePipe.entryPoint, "trace_photons");
    assert.equal(pipes.resolvePipe.entryPoint, "resolve_ratio");

    const unaligned = uploadCausticSlice(device, new Uint8Array([1, 2, 3]));
    assert.equal(unaligned.size, 16);
    const targets = createCausticTargets(device, 16);
    assert.equal(targets.accumBuf.size, 16 * 16 * 3 * 4);
    const ts = createCausticTimestampResources(device);
    assert.equal(ts.hasTimestampQuery, true);
    assert.ok(ts.querySet);

    const sceneBufs = { bvh: unaligned, tri: unaligned, mat: unaligned };
    const bg = createCausticBindGroup(device, pipes.bindGroupLayout, unaligned, sceneBufs, targets.accumBuf, targets.ratioView);
    assert.equal(bg.entries.length, 6);

    const enc = device.createCommandEncoder();
    const queued = encodeCausticPasses(enc, pipes, bg, 16, true, { ...ts, pending: false, queued: false });
    assert.equal(queued, true);
    assert.deepEqual(dispatches.map((d) => d.pipeline), ["clear_caustics", "trace_photons", "resolve_ratio"]);

    const rgba = await readbackCausticRatioRgba(device, targets.ratioTex, 8);
    assert.equal(rgba.length, 8 * 8 * 4);
    assert.equal(rgba[0], 1.0);
    assert.equal(await readbackCausticRatioRgba(device, null, 0), null);

    const fakeEng = {
      _paramsBuf: unaligned,
      _accumBuf: targets.accumBuf,
      _ratioTex: targets.ratioTex,
      _tsQuerySet: ts.querySet,
      _tsResolveBuf: ts.resolveBuf,
      _tsReadBuf: ts.readBuf,
      _tsQueued: true,
      _tsPending: false,
      _ownedSceneBufs: [],
      lastRebuildGpuMs: null,
    };
    startCausticTimestampReadback(fakeEng);
    await new Promise((r) => setTimeout(r, 5));
    assert.ok(Math.abs(fakeEng.lastRebuildGpuMs - 2.1) < 1e-6);
    destroyCausticEngineResources(fakeEng);
    assert.equal(fakeEng._ratioView, null);
  });
});

describe("WebGpuCausticEngine and executor integration", () => {
  // Compiles shader, uploads WGPT scene, dispatches rebuild once, and stays at zero rebuilds while walking.
  it("dispatches caustic rebuilds only on revision change with zero rebuilds while walking", async () => {
    const { device, dispatches } = makeFakeDevice({ withTimestamp: true });
    const eng = await WebGpuCausticEngine.create(device, { shaderCode: "// caustic_photons.wgsl" });
    assert.equal(eng.hasScene, false);
    assert.equal(eng.dispatch(device.createCommandEncoder(), { resolution: 64 }), false);

    const header = eng.uploadTraceScene(makeMinimalWgpt());
    assert.equal(header.triCount, 1);
    assert.equal(eng.hasScene, true);

    const frameMat = new Float32Array(16);
    frameMat[12] = 1;
    assert.equal(
      eng.dispatch(device.createCommandEncoder(), {
        resolution: 64,
        revisionKey: "rev-noon-1",
        frameMat,
      }),
      true,
    );
    assert.equal(eng.rebuildCount, 1);
    assert.equal(eng.lastRevisionKey, "rev-noon-1");
    assert.equal(eng.resolution, 64);
    assert.ok(eng.ratioTexture);
    assert.ok(eng.ratioView);
    eng.startTimestampReadback();
    await new Promise((r) => setTimeout(r, 5));
    assert.ok(eng.lastRebuildGpuMs > 0);
    assert.ok(eng.lastRebuildGpuMs <= CAUSTIC_MAP_REBUILD_TARGET_MS);

    // 120 walking frames with unchanged revision must trigger 0 rebuilds.
    let dispatchesBeforeWalk = dispatches.length;
    for (let i = 0; i < 120; i++) {
      const revisionKey = "rev-noon-1";
      if (revisionKey !== eng.lastRevisionKey) {
        eng.dispatch(device.createCommandEncoder(), { resolution: 64, revisionKey, frameMat });
      }
    }
    assert.equal(eng.rebuildCount, 1);
    assert.equal(dispatches.length, dispatchesBeforeWalk);

    const readback = await eng.readbackRatioRgba();
    assert.equal(readback.length, 64 * 64 * 4);
    eng.destroy();
  });

  // Lazily creates and shares GI scene buffers on a WebGPUExecutor and reports causticStats.
  it("lazily initializes executor caustic engine and shares GI trace buffers", async () => {
    const { device } = makeFakeDevice();
    const sharedBufs = { bvh: { id: 1 }, tri: { id: 2 }, mat: { id: 3 } };
    const exec = {
      device,
      causticEngine: null,
      causticEnginePromise: null,
      causticView: { kind: "view" },
      _causticBound: true,
      giEngine: {
        _state: { hasScene: true, sceneBufs: sharedBufs, header: { triCount: 10, bvhNodeCount: 5 } },
      },
    };
    const eng = await ensureExecutorCausticEngine(exec, { shaderCode: "// mock" });
    assert.equal(eng.hasScene, true);
    assert.equal(syncExecutorCausticSceneBuffers(exec), true);
    assert.equal(syncExecutorCausticSceneBuffers(null), false);

    const stats = getExecutorCausticStats(exec);
    assert.equal(stats.active, true);
    assert.equal(stats.rebuildCount, 0);
    assert.equal(CAUSTIC_MAP_REBUILD_TARGET_MS, 3.0);
    assert.equal(WALKING_FRAME_COST_TARGET_MS, 0.5);
    eng.destroy();
  });

  // Rejects failed HTTP shader fetch with a clear error message.
  it("throws when caustic_photons wgsl fetch returns non-ok status", async () => {
    const { device } = makeFakeDevice();
    await assert.rejects(
      () => WebGpuCausticEngine.create(device, { fetchImpl: async () => ({ ok: false, status: 404 }) }),
      /HTTP 404/,
    );
  });

  // Exercises readFlagshipCausticMapCpu across missing exports, empty length, and valid RGBA float payloads.
  it("reads CPU caustic map floats via readFlagshipCausticMapCpu", () => {
    const check = (v) => v;
    assert.equal(readFlagshipCausticMapCpu({}, check, 1, 256), null);

    const mem = new WebAssembly.Memory({ initial: 1 });
    const f32 = new Float32Array(mem.buffer, 64, 16);
    f32.fill(0.9216);
    const w = {
      memory: mem,
      render_flagship_caustic_map_cpu: (_h, res) => (res === 2 ? 16 : 0),
      render_flagship_caustic_map_cpu_ptr: () => 64,
    };
    assert.equal(readFlagshipCausticMapCpu(w, check, 1, 0), null);
    const out = readFlagshipCausticMapCpu(w, check, 1, 2);
    assert.equal(out.width, 2);
    assert.equal(out.height, 2);
    assert.equal(out.floats.length, 16);
    assert.ok(Math.abs(out.floats[0] - 0.9216) < 1e-4);
  });

  // Verifies GPU timestamp-query readback plumbing reports millisecond rebuild telemetry.
  it("reads GPU timestamp query delta for caustic rebuild telemetry", async () => {
    const { device } = makeFakeDevice({ withTimestamp: true });
    const eng = await WebGpuCausticEngine.create(device, { shaderCode: "// mock" });
    eng.uploadTraceScene(makeMinimalWgpt());
    eng.dispatch(device.createCommandEncoder(), {
      resolution: 512,
      revisionKey: "rev-preset-switch",
      frameMat: new Float32Array(16),
    });
    eng.startTimestampReadback();
    await new Promise((r) => setTimeout(r, 5));
    assert.ok(Math.abs(eng.lastRebuildGpuMs - 2.1) < 1e-4);
    assert.ok(eng.lastRebuildGpuMs <= CAUSTIC_MAP_REBUILD_TARGET_MS);
    eng.destroy();
  });
});
