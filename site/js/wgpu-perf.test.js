import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  MAGIC,
  NO_TEXTURE,
  SCREEN,
  TARGET_COLOR,
  TARGET_GI_SCENE,
  VERSION,
} from "./command-decode.js";
import { WebGPUExecutor } from "./webgpu-executor.js";
import { buildGroup1BindGroup, invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import {
  dispatchAtlasWord,
  dispatchResourceWord,
} from "./wgpu-dispatch-resources.js";
import { dispatchWgpuWord, scanWgpuFrameStream } from "./wgpu-dispatch.js";
import { recordWgpuDrawStream } from "./wgpu-draw.js";
import {
  activeTargetSpec,
  closePass,
  createWgpuFrameState,
  ensureFrameSlabs,
  flushBeforeMidFrameUpload,
  flushFrameEncoder,
  openPass,
  resetPassEncState,
  resetWgpuFrameState,
} from "./wgpu-frame.js";
import { WGSL_PROGRAMS } from "./wgpu-pipelines.js";
import { DRAW_UNIFORM_STRIDE_BYTES, PASS_UNIFORM_STRIDE_BYTES } from "./wgpu-uniforms.js";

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

function makeInstrumentedWebGpuEnv() {
  installMockGpuGlobals();
  const stats = {
    createBindGroup: 0,
    uniformBytesWritten: 0,
    passUniformBytesWritten: 0,
    drawUniformBytesWritten: 0,
    setPipeline: 0,
    setViewport: 0,
    setBindGroup0: 0,
    setBindGroup1: 0,
    setVertexBuffer: 0,
    setIndexBuffer: 0,
    drawIndexed: 0,
    drawIndexedIndirect: 0,
    draw: 0,
    executeBundles: 0,
    computeDispatches: 0,
    writeBufferCalls: 0,
  };
  const directLog = [];
  const bundleLogs = [];
  const device = {
    features: new Set(),
    queue: {
      writeBuffer(buf, _off, data, _dataOff = 0, size) {
        stats.writeBufferCalls += 1;
        const bytes = size !== undefined
          ? size * (data.BYTES_PER_ELEMENT ?? 1)
          : data.byteLength;
        if (buf.desc?.label === "simbiguity-pass-uniform-slab") {
          stats.passUniformBytesWritten += bytes;
          stats.uniformBytesWritten += bytes;
        } else if (buf.desc?.label === "simbiguity-draw-uniform-slab") {
          stats.drawUniformBytesWritten += bytes;
          stats.uniformBytesWritten += bytes;
        }
      },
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
      return { kind: "module", desc, async getCompilationInfo() { return { messages: [] }; } };
    },
    createRenderPipeline(desc) { return { kind: "pipeline", desc }; },
    createComputePipeline(desc) { return { kind: "computePipeline", desc }; },
    createBindGroup(desc) {
      stats.createBindGroup += 1;
      return { kind: "bg", desc };
    },
    createRenderBundleEncoder(desc) {
      const log = [];
      return {
        setPipeline(p) { log.push(["setPipeline", p.desc?.label ?? p]); },
        setBindGroup(i, bg, dyn, dynOff = 0, dynLen = 0) {
          const offsets = dyn ? Array.from(dyn.slice(dynOff, dynOff + dynLen)) : null;
          log.push(["setBindGroup", i, i === 0 ? "group0" : bg, offsets]);
        },
        setVertexBuffer(slot, buf, off = 0) { log.push(["setVertexBuffer", slot, buf, off]); },
        setIndexBuffer(buf, fmt) { log.push(["setIndexBuffer", buf, fmt]); },
        drawIndexed(count, inst = 1, first = 0, base = 0, firstInst = 0) {
          log.push(["drawIndexed", count, inst, first, base, firstInst]);
        },
        drawIndexedIndirect(buf, off) {
          log.push(["drawIndexedIndirect", buf.desc?.label, off]);
        },
        finish() {
          bundleLogs.push(log);
          return { kind: "bundle", desc, log };
        },
      };
    },
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            dispatchWorkgroups() { stats.computeDispatches += 1; },
            end() {},
          };
        },
        beginRenderPass() {
          return {
            setPipeline(p) {
              stats.setPipeline += 1;
              directLog.push(["setPipeline", p.desc?.label ?? p]);
            },
            setViewport() { stats.setViewport += 1; },
            setBindGroup(i, bg, dyn, dynOff = 0, dynLen = 0) {
              if (i === 0) stats.setBindGroup0 += 1;
              else if (i === 1) stats.setBindGroup1 += 1;
              const offsets = dyn ? Array.from(dyn.slice(dynOff, dynOff + dynLen)) : null;
              directLog.push(["setBindGroup", i, i === 0 ? "group0" : bg, offsets]);
            },
            setVertexBuffer(slot, buf, off = 0) {
              stats.setVertexBuffer += 1;
              directLog.push(["setVertexBuffer", slot, buf, off]);
            },
            setIndexBuffer(buf, fmt) {
              stats.setIndexBuffer += 1;
              directLog.push(["setIndexBuffer", buf, fmt]);
            },
            draw() { stats.draw += 1; },
            drawIndexed(count, inst = 1, first = 0, base = 0, firstInst = 0) {
              stats.drawIndexed += 1;
              directLog.push(["drawIndexed", count, inst, first, base, firstInst]);
            },
            drawIndexedIndirect() { stats.drawIndexedIndirect += 1; },
            executeBundles(bundles) { stats.executeBundles += bundles.length; },
            end() {},
          };
        },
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
    width: 320,
    height: 200,
    getContext(kind) { return kind === "webgpu" ? context : null; },
  };
  const sources = Object.fromEntries(
    [...new Set([...WGSL_PROGRAMS.flat(), "cull.wgsl"])].map((name) => [name, "// mock wgsl"]),
  );
  const resetStats = () => {
    for (const k of Object.keys(stats)) stats[k] = 0;
    directLog.length = 0;
    bundleLogs.length = 0;
  };
  return { stats, directLog, bundleLogs, resetStats, device, context, canvas, sources };
}

