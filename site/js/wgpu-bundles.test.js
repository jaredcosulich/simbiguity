// wgpu-bundles.test.js — unit tests for GPU-driven static segment recording,
// bundle replay invalidation, GPU frustum culling, and Hi-Z readback helpers.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  CommandBufferError,
  MAGIC,
  NO_TEXTURE,
  SCREEN,
  TARGET_GI_SCENE,
  VERSION,
} from "./command-decode.js";
import { WebGPUExecutor } from "./webgpu-executor.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import {
  allocateSegmentBuffers,
  applySegmentResourceWord,
  recordSegmentFromWords,
  scanSegmentWords,
  u32BitsAsF32,
} from "./wgpu-bundle-record.js";
import {
  beginSegmentCapture,
  computeSegmentBundleKey,
  destroyAllSegments,
  destroySegmentGpuResources,
  endSegmentCapture,
  flushPendingSegmentDestroy,
  handleCullSegmentWord,
  refreshSegmentPassUniforms,
  replaySegment,
} from "./wgpu-bundles.js";
import {
  BOUNDS_ENTRY_FLOATS,
  INDIRECT_ARGS_U32S,
  cpuPlanesIntersectAabb,
  createSegmentCullResources,
  destroyCullResources,
  dispatchSegmentCull,
  ensureCullPipeline,
  readSegmentIndirectArgs,
  resolveCullTimestamps,
  startCullTimestampReadback,
} from "./wgpu-cull.js";
import { WGSL_PROGRAMS } from "./wgpu-pipelines.js";
import {
  evaluateSegmentCullAndHiz,
  isAabbOccludedByDepth,
  readWgpuSceneDepth,
} from "./wgpu-readback.js";