function encodeFlagshipLikeFrame({
  drawCount = 2684,
  textureSets = 24,
  width = 320,
  height = 200,
  segmentMode = "none", // "none" | "record" | "replay"
  withBounds = false,
  dynamicDraws = 0,
} = {}) {
  const f32 = new Float32Array(1);
  const u32 = new Uint32Array(f32.buffer);
  const fw = (v) => { f32[0] = v; return u32[0]; };
  const head = (op, len) => (op & 0xff) | (len << 8);
  const words = [MAGIC, VERSION];
  const push = (op, payload) => {
    words.push(head(op, payload.length));
    for (const v of payload) words.push(v);
  };

  push(15, [0, width, height, TARGET_GI_SCENE]);
  push(15, [1, Math.max(1, width >> 1), Math.max(1, height >> 1), TARGET_COLOR]);
  if (segmentMode !== "none" && withBounds) {
    const planes = [
      1, 0, 0, 100, -1, 0, 0, 100,
      0, 1, 0, 100, 0, -1, 0, 100,
      0, 0, 1, 100, 0, 0, -1, 100,
    ];
    push(46, [0, ...planes.map(fw)]);
  }
  push(16, [0]);
  push(1, [fw(0.05), fw(0.05), fw(0.08), fw(1)]);
  push(2, [width, height]);
  push(11, [1, 1]);
  push(25, [0]);
  push(3, [4]);
  // One per-pass u_viewProj + u_eye + u_exposure update.
  push(4, [0, fw(1), 0, 0, 0, 0, fw(1), 0, 0, 0, 0, fw(1), 0, 0, 0, 0, fw(1)]);
  push(5, [5, fw(0), fw(1.6), fw(3.0), fw(1)]);
  push(6, [9, fw(1.2)]);

  if (segmentMode === "record") {
    push(43, [0, 0xdeadbeef, 0x12345678]);
    push(3, [4]);
  }
  if (segmentMode !== "replay") {
    push(7, [0]);
    for (let i = 0; i < drawCount; i++) {
      const texId = i % textureSets;
      if (segmentMode === "record" && withBounds) {
        push(47, [fw(-1), fw(-1), fw(-1), fw(1), fw(1), fw(1)]);
      }
      push(14, [texId, NO_TEXTURE, NO_TEXTURE]);
      // Per-draw u_model (slot 1) and u_color (slot 2) change per draw; pass uniforms stay unchanged.
      push(4, [1, fw(1), 0, 0, 0, 0, fw(1), 0, 0, 0, 0, fw(1), 0, fw(i * 0.01), 0, 0, fw(1)]);
      push(5, [2, fw(0.8), fw(0.6), fw(0.4), fw(1)]);
      push(8, [36, 0]);
    }
    if (segmentMode === "record") push(44, []);
  } else {
    push(45, [0, 0xdeadbeef, 0x12345678]);
  }

  for (let d = 0; d < dynamicDraws; d++) {
    push(3, [4]);
    push(7, [0]);
    push(14, [0, NO_TEXTURE, NO_TEXTURE]);
    push(4, [1, fw(1), 0, 0, 0, 0, fw(1), 0, 0, 0, 0, fw(1), 0, fw(d), 0, 0, fw(1)]);
    push(8, [36, 0]);
  }

  // Fullscreen tonemap pass to screen.
  push(16, [SCREEN]);
  push(1, [fw(0), fw(0), fw(0), fw(1)]);
  push(2, [width, height]);
  push(17, [0, 0, 0]);
  push(17, [1, 1, 0]);
  push(3, [7]);
  push(18, [7]);

  return new Uint32Array(words);
}

describe("WebGPU per-draw overhead acceptance targets", () => {
  // Verifies uniform_bytes_written_per_flagship_frame stays well under 1 MB for 2684 draws via split pass/draw slabs.
  it("uniform_bytes_written_per_flagship_frame", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    for (let t = 0; t < 24; t++) exec.uploadTexture(t, 2, 2, new Uint8Array(16), true);

    const frameWords = encodeFlagshipLikeFrame({ drawCount: 2684, textureSets: 24 });
    env.resetStats();
    exec.execute(frameWords);

    assert.equal(env.stats.drawIndexed, 2684);
    assert.equal(env.stats.draw, 1);
    assert.equal(env.stats.passUniformBytesWritten, 2 * PASS_UNIFORM_STRIDE_BYTES);
    assert.equal(env.stats.drawUniformBytesWritten, 2685 * DRAW_UNIFORM_STRIDE_BYTES);
    assert.ok(
      env.stats.uniformBytesWritten <= 1_000_000,
      `expected uniform bytes <= 1000000, got ${env.stats.uniformBytesWritten}`,
    );
    exec.destroy();
  });

  // Verifies create_bind_group_calls_per_steady_state_frame drops to zero after warmup and invalidates cleanly on resize or upload.
  it("create_bind_group_calls_per_steady_state_frame", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    for (let t = 0; t < 24; t++) exec.uploadTexture(t, 2, 2, new Uint8Array(16), true);

    const frame320 = encodeFlagshipLikeFrame({ drawCount: 2684, textureSets: 24, width: 320, height: 200 });
    env.resetStats();
    exec.execute(frame320);
    // Warmup frame builds Group 0 once + 24 PBR texture sets + 1 tonemap pass bind group.
    assert.equal(env.stats.createBindGroup, 26);

    // Steady-state frames 2 and 3 build zero bind groups (well within the <= 10 acceptance target).
    env.resetStats();
    exec.execute(frame320);
    assert.ok(env.stats.createBindGroup <= 10);
    assert.equal(env.stats.createBindGroup, 0);

    env.resetStats();
    exec.execute(frame320);
    assert.ok(env.stats.createBindGroup <= 10);
    assert.equal(env.stats.createBindGroup, 0);

    // Resizing targets invalidates the Group 1 cache so no stale texture views are ever bound.
    const frame640 = encodeFlagshipLikeFrame({ drawCount: 120, textureSets: 12, width: 640, height: 400 });
    env.resetStats();
    exec.execute(frame640);
    assert.ok(env.stats.createBindGroup > 0);
    env.resetStats();
    exec.execute(frame640);
    assert.equal(env.stats.createBindGroup, 0);

    // Replacing a texture also invalidates the cache.
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), true);
    env.resetStats();
    exec.execute(frame640);
    assert.ok(env.stats.createBindGroup > 0);
    env.resetStats();
    exec.execute(frame640);
    assert.equal(env.stats.createBindGroup, 0);
    exec.destroy();
  });

  // Verifies decode_allocates_no_per_command_objects by checking streaming execution performs zero Float32Array.prototype.slice copies.
  it("decode_allocates_no_per_command_objects", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), true);

    const frameWords = encodeFlagshipLikeFrame({ drawCount: 200, textureSets: 1 });
    exec.execute(frameWords);

    const origSlice = Float32Array.prototype.slice;
    let sliceCalls = 0;
    Float32Array.prototype.slice = function patchedSlice(...args) {
      sliceCalls += 1;
      return origSlice.apply(this, args);
    };
    try {
      exec.execute(frameWords);
    } finally {
      Float32Array.prototype.slice = origSlice;
    }
    assert.equal(sliceCalls, 0);
    exec.destroy();
  });

  // Verifies recordWgpuDrawStream elides repeated setPipeline, setViewport, setVertexBuffer, setIndexBuffer, and setBindGroup calls.
  it("elides redundant pipeline viewport vertex index and group 1 bind calls across identical draws", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), true);

    const frameWords = encodeFlagshipLikeFrame({ drawCount: 50, textureSets: 1 });
    exec.execute(frameWords);

    env.resetStats();
    exec.execute(frameWords);
    // 50 PBR draws + 1 tonemap pass = 2 pipelines, 2 viewports, 1 set of 3 VBOs + 1 IBO, 2 Group 1 binds.
    assert.equal(env.stats.drawIndexed, 50);
    assert.equal(env.stats.setPipeline, 2);
    assert.equal(env.stats.setViewport, 2);
    assert.equal(env.stats.setVertexBuffer, 3);
    assert.equal(env.stats.setIndexBuffer, 1);
    assert.equal(env.stats.setBindGroup1, 2);
    exec.destroy();
  });
});