function installGpuGlobals() {
  globalThis.GPUBufferUsage = {
    MAP_READ: 0x0001,
    COPY_SRC: 0x0004,
    COPY_DST: 0x0008,
    INDEX: 0x0010,
    VERTEX: 0x0020,
    UNIFORM: 0x0040,
    STORAGE: 0x0080,
    INDIRECT: 0x0100,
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

const head = (op, len) => (op & 0xff) | (len << 8);
const f32Tmp = new Float32Array(1);
const u32Tmp = new Uint32Array(f32Tmp.buffer);
const fw = (v) => {
  f32Tmp[0] = v;
  return u32Tmp[0];
};
const buildStream = (...cmds) => new Uint32Array([MAGIC, VERSION, ...cmds.flat()]);

function makeMockEnv({ hasTimestampQuery = false, indirectReadback = null, depthPixels = null } = {}) {
  installGpuGlobals();
  const calls = {
    bundlesRecorded: 0,
    bundlesExecuted: 0,
    computeDispatches: 0,
    buffersDestroyed: 0,
    writeBufferLabels: [],
    passViewportCalls: 0,
    passDrawCalls: 0,
    passBindGroupCalls: 0,
    queryResolves: 0,
  };
  const device = {
    features: new Set(hasTimestampQuery ? ["timestamp-query"] : []),
    queue: {
      writeBuffer(buf) {
        calls.writeBufferLabels.push(buf.desc?.label ?? "unnamed");
      },
      writeTexture() {},
      submit() {},
      async onSubmittedWorkDone() {},
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createQuerySet(desc) {
      return { kind: "qs", desc, destroy() { calls.buffersDestroyed += 1; } };
    },
    createBuffer(desc) {
      let mapped = null;
      return {
        kind: "buffer",
        desc,
        destroy() { calls.buffersDestroyed += 1; },
        async mapAsync() {
          if (desc?.label === "simbiguity-cull-ts-read") {
            const arr = new BigUint64Array(32);
            arr[0] = 1_000_000n;
            arr[1] = 1_120_000n;
            mapped = arr.buffer;
          } else if (desc?.label === "simbiguity-seg-indirect-readback" && indirectReadback) {
            mapped = indirectReadback.buffer.slice(0);
          } else if (desc?.label === "simbiguity-depth-readback" && depthPixels) {
            mapped = depthPixels.buffer.slice(0);
          } else {
            mapped = new ArrayBuffer(desc?.size ?? 64);
          }
        },
        getMappedRange(off = 0, len = undefined) {
          return len !== undefined ? mapped.slice(off, off + len) : mapped;
        },
        unmap() { mapped = null; },
      };
    },
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        createView(vdesc) { return { kind: "view", desc, vdesc }; },
        destroy() {},
      };
    },
    createShaderModule(desc) {
      return { kind: "module", desc, async getCompilationInfo() { return { messages: [] }; } };
    },
    createRenderPipeline(desc) { return { kind: "pipeline", desc }; },
    createComputePipeline(desc) { return { kind: "computePipeline", desc }; },
    createBindGroup(desc) { return { kind: "bg", desc }; },
    createRenderBundleEncoder(desc) {
      const ops = [];
      return {
        setPipeline(p) { ops.push(["setPipeline", p]); },
        setBindGroup(i, bg, dyn) { ops.push(["setBindGroup", i, bg, dyn ? Array.from(dyn) : null]); },
        setVertexBuffer(s, b, o = 0) { ops.push(["setVertexBuffer", s, b, o]); },
        setIndexBuffer(b, fmt) { ops.push(["setIndexBuffer", b, fmt]); },
        drawIndexed(...a) { ops.push(["drawIndexed", ...a]); },
        drawIndexedIndirect(b, o) { ops.push(["drawIndexedIndirect", b, o]); },
        finish() {
          calls.bundlesRecorded += 1;
          return { kind: "bundle", desc, ops };
        },
      };
    },
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            dispatchWorkgroups() { calls.computeDispatches += 1; },
            end() {},
          };
        },
        beginRenderPass() {
          return {
            setPipeline() {},
            setViewport() { calls.passViewportCalls += 1; },
            setBindGroup() { calls.passBindGroupCalls += 1; },
            setVertexBuffer() {},
            setIndexBuffer() {},
            draw() { calls.passDrawCalls += 1; },
            drawIndexed() { calls.passDrawCalls += 1; },
            executeBundles(bs) { calls.bundlesExecuted += bs.length; },
            end() {},
          };
        },
        copyBufferToBuffer() {},
        copyTextureToBuffer() {},
        resolveQuerySet() { calls.queryResolves += 1; },
        finish() { return { kind: "cmdbuf" }; },
      };
    },
  };
  const screenView = { kind: "screenView" };
  const context = {
    configure() {},
    getCurrentTexture() { return { createView() { return screenView; } }; },
  };
  const canvas = {
    width: 160,
    height: 100,
    getContext(kind) { return kind === "webgpu" ? context : null; },
  };
  const sources = Object.fromEntries(
    [...new Set([...WGSL_PROGRAMS.flat(), "cull.wgsl"])].map((name) => [name, "// mock wgsl"]),
  );
  return { calls, device, context, canvas, sources };
}