describe("wgpu-bindgroups wgpu-frame wgpu-draw and word-dispatch helpers", () => {
  // Exercises invalidateGroup1BindGroupCache and buildGroup1BindGroup cache hit and invalidation behavior.
  it("caches group 1 bind groups by view identity and clears them on invalidateGroup1BindGroupCache", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadTexture(1, 2, 2, new Uint8Array(16), true);

    env.resetStats();
    const bgA = buildGroup1BindGroup(exec, 4);
    const bgB = buildGroup1BindGroup(exec, 4);
    assert.equal(bgA, bgB);
    assert.equal(env.stats.createBindGroup, 1);

    invalidateGroup1BindGroupCache(exec);
    invalidateGroup1BindGroupCache(null);
    const bgC = buildGroup1BindGroup(exec, 4);
    assert.notEqual(bgC, bgA);
    assert.equal(env.stats.createBindGroup, 2);
    exec.destroy();
  });

  // Exercises scanWgpuFrameStream, createWgpuFrameState, activeTargetSpec, openPass, closePass, resetPassEncState, flushBeforeMidFrameUpload, dispatchWgpuWord, dispatchResourceWord, dispatchAtlasWord, and recordWgpuDrawStream directly.
  it("exercises wgpu frame draw and word-stream dispatch helpers directly", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));

    const frameWords = encodeFlagshipLikeFrame({ drawCount: 4, textureSets: 1 });
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), true);
    const reqs = scanWgpuFrameStream(exec, frameWords);
    assert.equal(reqs.draws, 5);
    assert.ok(reqs.passSlots >= 2);
    assert.equal(reqs.instanceFloats, 16);

    ensureFrameSlabs(exec, reqs);
    resetWgpuFrameState(exec);
    const frame = createWgpuFrameState(exec);
    const spec = activeTargetSpec(exec, frame);
    assert.equal(spec.width, 320);
    assert.equal(spec.height, 200);

    openPass(exec, frame, [0, 0, 0, 1]);
    assert.ok(frame.pass);
    frame.lastPipeline = { id: "fake" };
    resetPassEncState(frame);
    assert.equal(frame.lastPipeline, null);
    closePass(frame);
    assert.equal(frame.pass, null);

    // Direct word-dispatch for resource, atlas, program, and draw stream helpers.
    const resWords = new Uint32Array([0, 0, 16, 0xffffffff]);
    assert.equal(dispatchResourceWord(exec, frame, 16, resWords, 3, closePass), true);
    assert.equal(dispatchResourceWord(exec, frame, 99, resWords, 3, closePass), false);
    const texWords = new Uint32Array([9, 1, 1, 0, 0xffffffff]);
    const texF32 = new Float32Array(texWords.buffer);
    assert.equal(dispatchAtlasWord(exec, frame, 41, texWords, texF32, 0, 5, flushBeforeMidFrameUpload), true);
    assert.equal(dispatchAtlasWord(exec, frame, 99, texWords, texF32, 0, 5, flushBeforeMidFrameUpload), false);
    assert.ok(exec.textures.has(9));

    const progWords = new Uint32Array([4]);
    dispatchWgpuWord(exec, frame, 3, progWords, new Float32Array(progWords.buffer), 0, 1);
    const meshWords = new Uint32Array([0]);
    dispatchWgpuWord(exec, frame, 7, meshWords, new Float32Array(meshWords.buffer), 0, 1);
    recordWgpuDrawStream(exec, frame, openPass, "draw", 3, 0);
    assert.equal(frame.drawCount, 1);
    flushBeforeMidFrameUpload(exec, frame);
    assert.equal(frame.hasOps, false);
    flushFrameEncoder(exec, frame, false);
    assert.equal(frame.pass, null);
    exec.destroy();
  });
});

function countNormalizedCallLogDiffs(directLog, bundleLog) {
  const normalize = (log) => {
    const seen = new Map();
    const tag = (v) => {
      if (v === null || typeof v !== "object") return v;
      if (Array.isArray(v)) return v.map(tag);
      if (!seen.has(v)) seen.set(v, "obj#" + seen.size);
      return seen.get(v);
    };
    return log.map((entry) => entry.map(tag));
  };
  const normDirect = normalize(directLog);
  const normBundle = normalize(bundleLog);
  let diffs = Math.abs(normDirect.length - normBundle.length);
  for (let i = 0; i < Math.min(normDirect.length, normBundle.length); i++) {
    if (JSON.stringify(normDirect[i]) !== JSON.stringify(normBundle[i])) diffs += 1;
  }
  return diffs;
}

describe("WebGPU GPU-driven static segment acceptance", () => {
  // Required acceptance test segment_replay_call_log_matches_direct_dispatch verifying 0 call-log differences between bundle replay and direct dispatch of the same words.
  it("segment_replay_call_log_matches_direct_dispatch", async () => {
    const envDirect = makeInstrumentedWebGpuEnv();
    const execDirect = await WebGPUExecutor.create(envDirect.canvas, { info: {} }, envDirect.device, { sources: envDirect.sources });
    execDirect.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    for (let t = 0; t < 8; t++) execDirect.uploadTexture(t, 2, 2, new Uint8Array(16), true);

    const envSeg = makeInstrumentedWebGpuEnv();
    const execSeg = await WebGPUExecutor.create(envSeg.canvas, { info: {} }, envSeg.device, { sources: envSeg.sources });
    execSeg.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    for (let t = 0; t < 8; t++) execSeg.uploadTexture(t, 2, 2, new Uint8Array(16), true);

    const directWords = encodeFlagshipLikeFrame({ drawCount: 32, textureSets: 8, segmentMode: "none" });
    envDirect.resetStats();
    execDirect.execute(directWords);
    const tonemapIdx = envDirect.directLog.findIndex((c, idx) => idx > 0 && c[0] === "setPipeline");
    const directSceneLog = envDirect.directLog.slice(0, tonemapIdx);

    const recordWords = encodeFlagshipLikeFrame({ drawCount: 32, textureSets: 8, segmentMode: "record", withBounds: false });
    envSeg.resetStats();
    execSeg.execute(recordWords);
    assert.equal(envSeg.bundleLogs.length, 1);

    const diffs = countNormalizedCallLogDiffs(directSceneLog, envSeg.bundleLogs[0]);
    assert.equal(diffs, 0, "bundle call log must match direct dispatch with 0 differences");

    const replayWords = encodeFlagshipLikeFrame({ drawCount: 32, textureSets: 8, segmentMode: "replay", withBounds: false });
    envSeg.resetStats();
    execSeg.execute(replayWords);
    assert.equal(envSeg.stats.executeBundles, 1);
    execDirect.destroy();
    execSeg.destroy();
  });

  // Target acceptance test flagship_steady_frame_encoder_draw_calls verifying drawIndexed plus setBindGroup on main-thread pass encoder stays at or below 40 per replay frame.
  it("flagship_steady_frame_encoder_draw_calls", async () => {
    const env = makeInstrumentedWebGpuEnv();
    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    for (let t = 0; t < 24; t++) exec.uploadTexture(t, 2, 2, new Uint8Array(16), true);

    // Frame 1: record 2684 static draws + 4 dynamic draws with GPU culling bounds.
    const recordWords = encodeFlagshipLikeFrame({
      drawCount: 2684,
      textureSets: 24,
      segmentMode: "record",
      withBounds: true,
      dynamicDraws: 4,
    });
    exec.execute(recordWords);
    assert.equal(exec.getSegmentStats().recorded, 1);

    // Frame 2: steady-state replay frame.
    const replayWords = encodeFlagshipLikeFrame({
      drawCount: 2684,
      textureSets: 24,
      segmentMode: "replay",
      withBounds: true,
      dynamicDraws: 4,
    });
    env.resetStats();
    exec.execute(replayWords);

    const mainThreadCalls = env.stats.drawIndexed + env.stats.setBindGroup0 + env.stats.setBindGroup1;
    assert.equal(env.stats.executeBundles, 1);
    assert.equal(env.stats.computeDispatches, 1);
    assert.ok(
      mainThreadCalls <= 40,
      `expected drawIndexed + setBindGroup <= 40 on steady replay frame, got ${mainThreadCalls}`,
    );
    exec.destroy();
  });
});