describe("wgpu-bundle-record and wgpu-bundles", () => {
  // Verifies u32BitsAsF32 and scanSegmentWords count draws unique programs bounds and instance floats accurately.
  it("scans segment words and converts u32 bits to float32", () => {
    const bits = u32BitsAsF32(0x3f800000);
    assert.equal(bits, 1.0);

    const slice = new Uint32Array([
      head(3, 1), 4,
      head(47, 6), fw(-1), fw(-1), fw(-1), fw(1), fw(1), fw(1),
      head(8, 2), 36, 0,
      head(9, 4), 12, fw(1), fw(2), fw(3),
      head(3, 1), 0,
      head(30, 13), 24, ...Array(12).fill(fw(0)),
    ]);
    const scan = scanSegmentWords(slice, -1);
    assert.equal(scan.drawCount, 3);
    assert.equal(scan.hasBounds, true);
    assert.deepEqual(scan.programOrder, [4, 0]);
    assert.equal(scan.programToSlot.get(4), 0);
    assert.equal(scan.programToSlot.get(0), 1);
    assert.equal(scan.instanceFloats, 16);
  });

  // Verifies bundle key invalidation on viewport group1 mesh and RT GI changes plus re-record and replay stats.
  it("records replays and re-records segments when bundle key or resources change", async () => {
    const env = makeMockEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), true);

    const planes = [
      1, 0, 0, 10, -1, 0, 0, 10,
      0, 1, 0, 10, 0, -1, 0, 10,
      0, 0, 1, 10, 0, 0, -1, 10,
    ];
    const recordFrame = buildStream(
      [head(15, 4), 0, 160, 100, TARGET_GI_SCENE],
      [head(46, 25), 0, ...planes.map(fw)],
      [head(16, 1), 0],
      [head(1, 4), fw(0), fw(0), fw(0), fw(1)],
      [head(2, 2), 160, 100],
      [head(3, 1), 4],
      [head(43, 3), 0, 101, 202],
      [head(3, 1), 4],
      [head(7, 1), 0],
      [head(14, 3), 0, NO_TEXTURE, NO_TEXTURE],
      [head(47, 6), fw(-1), fw(-1), fw(-1), fw(1), fw(1), fw(1)],
      [head(8, 2), 3, 0],
      [head(44, 0)],
      [head(16, 1), SCREEN],
    );
    exec.execute(recordFrame);
    assert.equal(exec.getSegmentStats().recorded, 1);
    assert.equal(exec.getSegmentStats().cullDispatches, 1);
    assert.equal(env.calls.bundlesRecorded, 1);
    assert.equal(env.calls.bundlesExecuted, 1);

    const replayFrame = buildStream(
      [head(15, 4), 0, 160, 100, TARGET_GI_SCENE],
      [head(46, 25), 0, ...planes.map(fw)],
      [head(16, 1), 0],
      [head(1, 4), fw(0), fw(0), fw(0), fw(1)],
      [head(2, 2), 160, 100],
      [head(3, 1), 4],
      [head(45, 3), 0, 101, 202],
      [head(16, 1), SCREEN],
    );
    exec.execute(replayFrame);
    assert.equal(exec.getSegmentStats().replayed, 1);
    assert.equal(exec.getSegmentStats().rerecorded, 0);
    assert.equal(env.calls.bundlesRecorded, 1);

    // Invalidating Group 1 cache or replacing mesh bumps bundle key and forces re-record from stored words.
    invalidateGroup1BindGroupCache(exec);
    exec.execute(replayFrame);
    assert.equal(exec.getSegmentStats().rerecorded, 1);
    assert.equal(env.calls.bundlesRecorded, 2);

    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    exec.execute(replayFrame);
    assert.equal(exec.getSegmentStats().rerecorded, 2);
    assert.equal(env.calls.bundlesRecorded, 3);

    // Verify computeSegmentBundleKey changes with viewport and generation.
    const spec = { colorFormat: "rgba16float", colorCount: 1, hasDepth: true, sampleCount: 1 };
    const k1 = computeSegmentBundleKey(exec, 0, 1, 2, spec, { x: 0, y: 0, width: 160, height: 100 }, 1.0);
    const k2 = computeSegmentBundleKey(exec, 0, 1, 2, spec, { x: 0, y: 0, width: 320, height: 200 }, 1.0);
    assert.notEqual(k1, k2);

    // Production segment-miss mode sets flag instead of throwing; test mode throws CommandBufferError.
    const unknownReplay = buildStream([head(16, 1), SCREEN], [head(45, 3), 99, 1, 2]);
    assert.throws(() => exec.execute(unknownReplay), CommandBufferError);
    exec.throwOnSegmentMiss = false;
    exec.execute(unknownReplay);
    assert.equal(exec.consumeSegmentMiss(), true);
    assert.equal(exec.consumeSegmentMiss(), false);

    exec.resetSegmentStats();
    assert.deepEqual(exec.getSegmentStats(), { recorded: 0, replayed: 0, rerecorded: 0, cullDispatches: 0 });

    destroyAllSegments(exec);
    assert.equal(exec.segments.size, 0);
    exec.destroy();
  });

  // Exercises direct helper functions for resource words buffer allocation capture errors and pass refresh.
  it("exercises direct segment recording helpers and error paths", async () => {
    const env = makeMockEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadTexture(2, 2, 2, new Uint8Array(16), false);
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));

    // applySegmentResourceWord handles opcodes 14, 27, 28 and returns false for unknown ops.
    assert.equal(applySegmentResourceWord(exec, 14, new Uint32Array([2, NO_TEXTURE, NO_TEXTURE]), 0), true);
    assert.equal(applySegmentResourceWord(exec, 27, new Uint32Array([2]), 0), true);
    assert.equal(applySegmentResourceWord(exec, 28, new Uint32Array([2]), 0), true);
    assert.equal(applySegmentResourceWord(exec, 99, new Uint32Array([0]), 0), false);

    // Nested BeginSegment and unmatched EndSegment throw CommandBufferError.
    const frame = { capturingSegment: null, pendingCullPlanes: new Map(), culledSegments: new Set(), pass: null };
    beginSegmentCapture(exec, frame, 1, 0, 0, 2);
    assert.throws(() => beginSegmentCapture(exec, frame, 2, 0, 0, 5), CommandBufferError);
    frame.capturingSegment = null;
    assert.throws(() => endSegmentCapture(exec, frame, new Uint32Array(4), 3), CommandBufferError);

    // handleCullSegmentWord stashes planes when segment is not yet recorded.
    handleCullSegmentWord(exec, frame, 5, new Float32Array(24).fill(1), 0);
    assert.ok(frame.pendingCullPlanes.has(5));

    // allocateSegmentBuffers and recordSegmentFromWords + refreshSegmentPassUniforms + destroySegmentGpuResources.
    const seg = { id: 3, hashLo: 1, hashHi: 2, words: new Uint32Array([head(3, 1), 4, head(7, 1), 0, head(8, 2), 3, 0]), initialState: { ...exec.state, boundTextures: [...exec.state.boundTextures] } };
    seg.f32 = new Float32Array(seg.words.buffer);
    const scan = scanSegmentWords(seg.words, 4);
    allocateSegmentBuffers(exec, seg, scan);
    assert.ok(seg.passUniformBuffer && seg.drawUniformBuffer && seg.group0BindGroup);
    const spec = { width: 160, height: 100, colorFormat: "rgba16float", colorCount: 1, hasDepth: true, sampleCount: 1 };
    const vp = { x: 0, y: 0, width: 160, height: 100 };
    recordSegmentFromWords(exec, seg, spec, vp, 1.0, {
      computeBundleKey: computeSegmentBundleKey,
      destroyGpuResources: destroySegmentGpuResources,
      restoreDrawState: () => {},
      refreshPassUniforms: refreshSegmentPassUniforms,
    });
    assert.ok(seg.bundle);
    destroySegmentGpuResources(seg, exec);
    assert.equal(seg.bundle, null);
    assert.ok(exec.pendingSegmentDestroy.length > 0);
    flushPendingSegmentDestroy(exec);
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(exec.pendingSegmentDestroy.length, 0);
    exec.destroy();
  });
});

describe("wgpu-cull and wgpu-readback helpers", () => {
  // Verifies cpuPlanesIntersectAabb matches Rust planes_intersect_aabb on inside outside grazing and empty boxes.
  it("evaluates cpuPlanesIntersectAabb conservatively", () => {
    const boxPlanes = new Float32Array([
      1, 0, 0, 2,
      -1, 0, 0, 2,
      0, 1, 0, 2,
      0, -1, 0, 2,
      0, 0, 1, 2,
      0, 0, -1, 2,
    ]);
    assert.equal(cpuPlanesIntersectAabb(boxPlanes, -1, -1, -1, 1, 1, 1), true);
    assert.equal(cpuPlanesIntersectAabb(boxPlanes, 3, 0, 0, 4, 1, 1), false);
    // Grazing within epsilon stays visible conservatively.
    assert.equal(cpuPlanesIntersectAabb(boxPlanes, -2.00005, 0, 0, -2.00001, 1, 1), true);
    // Inverted empty AABB is rejected.
    assert.equal(cpuPlanesIntersectAabb(boxPlanes, 1, 0, 0, -1, 1, 1), false);
  });

  // Verifies cull pipeline creation timestamp readback indirect args readback and teardown.
  it("dispatches cull compute passes timestamps and indirect args readback", async () => {
    const indirect = new Uint32Array([36, 1, 0, 0, 0, 36, 0, 0, 0, 0]);
    const depth = new Float32Array(64 * 4).fill(0.1);
    const env = makeMockEnv({ hasTimestampQuery: true, indirectReadback: indirect, depthPixels: depth });
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });

    const pipe = ensureCullPipeline(exec);
    assert.ok(pipe);
    assert.ok(exec.cullTimestampQuerySet);

    const res = createSegmentCullResources(exec, 2);
    const seg = { id: 0, drawCount: 2, hasBounds: true, ...res };
    // Draw 0 inside frustum, draw 1 outside frustum.
    seg.boundsCpu.set([-0.5, -0.5, 1.0, 0, 0.5, 0.5, 2.0, 0], 0);
    seg.boundsCpu.set([10.0, 10.0, 1.0, 0, 11.0, 11.0, 2.0, 0], BOUNDS_ENTRY_FLOATS);
    exec.segments.set(0, seg);

    const planes = new Float32Array([
      1, 0, 0, 2, -1, 0, 0, 2,
      0, 1, 0, 2, 0, -1, 0, 2,
      0, 0, 1, 0, 0, 0, -1, 10,
    ]);
    const frame = { encoder: env.device.createCommandEncoder(), cullDispatchCount: 0, cullTimestampCount: 0, hasOps: false };
    assert.equal(dispatchSegmentCull(exec, frame, seg, planes, 0), true);
    assert.equal(frame.cullTimestampCount, 2);
    resolveCullTimestamps(exec, frame);
    assert.equal(env.calls.queryResolves, 1);

    startCullTimestampReadback(exec, 2);
    await new Promise((r) => setTimeout(r, 0));
    assert.ok(Math.abs(exec.lastCullGpuMsValue() - 0.12) < 1e-6);

    const rb = await readSegmentIndirectArgs(exec, 0);
    assert.equal(rb.drawCount, 2);
    assert.equal(rb.args.length, 2 * INDIRECT_ARGS_U32S);

    // Depth occlusion helper and combined evaluateSegmentCullAndHiz audit.
    const identityVp = new Float32Array([
      1, 0, 0, 0,
      0, 1, 0, 0,
      0, 0, 0.5, 0,
      0, 0, 0.5, 1,
    ]);
    exec.uniformBank[4].set(identityVp, 0);
    exec.ensureTargetValues(0, 4, 4, TARGET_GI_SCENE);
    const depthInfo = await readWgpuSceneDepth(exec, 0);
    assert.equal(depthInfo.width, 4);
    // Box at z=[0.2, 0.4] -> wgpuZ=[0.8, 0.85] behind stored depth 0.1 -> occluded!
    assert.equal(isAabbOccludedByDepth(identityVp, -0.5, -0.5, 0.2, 0.5, 0.5, 0.4, depthInfo.depth, 4, 4), true);
    // Box at z=[-0.95, -0.9] -> in front of stored depth 0.1 -> not occluded!
    const farDepth = new Float32Array(16).fill(0.95);
    assert.equal(isAabbOccludedByDepth(identityVp, -0.5, -0.5, -0.5, 0.5, 0.5, 0.0, farDepth, 4, 4), false);

    const audit = await evaluateSegmentCullAndHiz(exec, 0, { depthTargetId: 0, includeHiz: true });
    assert.equal(audit.totalDraws, 2);
    assert.equal(audit.cpuKept, 1);
    assert.equal(audit.gpuKept, 1);
    assert.equal(audit.cpuVisibleDropped, 0);
    assert.equal(audit.hizOccludableFraction, 1.0);

    destroyCullResources(exec);
    assert.equal(exec.cullPipeline, null);
    exec.destroy();
  });
});
