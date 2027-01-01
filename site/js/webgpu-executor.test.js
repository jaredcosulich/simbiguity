import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  CommandBufferError,
  MAGIC,
  NO_TEXTURE,
  SCREEN,
  TARGET_COLOR,
  TARGET_GI_SCENE,
  TARGET_SCENE,
  TARGET_SHADOW,
  TARGET_SHADOW_CUBE,
  UNIFORMS,
  VERSION,
} from "./command-decode.js";
import { PASS_PROGRAMS, PROGRAMS } from "./webgl2-executor.js";
import { drawOrExplainPaced } from "../demos/camera/unsupported.js";
import {
  PROGRAM_LAYOUT_FAMILY,
  WGPU_PASS_PROGRAMS,
  WGSL_PROGRAMS,
  buildPipelineKey,
  createPipelineLayouts,
  getOrCompileModule,
  getOrCreatePipeline,
  vertexBuffersForKind,
} from "./wgpu-pipelines.js";
import {
  createNeutralResources,
  createSharedSamplers,
  createWgpuCompressedTexture,
  createWgpuMesh,
  createWgpuMipChainTexture,
  createWgpuTarget,
  createWgpuTexture,
  deleteWgpuTarget,
  destroyWgpuMesh,
  replaceWgpuMesh,
  updateWgpuMesh,
  updateWgpuMeshWear,
  uploadWgpuFloat2d,
  uploadWgpuFloat2dArray,
  uploadWgpuGradingLut3d,
  uploadWgpuHalfFloat2d,
  uploadWgpuPacked2d,
  uploadWgpuVolume,
  wgpuCompressedFormat,
} from "./wgpu-resources.js";
import {
  attachExecutorExternalTexture,
  attachExecutorExternalVolume,
  detachExecutorExternalTexture,
  detachExecutorExternalVolume,
  ensureExecutorScreenDepth,
  ensureExecutorTarget,
  installWgpuExecutorMethods,
  startExecutorTimestampReadback,
} from "./wgpu-executor-methods.js";
import { buildGroup1BindGroup } from "./wgpu-bindgroups.js";
import { recordWgpuDraw } from "./wgpu-draw.js";
import { SLOT_LAYOUT, writeUniformVec4 } from "./wgpu-uniforms.js";
import {
  computeWgpuViewport,
  countFrameRequirements,
  dispatchWgpuCommand,
  ensureFrameSlabs,
  flushFrameEncoder,
  resetWgpuFrameState,
} from "./wgpu-dispatch.js";
import {
  dispatchAtlasUpload,
  dispatchResourceCommand,
  requireUploadedTexture,
} from "./wgpu-dispatch-resources.js";
import { destroyExecutorResources, initExecutorResources } from "./wgpu-lifecycle.js";
import { createWgpuFramePacer } from "./wgpu-pace.js";
import {
  allocateWgpuStreamedSlot,
  allocateWgpuStreamedTexture,
  releaseWgpuStreamedSlot,
  writeWgpuStreamedLevel,
  writeWgpuStreamedSlot,
} from "./wgpu-streamed-texture.js";
import { WebGPUExecutor, loadWgslSources } from "./webgpu-executor.js";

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

function makeMockWebGpuEnv() {
  installMockGpuGlobals();
  const log = [];
  const device = {
    features: new Set(),
    queue: {
      writeBuffer(buf, off, data) { log.push({ op: "writeBuffer", buf, off, len: data.byteLength }); },
      writeTexture(dst, data, layout, size) { log.push({ op: "writeTexture", dst, size }); },
      submit(cmds) { log.push({ op: "submit", count: cmds.length }); },
      async onSubmittedWorkDone() {},
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createBuffer(desc) { return { kind: "buffer", desc, destroy() { log.push({ op: "destroyBuffer", label: desc.label }); } }; },
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        createView(vdesc) { return { kind: "view", desc, vdesc }; },
        destroy() { log.push({ op: "destroyTexture", format: desc.format }); },
      };
    },
    createShaderModule(desc) {
      log.push({ op: "shaderModule", label: desc.label });
      return {
        kind: "module",
        desc,
        async getCompilationInfo() { return { messages: [] }; },
      };
    },
    createRenderPipeline(desc) {
      log.push({ op: "pipeline", label: desc.label, targets: desc.fragment.targets.length, cull: desc.primitive.cullMode });
      return { kind: "pipeline", desc };
    },
    createBindGroup(desc) { return { kind: "bg", desc }; },
    createCommandEncoder() {
      return {
        beginRenderPass(desc) {
          log.push({
            op: "beginPass",
            loadOp: desc.colorAttachments[0].loadOp,
            depthLoadOp: desc.depthStencilAttachment?.depthLoadOp ?? null,
            attachments: desc.colorAttachments.length,
          });
          return {
            setPipeline(p) { log.push({ op: "setPipeline", label: p.desc.label }); },
            setViewport(x, y, w, h) { log.push({ op: "setViewport", x, y, w, h }); },
            setBindGroup(i, bg, dyn) { log.push({ op: "setBindGroup", i, dyn }); },
            setVertexBuffer(s, b, o = 0) { log.push({ op: "setVertexBuffer", s, o }); },
            setIndexBuffer(b, fmt) { log.push({ op: "setIndexBuffer", fmt }); },
            draw(v) { log.push({ op: "draw", v }); },
            drawIndexed(c, i, f) { log.push({ op: "drawIndexed", c, i, f }); },
            end() { log.push({ op: "endPass" }); },
          };
        },
        finish() { return { kind: "cmdbuf" }; },
      };
    },
  };
  const context = {
    configured: null,
    configure(cfg) { this.configured = cfg; },
    getCurrentTexture() { return { createView() { return { kind: "screenView" }; } }; },
  };
  const canvas = {
    width: 320,
    height: 200,
    getContext(kind) { return kind === "webgpu" ? context : null; },
  };
  const sources = Object.fromEntries(
    [...new Set(WGSL_PROGRAMS.flat())].map((name) => [name, "// mock wgsl"]),
  );
  return { log, device, context, canvas, sources };
}

function encodeCommands(cmds) {
  const words = [MAGIC, VERSION];
  const f32 = new Float32Array(1);
  const u32 = new Uint32Array(f32.buffer);
  const fword = (v) => { f32[0] = v; return u32[0]; };
  for (const [op, payload] of cmds) {
    words.push((op & 0xff) | (payload.length << 8));
    for (const w of payload) words.push(typeof w === "number" ? w : fword(w.f));
  }
  return new Uint32Array(words);
}

describe("WebGPU program registry and pipeline helpers", () => {
  // Verifies WGSL_PROGRAMS mirrors every WebGL2 PROGRAMS slot and pass set 1-to-1.
  it("matches all 35 WebGL2 program ids layout families and fullscreen pass set", () => {
    assert.equal(PROGRAMS.length, 35);
    assert.equal(WGSL_PROGRAMS.length, PROGRAMS.length);
    assert.equal(PROGRAM_LAYOUT_FAMILY.length, PROGRAMS.length);
    assert.deepEqual(
      [...WGPU_PASS_PROGRAMS].sort((a, b) => a - b),
      [...PASS_PROGRAMS].sort((a, b) => a - b),
    );
    assert.deepEqual(
      [...WGPU_PASS_PROGRAMS].sort((a, b) => a - b),
      [5, 6, 7, 9, 10, 11, 14, 15, 17, 18, 19, 20, 26, 27, 32, 33, 34],
    );
    assert.equal(WGPU_PASS_PROGRAMS.has(5), true);
    assert.equal(WGPU_PASS_PROGRAMS.has(7), true);
    assert.equal(WGPU_PASS_PROGRAMS.has(4), false);
    assert.equal(vertexBuffersForKind("fullscreen").length, 0);
    assert.equal(vertexBuffersForKind("mesh").length, 4);
    assert.equal(vertexBuffersForKind("instanced_xform").length, 3);
    assert.notEqual(
      buildPipelineKey(4, "rgba16float", 4, true, 0, true, true, 0),
      buildPipelineKey(4, "rgba16float", 4, true, 1, true, false, 2),
    );
  });

  // Verifies computeWgpuViewport flips OpenGL bottom-left Y coordinates to WebGPU top-left Y.
  it("flips OpenGL viewport Y to WebGPU top-left coordinates", () => {
    assert.deepEqual(
      computeWgpuViewport({ x: 0, y: 0, width: 512, height: 512 }, 1024, 1024),
      { x: 0, y: 512, width: 512, height: 512 },
    );
    assert.deepEqual(
      computeWgpuViewport({ x: 512, y: 512, width: 512, height: 512 }, 1024, 1024),
      { x: 512, y: 0, width: 512, height: 512 },
    );
    assert.deepEqual(
      countFrameRequirements([{ op: "draw" }, { op: "instanced", offsets: new Float32Array(6) }, { op: "pass" }]),
      { draws: 3, instanceFloats: 16 },
    );
  });
});

describe("WebGPUExecutor command replay", () => {
  // Verifies WebGPUExecutor uploads meshes, textures, volumes, creates targets, and replays a multi-pass frame.
  it("replays shadow scene and fullscreen tonemap commands onto mock WebGPU device", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    assert.equal(exec.backend, "webgpu");
    assert.equal(exec.supportsHdr, true);
    assert.equal(exec.hasMesh(0), false);
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    assert.equal(exec.hasMesh(0), true);
    exec.uploadTexture(1, 2, 2, new Uint8Array(16), true);
    exec.uploadVolume(2, 2, 2, 2, new Uint8Array(8), false);
    assert.equal(exec.lastGpuMs(), null);

    const words = encodeCommands([
      [15, [0, 320, 200, TARGET_GI_SCENE]],
      [15, [1, 128, 128, TARGET_SHADOW]],
      [15, [2, 64, 64, TARGET_SHADOW_CUBE]],
      [15, [3, 160, 100, TARGET_COLOR]],
      [15, [4, 320, 200, TARGET_SCENE]],
      [37, [1, 0]],
      [1, [{ f: 1e30 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [2, [128, 128]],
      [3, [8]],
      [7, [0]],
      [8, [3, 0]],
      [19, [2, 2]],
      [1, [{ f: 1e30 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [16, [0]],
      [1, [{ f: 0.1 }, { f: 0.2 }, { f: 0.3 }, { f: 1 }]],
      [2, [320, 200]],
      [11, [1, 1]],
      [25, [0]],
      [3, [4]],
      [14, [1, NO_TEXTURE, NO_TEXTURE]],
      [20, [0, 1]],
      [20, [1, 2]],
      [7, [0]],
      [8, [3, 0]],
      [16, [SCREEN]],
      [1, [{ f: 0 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [17, [0, 0, 0]],
      [17, [1, 3, 0]],
      [3, [7]],
      [18, [7]],
    ]);
    exec.execute(words);
    assert.ok(env.log.some((e) => e.op === "drawIndexed" && e.c === 3));
    assert.ok(env.log.some((e) => e.op === "draw" && e.v === 3));
    assert.ok(env.log.some((e) => e.op === "submit"));
    const done = await exec.executePaced(words);
    assert.equal(done, true);
    exec.destroy();
  });

  // Verifies WebGPUExecutor rejects invalid meshes, targets, and mismatched fullscreen pass ids with CommandBufferError.
  it("throws CommandBufferError on missing mesh target or mismatched pass id", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    assert.throws(() => exec.execute(encodeCommands([[7, [99]]])), CommandBufferError);
    assert.throws(() => exec.execute(encodeCommands([[16, [77]]])), CommandBufferError);
    assert.throws(() => exec.execute(encodeCommands([[3, [4]], [18, [7]]])), CommandBufferError);
    assert.throws(() => exec.execute(encodeCommands([[3, [4]], [18, [4]]])), CommandBufferError);
    exec.destroy();
  });

  // Verifies all exported WebGPU resource, pipeline, bind-group, dispatch, and shader-loader helpers directly.
  it("exercises direct resource pipeline bindgroup dispatch and shader loader helpers", async () => {
    const env = makeMockWebGpuEnv();
    const fetched = await loadWgslSources({
      shaderBaseUrl: "http://127.0.0.1/js/webgpu-executor.js",
      fetchImpl: async () => ({ ok: true, text: async () => "// wgsl" }),
    });
    assert.equal(Object.keys(fetched).length, new Set([...WGSL_PROGRAMS.flat(), "cull.wgsl"]).size);

    const samplers = createSharedSamplers(env.device);
    const layouts = createPipelineLayouts(env.device);
    const neutral = createNeutralResources(env.device);
    assert.ok(samplers.linearRepeat && layouts.group0Layout && neutral.shadowArray);

    const mesh = createWgpuMesh(env.device, new Float32Array(18), new Uint32Array([0, 1, 2]));
    assert.equal(updateWgpuMesh(env.device, mesh, new Float32Array(18)), true);
    assert.equal(updateWgpuMesh(env.device, mesh, new Float32Array(6)), false);
    destroyWgpuMesh(mesh);

    const tex = createWgpuTexture(env.device, 2, 2, new Uint8Array(16), false);
    const vol = uploadWgpuVolume(env.device, 2, 2, 2, new Uint8Array(8));
    const f2d = uploadWgpuFloat2d(env.device, 2, 2, new Float32Array(16));
    const f2da = uploadWgpuFloat2dArray(env.device, 2, 2, 2, new Float32Array(32));
    const p2d = uploadWgpuPacked2d(env.device, 2, 2, new Uint32Array(4));
    const lut = uploadWgpuGradingLut3d(env.device, 2, new Uint32Array(8));
    const tgt = createWgpuTarget(env.device, 16, 16, TARGET_GI_SCENE);
    assert.ok(tex.view && vol.view && f2d.view && f2da.view && p2d.view && lut.view && tgt.attachments.length === 5);
    deleteWgpuTarget(tgt);

    const exec = await WebGPUExecutor.create(env.canvas, { info: {} }, env.device, { sources: env.sources });
    const mod = getOrCompileModule(env.device, exec.modules, exec.sources, "pbr.wgsl");
    assert.ok(mod);
    const pipe = getOrCreatePipeline(
      exec,
      4,
      { colorFormat: "rgba16float", colorCount: 4, hasDepth: true },
      exec.state,
    );
    assert.ok(pipe);
    const shadowPipe = getOrCreatePipeline(
      exec,
      8,
      { colorFormat: "r32float", colorCount: 1, hasDepth: true },
      { ...exec.state, cullMode: 0, boundTarget: { array: true } },
    );
    assert.equal(shadowPipe.desc.primitive.cullMode, "none");
    const thickPipe = getOrCreatePipeline(
      exec,
      8,
      { colorFormat: "r16float", colorCount: 1, hasDepth: true },
      { ...exec.state, cullMode: 1, boundTarget: { array: false, cube: false } },
    );
    assert.equal(thickPipe.desc.primitive.cullMode, "front");
    assert.ok(buildGroup1BindGroup(exec, 4));
    assert.equal(buildGroup1BindGroup(exec, 0), null);

    ensureFrameSlabs(exec, { draws: 2, instanceFloats: 16 });
    resetWgpuFrameState(exec);
    const frame = {
      encoder: env.device.createCommandEncoder(),
      pass: null,
      passSpec: null,
      screenView: null,
      drawCount: 0,
      instanceFloatCursor: 0,
      hasOps: false,
      timestampWritten: false,
    };
    dispatchWgpuCommand(exec, frame, { op: "program", id: 7 });
    exec.giEngine = { probeSeeded: true };
    const probeTexels = new Float32Array(16).fill(1.0);
    dispatchWgpuCommand(exec, frame, { op: "probes", width: 2, height: 2, texels: probeTexels });
    assert.equal(exec.giEngine.probeSeeded, false);
    exec.giEngine.probeSeeded = true;
    dispatchWgpuCommand(exec, frame, { op: "probes", width: 2, height: 2, texels: probeTexels });
    assert.equal(exec.giEngine.probeSeeded, true);
    const changedProbes = new Float32Array(16).fill(2.0);
    dispatchWgpuCommand(exec, frame, { op: "probes", width: 2, height: 2, texels: changedProbes });
    assert.equal(exec.giEngine.probeSeeded, false);
    exec.giEngine = null;
    recordWgpuDraw(
      exec,
      frame,
      () => {
        frame.pass = frame.encoder.beginRenderPass({ colorAttachments: [{ view: {}, loadOp: "load", storeOp: "store" }] });
        frame.passSpec = { width: 320, height: 200, colorFormat: "bgra8unorm", colorCount: 1, hasDepth: true };
      },
      "pass",
      { op: "pass", id: 7 },
    );
    let submitFlushOrder = [];
    const origSubmit = env.device.queue.submit.bind(env.device.queue);
    env.device.queue.submit = (cmds) => {
      submitFlushOrder = submitFlushOrder.concat(["submit"]);
      return origSubmit(cmds);
    };
    exec.giEngine = {
      flushPendingDestroy() {
        submitFlushOrder = submitFlushOrder.concat(["flushPendingDestroy"]);
        return Promise.resolve(0);
      },
    };
    flushFrameEncoder(exec, frame, false);
    assert.ok(env.log.some((e) => e.op === "submit"));
    assert.deepEqual(submitFlushOrder, ["submit", "flushPendingDestroy"]);
    exec.giEngine = null;

    // Explicit RGBA8 mip chain and BC3/ETC2/ASTC compressed texture helpers + executor wrappers.
    assert.equal(wgpuCompressedFormat("bc3", true), "bc3-rgba-unorm-srgb");
    assert.equal(wgpuCompressedFormat("etc2", false), "etc2-rgba8unorm");
    assert.equal(wgpuCompressedFormat("astc", true), "astc-4x4-unorm-srgb");
    assert.throws(() => wgpuCompressedFormat("bogus", false), /Unsupported WebGPU compressed format/);
    const mipTex = createWgpuMipChainTexture(env.device, [
      { width: 8, height: 8, data: new Uint8Array(256) },
      { width: 4, height: 4, data: new Uint8Array(64) },
    ], true);
    assert.equal(mipTex.width, 8);
    const cmpTex = createWgpuCompressedTexture(env.device, [
      { width: 8, height: 8, data: new Uint8Array(64) },
      { width: 4, height: 4, data: new Uint8Array(16) },
    ], "bc3", false);
    assert.equal(cmpTex.texture.desc.format, "bc3-rgba-unorm");
    assert.deepEqual(exec.supportedCompressedFormats(), { bc3: false, etc2: false, astc: false });
    exec.uploadMipChainTexture(5, [{ width: 4, height: 4, data: new Uint8Array(64) }], false);
    exec.uploadCompressedTexture(5, [{ width: 4, height: 4, data: new Uint8Array(16) }], "bc3", true);

    neutral.destroy();
    exec.destroy();
  });

  // Verifies external GPU compute texture attach, query, detach, gpuTimer view, and non-owning destroy.
  it("attaches and detaches external compute textures without destroying caller textures", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    let externalDestroyed = false;
    const extTex = {
      width: 512,
      height: 512,
      createView: () => ({ kind: "extView" }),
      destroy: () => { externalDestroyed = true; },
    };
    assert.equal(exec.hasExternalTexture(2), false);
    exec.attachExternalTexture(2, extTex, null, 512, 512, false);
    assert.equal(exec.hasExternalTexture(2), true);
    assert.equal(exec.gpuTimer.busy(), false);
    assert.equal(exec.gpuTimer.lastMs(), null);

    exec.detachExternalTexture(2);
    assert.equal(exec.hasExternalTexture(2), false);

    exec.attachExternalTexture(3, extTex);
    exec.destroy();
    assert.equal(externalDestroyed, false);
  });

  // Verifies WebGPUExecutor handles UploadCloudDetail opcode 39 and builds the 5-binding volume_clouds bind group.
  it("uploads 3D cloud detail volume and builds volume_clouds bind group with history binding", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    assert.equal(exec.cloudDetail, null);
    assert.ok(exec.neutral.neutralCloudDetail3d);

    const cmds = encodeCommands([
      [39, [2, 0x80808011, 2, 3, 4, 5, 6, 7, 8]],
      [15, [32, 160, 100, TARGET_COLOR]],
      [15, [42, 160, 100, TARGET_COLOR]],
      [16, [32]],
      [17, [0, 42, 0]],
      [3, [18]],
      [18, [18]],
    ]);
    exec.execute(cmds);
    assert.ok(exec.cloudDetail && exec.cloudDetail.view);
    const bg = buildGroup1BindGroup(exec, 18);
    assert.ok(bg);
    exec.destroy();
  });

  // Verifies resetWgpuFrameState zeroes weather uniform slots 116 through 119 so dry frames never inherit stale weather state.
  it("zeroes weather uniform slots 116 through 119 on frame reset", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    for (let ws = 116; ws <= 119; ws++) {
      writeUniformVec4(exec.uniformBank[0], ws, [1, 2, 3, 4]);
    }
    resetWgpuFrameState(exec);
    for (let ws = 116; ws <= 119; ws++) {
      const off = SLOT_LAYOUT[ws].floatOffset;
      assert.deepEqual(Array.from(exec.uniformBank[0].subarray(off, off + 4)), [0, 0, 0, 0]);
    }
    exec.destroy();
  });

  // Verifies WebGPUExecutor dispatches opcode 41 UploadTexture, replaces existing slots cleanly, and flushes mid-frame work before uploading.
  it("uploads and binds RGBA8 textures via opcode 41 and flushes mid-frame work first", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    env.log.length = 0;

    // Upload sRGB texture 4 and linear texture 5 before binding and drawing.
    const words1 = encodeCommands([
      [41, [4, 2, 1, 1, 0x44332211, 0xddccbbaa]],
      [41, [5, 1, 1, 0, 0xff808000]],
      [1, [{ f: 0.1 }, { f: 0.2 }, { f: 0.3 }, { f: 1 }]],
      [2, [320, 200]],
      [3, [4]],
      [14, [4, 5, NO_TEXTURE]],
      [7, [0]],
      [8, [3, 0]],
    ]);
    exec.execute(words1);
    const tex4First = exec.textures.get(4);
    const tex5 = exec.textures.get(5);
    assert.ok(tex4First && tex5);
    assert.equal(tex4First.width, 2);
    assert.equal(tex4First.height, 1);
    assert.equal(tex4First.srgb, true);
    assert.equal(tex4First.texture.desc.format, "rgba8unorm-srgb");
    assert.equal(tex5.srgb, false);
    assert.equal(tex5.texture.desc.format, "rgba8unorm");

    // Mid-frame opcode 41 after a clear flushes the active encoder before replacing slot 4.
    env.log.length = 0;
    const words2 = encodeCommands([
      [1, [{ f: 0 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [41, [4, 1, 1, 1, 0xffffffff]],
      [14, [4, NO_TEXTURE, NO_TEXTURE]],
    ]);
    exec.execute(words2);
    const submitIdx = env.log.findIndex((e) => e.op === "submit");
    const destroyIdx = env.log.findIndex((e) => e.op === "destroyTexture" && e.format === "rgba8unorm-srgb");
    assert.ok(submitIdx >= 0 && destroyIdx > submitIdx, "mid-frame upload must flush before destroying old texture");
    assert.notEqual(exec.textures.get(4), tex4First);
    exec.destroy();
  });

  // Verifies extracted wgpu-dispatch-resources helpers requireUploadedTexture, dispatchResourceCommand, and dispatchAtlasUpload directly.
  it("exercises requireUploadedTexture dispatchResourceCommand and dispatchAtlasUpload directly", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const frame = { hasOps: false, velocityRendered: false };
    let closed = 0;
    let flushed = 0;
    const closePass = () => { closed += 1; };
    const flushBefore = () => { flushed += 1; };

    assert.throws(() => requireUploadedTexture(exec, 99), CommandBufferError);
    assert.equal(dispatchResourceCommand(exec, frame, { op: "draw" }, closePass), false);
    assert.equal(dispatchAtlasUpload(exec, frame, { op: "draw" }, flushBefore), false);

    assert.equal(
      dispatchAtlasUpload(
        exec,
        frame,
        { op: "uploadTexture", id: 12, width: 1, height: 1, pixels: new Uint8Array([9, 8, 7, 255]), srgb: false },
        flushBefore,
      ),
      true,
    );
    assert.equal(flushed, 1);
    const view12 = requireUploadedTexture(exec, 12);
    assert.equal(view12, exec.textures.get(12).view);

    assert.equal(dispatchResourceCommand(exec, frame, { op: "heightMap", id: 12 }, closePass), true);
    assert.equal(exec.state.heightView, view12);
    assert.equal(dispatchResourceCommand(exec, frame, { op: "bindTarget", id: null }, closePass), true);
    assert.equal(closed, 1);
    assert.equal(exec.state.boundTarget, null);
    exec.destroy();
  });

  // Verifies Program::Ocean maps to ocean_vert.wgsl + water.wgsl and uploadHalfFloatTexture allocates/updates rgba16float in place.
  it("maps Ocean program to water wgsl and uploads rgba16float textures in place", async () => {
    assert.deepEqual(WGSL_PROGRAMS[25], ["ocean_vert.wgsl", "water.wgsl"]);
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const half = new Uint16Array(8 * 4 * 4);
    const first = uploadWgpuHalfFloat2d(env.device, 8, 4, half, null);
    assert.equal(first.halfFloat, true);
    assert.equal(first.texture.desc.format, "rgba16float");
    const reused = uploadWgpuHalfFloat2d(env.device, 8, 4, half, first);
    assert.equal(reused, first);
    const resized = uploadWgpuHalfFloat2d(env.device, 16, 4, new Uint16Array(16 * 4 * 4), first);
    assert.notEqual(resized, first);

    exec.uploadHalfFloatTexture(0, 8, 4, half);
    const slot0 = exec.textures.get(0);
    assert.equal(slot0.texture.desc.format, "rgba16float");
    exec.uploadHalfFloatTexture(0, 8, 4, half);
    assert.equal(exec.textures.get(0), slot0);
    exec.setGiQuality({ giScale: 0.5, giSamples: 0.5 });
    assert.deepEqual(exec.giQuality, { giScale: 0.5, giSamples: 0.5 });
    exec.setGiQuality({ giScale: 0.1, giSamples: 5.0 });
    assert.deepEqual(exec.giQuality, { giScale: 0.25, giSamples: 1.0 });
    exec.destroy();
  });

  // Keeps at most one GPU frame in flight in executePaced by awaiting frame N-1 before submitting frame N.
  it("executepaced_keeps_at_most_one_frame_in_flight", async () => {
    const env = makeMockWebGpuEnv();
    let inFlight = 0;
    let maxInFlight = 0;
    let submits = 0;
    const resolvers = [];
    env.device.queue.submit = () => {
      submits += 1;
      inFlight += 1;
      if (inFlight > maxInFlight) maxInFlight = inFlight;
    };
    env.device.queue.onSubmittedWorkDone = () => new Promise((resolve) => {
      resolvers.push(() => {
        inFlight -= 1;
        resolve();
      });
    });

    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const words = encodeCommands([
      [1, [{ f: 0 }, { f: 0 }, { f: 0 }, { f: 1 }]],
    ]);

    // Frame 1 submits immediately and resolves without stalling CPU prep for frame 2.
    const ok1 = await exec.executePaced(words);
    assert.equal(ok1, true);
    assert.equal(submits, 1);
    assert.equal(inFlight, 1);
    assert.equal(maxInFlight, 1);

    // Frame 2 must wait for frame 1 before submitting so inFlight never exceeds 1.
    const p2 = exec.executePaced(words);
    await Promise.resolve();
    assert.equal(submits, 1);
    assert.equal(maxInFlight, 1);

    resolvers.shift()();
    const ok2 = await p2;
    assert.equal(ok2, true);
    assert.equal(submits, 2);
    assert.equal(inFlight, 1);
    assert.ok(maxInFlight <= 1, `expected at most 1 GPU frame in flight, saw ${maxInFlight}`);

    resolvers.shift()();
    assert.equal(inFlight, 0);
    exec.destroy();
  });

  // Supersedes queued executePaced callers so only the newest pending frame submits after frame N-1 completes.
  it("supersedes queued executePaced callers while awaiting previous GPU frame", async () => {
    let inFlight = 0;
    let maxInFlight = 0;
    let submitted = [];
    const resolvers = [];
    const device = {
      queue: {
        onSubmittedWorkDone: () => new Promise((resolve) => {
          resolvers.push(() => {
            inFlight -= 1;
            resolve();
          });
        }),
      },
    };
    const pacer = createWgpuFramePacer(device, (tag) => {
      submitted = submitted.concat([tag]);
      inFlight += 1;
      if (inFlight > maxInFlight) maxInFlight = inFlight;
    });

    assert.equal(await pacer.executePaced("f1"), true);
    const p2 = pacer.executePaced("f2");
    const p3 = pacer.executePaced("f3");
    assert.deepEqual(submitted, ["f1"]);

    resolvers.shift()();
    const [ok2, ok3] = await Promise.all([p2, p3]);
    assert.equal(ok2, false);
    assert.equal(ok3, true);
    assert.deepEqual(submitted, ["f1", "f3"]);
    assert.equal(maxInFlight, 1);
    resolvers.shift()();
  });

  // Invalidates awaiting executePaced calls on sync execute, destroy, or queue rejection without leaking state.
  it("invalidates pending executePaced when sync execute or destroy is called", async () => {
    let releaseWork = null;
    let submitted = [];
    const device = {
      queue: {
        onSubmittedWorkDone: () => new Promise((resolve) => {
          releaseWork = resolve;
        }),
      },
    };
    const pacer = createWgpuFramePacer(device, (tag) => { submitted = submitted.concat([tag]); });

    assert.equal(await pacer.executePaced("first"), true);
    const waiting = pacer.executePaced("stale");
    pacer.invalidate();
    releaseWork();
    assert.equal(await waiting, false);
    assert.deepEqual(submitted, ["first"]);

    // Handles devices without onSubmittedWorkDone and cleans up rejected work promises.
    const noFencePacer = createWgpuFramePacer({ queue: {} }, (tag) => { submitted = submitted.concat([tag]); });
    assert.equal(await noFencePacer.executePaced("nofence"), true);

    let rejectFirst = null;
    let calls = 0;
    const errPacer = createWgpuFramePacer(
      {
        queue: {
          onSubmittedWorkDone: () => {
            calls += 1;
            if (calls === 1) {
              return new Promise((_, reject) => {
                rejectFirst = reject;
              });
            }
            return Promise.resolve();
          },
        },
      },
      (tag) => { submitted = submitted.concat([tag]); },
    );
    assert.equal(await errPacer.executePaced("ok1"), true);
    const next = errPacer.executePaced("after-err");
    rejectFirst(new Error("gpu-lost"));
    await assert.rejects(() => next, /gpu-lost/);
    assert.equal(await errPacer.executePaced("recovered"), true);
  });

  // Exercises initExecutorResources and destroyExecutorResources directly including missing canvas context errors.
  it("initializes and destroys executor resources via lifecycle helpers", () => {
    const env = makeMockWebGpuEnv();
    const badCanvas = { width: 10, height: 10, getContext: () => null };
    assert.throws(
      () => initExecutorResources({}, badCanvas, null, env.device, env.sources, {}),
      /Could not acquire WebGPU canvas context/,
    );
    const exec = {};
    initExecutorResources(exec, env.canvas, { info: { vendor: "mock" } }, env.device, env.sources, {
      format: "bgra8unorm",
    });
    assert.equal(exec.backend, "webgpu");
    assert.equal(globalThis.__simbiguityLastExecutor, exec);
    destroyExecutorResources(exec);
    assert.equal(exec._destroying, true);
    assert.equal(globalThis.__simbiguityLastExecutor, null);
  });

  // Verifies executePaced handles rejected onSubmittedWorkDone gracefully and recordWgpuDraw stamps activeProbeGrid uniforms.
  it("handles executePaced teardown rejection and stamps GPU auto probe grid uniforms", async () => {
    const env = makeMockWebGpuEnv();
    env.device.queue.onSubmittedWorkDone = async () => { throw new Error("device destroyed"); };
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const words = encodeCommands([[1, [{ f: 0 }, { f: 0 }, { f: 0 }, { f: 1 }]]]);
    assert.equal(await exec.executePaced(words), true);

    ensureFrameSlabs(exec, { draws: 1, instanceFloats: 16 });
    resetWgpuFrameState(exec);
    exec.rtGiEnabled = true;
    exec.giEngine = {
      hasScene: true,
      activeProbeEntry: { view: { kind: "gpuProbeView" } },
      activeProbeGrid: {
        origin: new Float32Array([-2.2, 0.2, -2.0, 0.12]),
        spacing: new Float32Array([1.4, 1.3, 1.3, 12]),
        counts: new Float32Array([4, 3, 4, 1]),
      },
    };
    const frame = {
      encoder: env.device.createCommandEncoder(),
      pass: null,
      passSpec: null,
      screenView: null,
      drawCount: 0,
      instanceFloatCursor: 0,
      hasOps: false,
      timestampWritten: false,
    };
    dispatchWgpuCommand(exec, frame, { op: "program", id: 7 });
    recordWgpuDraw(
      exec,
      frame,
      () => {
        frame.pass = frame.encoder.beginRenderPass({ colorAttachments: [{ view: {}, loadOp: "load", storeOp: "store" }] });
        frame.passSpec = { width: 320, height: 200, colorFormat: "bgra8unorm", colorCount: 1, hasDepth: true };
      },
      "pass",
      { op: "pass", id: 7 },
    );
    const countsOff = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeCounts")].floatOffset;
    assert.deepEqual(Array.from(exec.uniformCpu.subarray(countsOff, countsOff + 4)), [4, 3, 4, 1]);
    assert.equal(exec.isRtGiFrameActive(), true);
    exec.giEngine = null;
    exec.setRtGiScale(0.75);
    assert.equal(exec.rtGiScale, 0.75);
    assert.equal(exec.lastGiRefitMs(), null);
    exec.destroy();
  });

  // Verifies cached shadow array and cube targets persist across frames when CreateTarget and depth draws are omitted and BindShadow rebinds their preserved sampleViews after resetWgpuFrameState.
  it("preserves shadow targets across cached frames without CreateTarget and rebinds sampleViews", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));

    // Cold frame creates shadow array target 20 and cube target 17, clears, draws depth, and binds both.
    const coldFrame = encodeCommands([
      [15, [20, 128, 128, TARGET_SHADOW]],
      [15, [17, 64, 64, TARGET_SHADOW_CUBE]],
      [37, [20, 0]],
      [1, [{ f: 1e30 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [2, [128, 128]],
      [3, [8]],
      [7, [0]],
      [8, [3, 0]],
      [19, [17, 0]],
      [1, [{ f: 1e30 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [16, [SCREEN]],
      [20, [0, 20]],
      [20, [1, 17]],
      [1, [{ f: 0.1 }, { f: 0.2 }, { f: 0.3 }, { f: 1 }]],
      [3, [4]],
      [7, [0]],
      [8, [3, 0]],
    ]);
    exec.execute(coldFrame);

    const arrayTarget = exec.targets.get(20);
    const cubeTarget = exec.targets.get(17);
    assert.ok(arrayTarget && cubeTarget);
    assert.equal(exec.state.shadowArrayView, arrayTarget.sampleView);
    assert.equal(exec.state.shadowCubeViews[1], cubeTarget.sampleView);

    // Cached frame omits CreateTarget, BindShadowLayer, BindCubeFace, and depth draws, emitting only BindShadow + PBR draw.
    env.log.length = 0;
    const cachedFrame = encodeCommands([
      [20, [0, 20]],
      [20, [1, 17]],
      [1, [{ f: 0.1 }, { f: 0.2 }, { f: 0.3 }, { f: 1 }]],
      [3, [4]],
      [7, [0]],
      [8, [3, 0]],
    ]);
    exec.execute(cachedFrame);

    assert.equal(exec.targets.get(20), arrayTarget);
    assert.equal(exec.targets.get(17), cubeTarget);
    assert.equal(exec.state.shadowArrayView, arrayTarget.sampleView);
    assert.equal(exec.state.shadowCubeViews[1], cubeTarget.sampleView);
    assert.equal(env.log.filter((e) => e.op === "destroyTexture").length, 0);
    assert.equal(env.log.filter((e) => e.op === "beginPass").length, 1);
    exec.destroy();
  });

  // Verifies WebGPUExecutor uploads 4-buffer skinned meshes, updates bone palette uniform data via opcode 42, and draws with PbrSkinned and DepthSkinned programs.
  it("uploads skinned meshes dispatches SetBonePalette and draws skinned PBR and depth passes", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const verts = new Float32Array(18);
    const indices = new Uint32Array([0, 1, 2]);
    const surf = new Float32Array(18);
    const skin = new Float32Array([
      0, 0, 0, 0, 1, 0, 0, 0,
      0, 0, 0, 0, 1, 0, 0, 0,
      0, 0, 0, 0, 1, 0, 0, 0,
    ]);
    exec.uploadMesh(5, verts, indices, surf, null, skin);
    assert.ok(exec.meshes.get(5).skbo);

    const idMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1].map((v) => ({ f: v }));
    const words = encodeCommands([
      [15, [1, 128, 128, TARGET_SHADOW]],
      [37, [1, 0]],
      [1, [{ f: 1e30 }, { f: 0 }, { f: 0 }, { f: 1 }]],
      [2, [128, 128]],
      [3, [31]],
      [42, idMat],
      [7, [5]],
      [8, [3, 0]],
      [16, [SCREEN]],
      [1, [{ f: 0.1 }, { f: 0.2 }, { f: 0.3 }, { f: 1 }]],
      [2, [320, 200]],
      [3, [30]],
      [42, idMat],
      [7, [5]],
      [8, [3, 0]],
    ]);
    exec.execute(words);
    assert.equal(exec.state.bonePalette.length, 16);
    assert.equal(exec.state.bonePalette[0], 1);
    assert.equal(exec.state.bonePalette[15], 1);
    assert.equal(env.log.filter((e) => e.op === "drawIndexed" && e.c === 3).length, 2);
    exec.destroy();
  });

  // Verifies external 3D volume attachment skips redundant cache invalidation, preserves external ownership on destroy, and clears fresh screen depth on first non-clear screen pass.
  it("attaches detaches external 3D volumes and clears fresh screen depth on first screen pass", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );

    let extDestroyed = 0;
    const extTex = { width: 8, height: 12, depthOrArrayLayers: 8, destroy() { extDestroyed += 1; } };
    const extView = { kind: "ext3dView" };
    assert.equal(exec.hasExternalVolume(0), false);
    exec.attachExternalVolume(0, extTex, extView, 8, 12, 8);
    assert.equal(exec.hasExternalVolume(0), true);
    exec.group1Cache.set("sentinel", {});
    // Re-attaching the identical external volume must not flush the group1 bind-group cache.
    exec.attachExternalVolume(0, extTex, extView, 8, 12, 8);
    assert.equal(exec.group1Cache.has("sentinel"), true);

    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    env.log.length = 0;
    const words = encodeCommands([
      [16, [SCREEN]],
      [3, [7]],
      [18, [7]],
      [3, [14]],
      [22, [0]],
      [7, [0]],
      [8, [3, 0]],
    ]);
    exec.execute(words);
    const passes = env.log.filter((e) => e.op === "beginPass");
    assert.ok(passes.length >= 1);
    assert.equal(passes[0].depthLoadOp, "clear");

    exec.detachExternalVolume(0);
    assert.equal(exec.hasExternalVolume(0), false);
    exec.attachExternalVolume(0, extTex, extView, 8, 12, 8);
    exec.destroy();
    assert.equal(extDestroyed, 0);
  });

  // Exposes whenSlotFree and submitPaced on WebGPUExecutor and awaits slot release before sampling in drawOrExplainPaced.
  it("exposes whenSlotFree and submitPaced on WebGPUExecutor and drawOrExplainPaced", async () => {
    const env = makeMockWebGpuEnv();
    const pendingDone = [];
    env.device.queue.onSubmittedWorkDone = () =>
      new Promise((resolve) => {
        pendingDone.push(resolve);
      });
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    const words = encodeCommands([[1, [{ f: 0 }, { f: 0 }, { f: 0 }, { f: 1 }]]]);
    const overlay = { hidden: true, querySelector: () => ({ textContent: "" }) };
    let order = [];

    assert.equal(await exec.whenSlotFree(), true);
    assert.equal(
      exec.submitPaced(words, () => {
        order = order.concat(["frame0-done"]);
      }),
      true,
    );
    assert.equal(pendingDone.length, 1);

    const p2 = drawOrExplainPaced(exec, null, overlay, {
      sample: () => {
        order = order.concat(["frame1-sample"]);
        return words;
      },
      onDone: () => {
        order = order.concat(["frame1-done"]);
      },
    });
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(order, []);

    pendingDone.shift()();
    assert.equal(await p2, true);
    assert.deepEqual(order, ["frame0-done", "frame1-sample"]);

    pendingDone.shift()();
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(order, ["frame0-done", "frame1-sample", "frame1-done"]);
    exec.destroy();
  });

  // Required acceptance test streamed_fill_allocates_once_per_channel: a 64 to 2048 fill allocates one GPUTexture per channel, zero destroyTexture calls, advances view baseMipLevel monotonically, and supports shrink and full release.
  it("streamed_fill_allocates_once_per_channel", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );
    env.log.length = 0;
    let createCount = 0;
    const origCreate = env.device.createTexture.bind(env.device);
    env.device.createTexture = (desc) => {
      createCount += 1;
      return origCreate(desc);
    };

    exec.allocateStreamedTexture(0, "bc3", true, 2048, 10);
    exec.allocateStreamedTexture(1, "bc3", false, 2048, 10);
    // Matching re-allocation is a no-op.
    exec.allocateStreamedTexture(0, "bc3", true, 2048, 10);

    const dims = [64, 128, 256, 512, 1024, 2048];
    for (const dim of dims) {
      const lvl = Math.round(Math.log2(2048 / dim));
      const bytes = Math.max(1, (dim / 4) * (dim / 4)) * 16;
      exec.writeStreamedLevel(0, lvl, { width: dim, height: dim, data: new Uint8Array(bytes) });
      exec.writeStreamedLevel(1, lvl, { width: dim, height: dim, data: new Uint8Array(bytes) });
    }

    const destroyed = env.log.filter((e) => e.op === "destroyTexture");
    assert.equal(createCount, 2);
    assert.equal(destroyed.length, 0);
    assert.equal(exec.textures.get(0).viewBaseMipLevel, 0);
    assert.equal(exec.textures.get(1).viewBaseMipLevel, 0);

    // RGBA8 fallback + shrink release + full release.
    exec.allocateStreamedTexture(2, "rgba8", false, 256, 7);
    exec.writeStreamedLevel(2, 6, { width: 4, height: 4, data: new Uint8Array(64) });
    assert.equal(exec.textures.get(2).viewBaseMipLevel, 6);

    exec.releaseStreamedTexture(0, 512);
    assert.equal(exec.textures.get(0).width, 512);
    assert.equal(env.log.filter((e) => e.op === "destroyTexture").length, 1);

    exec.releaseStreamedTexture(2, 0);
    assert.equal(exec.textures.has(2), false);
    assert.throws(() => exec.writeStreamedLevel(99, 0, { width: 4, height: 4, data: new Uint8Array(16) }));

    // Direct coverage of wgpu-streamed-texture.js primitives and slot helpers.
    const directEntry = allocateWgpuStreamedTexture(env.device, "bc3", true, 512, 8);
    assert.equal(directEntry.width, 512);
    assert.equal(directEntry.levels, 8);
    assert.equal(writeWgpuStreamedLevel(env.device, directEntry, 7, { width: 4, height: 4, data: new Uint8Array(16) }), true);
    assert.equal(directEntry.viewBaseMipLevel, 7);

    let invalidations = 0;
    const miniExec = { device: env.device, textures: new Map() };
    const replace = (e, id, entry) => e.textures.set(id, entry);
    const inv = () => { invalidations += 1; };
    allocateWgpuStreamedSlot(miniExec, 10, "bc3", false, 512, 8, replace);
    writeWgpuStreamedSlot(miniExec, 10, 7, { width: 4, height: 4, data: new Uint8Array(16) }, inv);
    assert.equal(invalidations, 1);
    releaseWgpuStreamedSlot(miniExec, 10, 256, replace, inv);
    assert.equal(miniExec.textures.get(10).width, 256);
    releaseWgpuStreamedSlot(miniExec, 10, 0, replace, inv);
    assert.equal(miniExec.textures.has(10), false);

    // Exercise updateMeshWear in-place writeBuffer and missing-mesh guard.
    const verts = new Float32Array([0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0]);
    const idx = new Uint32Array([0, 1, 2]);
    exec.uploadMesh(7, verts, idx, null, null, null, new Uint8Array(12));
    assert.equal(exec.updateMeshWear(999, new Uint8Array(12)), false);
    assert.equal(exec.updateMeshWear(7, new Uint8Array(12).fill(64)), true);
    assert.equal(exec.updateMeshWear(7, new Uint8Array(4)), false);

    exec.destroy();
  });
});

describe("createWgpuFramePacer", () => {
  // Fake queue: sample callback runs strictly after frame N-1 onSubmittedWorkDone resolves.
  it("wgpu_pacer_samples_input_after_previous_frame_completes", async () => {
    const events = [];
    const resolvers = [];
    const device = {
      queue: {
        onSubmittedWorkDone: () =>
          new Promise((resolve) => {
            resolvers.push(() => {
              events.push("gpu-done-resolved");
              resolve();
            });
          }),
      },
    };
    const pacer = createWgpuFramePacer(
      device,
      (frameId) => events.push(`run-${frameId}`),
      { now: () => 42 },
    );

    assert.equal(await pacer.whenSlotFree(), true);
    assert.equal(pacer.submit(1, (ts) => events.push(`onDone-1-${ts}`)), true);

    const frame2 = (async () => {
      const ready = await pacer.whenSlotFree();
      assert.equal(ready, true);
      events.push("sample-2");
      return pacer.submit(2, (ts) => events.push(`onDone-2-${ts}`));
    })();

    await new Promise((r) => setTimeout(r, 0));
    assert.equal(events.indexOf("sample-2"), -1);

    resolvers.shift()();
    assert.equal(await frame2, true);
    const doneIdx = events.indexOf("gpu-done-resolved");
    const sampleIdx = events.indexOf("sample-2");
    assert.ok(doneIdx >= 0 && sampleIdx > doneIdx, `expected sample after gpu-done, got ${JSON.stringify(events)}`);

    resolvers.shift()();
    await new Promise((r) => setTimeout(r, 0));
    assert.ok(events.includes("onDone-1-42"));
    assert.ok(events.includes("onDone-2-42"));
  });

  // Keeps at most 1 GPU frame in flight after splitting whenSlotFree and submit, superseding stale waiters cleanly.
  it("wgpu_pacer_keeps_at_most_one_frame_in_flight", async () => {
    let inFlight = 0;
    let peakInFlight = 0;
    const resolvers = [];
    const device = {
      queue: {
        onSubmittedWorkDone: () => {
          inFlight += 1;
          peakInFlight = Math.max(peakInFlight, inFlight);
          return new Promise((resolve) => {
            resolvers.push(() => {
              inFlight -= 1;
              resolve();
            });
          });
        },
      },
    };
    let ran = [];
    const pacer = createWgpuFramePacer(device, (w) => {
      ran = ran.concat([w]);
    });

    const p1 = pacer.executePaced(1);
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(await p1, true);
    assert.equal(peakInFlight, 1);

    // Queue frames 2 and 3 while frame 1 is still on the GPU: frame 2 must be superseded (returns false).
    const p2 = pacer.executePaced(2);
    const p3 = pacer.executePaced(3);
    assert.equal(peakInFlight, 1);

    resolvers.shift()();
    const [r2, r3] = await Promise.all([p2, p3]);
    assert.equal(r2, false);
    assert.equal(r3, true);
    assert.deepEqual(ran, [1, 3]);
    assert.ok(peakInFlight <= 1, `peak in-flight exceeded 1: ${peakInFlight}`);

    resolvers.shift()();
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(inFlight, 0);
  });

  // Exercises extracted wgpu-executor-methods helpers and updateWgpuMeshWear directly.
  it("exercises wgpu-executor-methods helpers and updateWgpuMeshWear directly", async () => {
    const env = makeMockWebGpuEnv();
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm" },
    );

    // updateWgpuMeshWear writes RGBA8 wear bytes when sizes match and returns false on mismatch.
    const mesh = createWgpuMesh(
      env.device,
      new Float32Array([0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0]),
      new Uint32Array([0, 1, 2]),
      null,
      null,
      null,
      new Uint8Array(12),
    );
    assert.equal(updateWgpuMeshWear(env.device, mesh, new Uint8Array(12).fill(64)), true);
    assert.equal(updateWgpuMeshWear(env.device, mesh, new Uint8Array(4)), false);

    // ensureExecutorScreenDepth & ensureExecutorTarget allocate and resize resources.
    ensureExecutorScreenDepth(exec, 160, 100);
    assert.equal(exec.screenDepthW, 160);
    assert.equal(exec.screenDepthH, 100);
    ensureExecutorTarget(exec, 7, 64, 64, TARGET_COLOR);
    assert.equal(exec.targets.get(7).width, 64);

    // External 2D texture and 3D volume attach/detach helpers.
    const extTex = { width: 8, height: 8, createView: () => ({ tag: "ext2d" }) };
    attachExecutorExternalTexture(exec, 21, extTex, null, 8, 8, true);
    assert.equal(exec.textures.get(21).external, true);
    detachExecutorExternalTexture(exec, 21);
    assert.equal(exec.textures.has(21), false);

    const extVol = { width: 4, height: 4, depthOrArrayLayers: 4, createView: () => ({ tag: "ext3d" }) };
    attachExecutorExternalVolume(exec, 22, extVol, null, 4, 4, 4);
    assert.equal(exec.volumes.get(22).external, true);
    detachExecutorExternalVolume(exec, 22);
    assert.equal(exec.volumes.has(22), false);

    // Timestamp readback helper measures elapsed GPU nanoseconds into milliseconds.
    const tsBytes = new BigUint64Array([1_000_000n, 3_500_000n]).buffer;
    const prevMapMode = globalThis.GPUMapMode;
    globalThis.GPUMapMode = { READ: 1 };
    try {
      exec.timestampPending = false;
      exec.lastMeasuredGpuMs = 0;
      exec.timestampReadBuf = {
        mapAsync: async () => {},
        getMappedRange: () => tsBytes,
        unmap: () => {},
      };
      startExecutorTimestampReadback(exec);
      await new Promise((r) => setTimeout(r, 0));
      assert.equal(exec.lastMeasuredGpuMs, 2.5);
    } finally {
      globalThis.GPUMapMode = prevMapMode;
    }

    // Prototype installer attaches expected methods.
    const proto = {};
    installWgpuExecutorMethods(proto);
    assert.equal(typeof proto.attachExternalTexture, "function");
    assert.equal(typeof proto.ensureTarget, "function");
    exec.destroy();
  });

  // Loads only caller-specified deduplicated WGSL shaders and supports verifyShaders false plus dynamic prewarmKeys functions.
  it("scopes WGSL fetches skips verification when requested and invokes prewarmKeys with swapchain format", async () => {
    const fetched = [];
    const subset = await loadWgslSources({
      wgslShaderNames: ["mesh_vert.wgsl", "pbr.wgsl", "mesh_vert.wgsl"],
      fetchImpl: async (url) => {
        fetched.push(String(url));
        return { ok: true, status: 200, async text() { return "// wgsl"; } };
      },
    });
    assert.deepEqual(Object.keys(subset).sort(), ["mesh_vert.wgsl", "pbr.wgsl"]);
    assert.equal(fetched.length, 2);

    const env = makeMockWebGpuEnv();
    let infoChecks = 0;
    const origCreateModule = env.device.createShaderModule;
    env.device.createShaderModule = (desc) => {
      const m = origCreateModule(desc);
      return {
        ...m,
        async getCompilationInfo() {
          infoChecks += 1;
          return { messages: [] };
        },
      };
    };
    let seenFormat = null;
    const execNoVerify = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      {
        sources: env.sources,
        format: "rgba8unorm",
        verifyShaders: false,
        prewarmKeys: (fmt) => {
          seenFormat = fmt;
          return [`7:${fmt}:1:1:0:0:0:0`];
        },
      },
    );
    await execNoVerify.waitForPrewarm();
    assert.equal(infoChecks, 0);
    assert.equal(seenFormat, "rgba8unorm");
    execNoVerify.destroy();

    const execEagerSubset = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      {
        sources: env.sources,
        format: "bgra8unorm",
        prewarm: false,
        eagerModules: ["mesh_vert.wgsl", "missing_shader.wgsl"],
      },
    );
    assert.equal(infoChecks, 1);
    execEagerSubset.destroy();
  });

  // Replaces vertex and index buffers for variable-topology meshes, growing auxiliary attribute buffers when vertex count rises.
  it("replaces WebGPU mesh geometry via replaceWgpuMesh and opcode 50", async () => {
    const env = makeMockWebGpuEnv();
    const mesh = createWgpuMesh(env.device, new Float32Array(18), Uint32Array.of(0, 1, 2));
    assert.equal(mesh.floats, 18);
    assert.equal(mesh.indexCount, 3);
    assert.equal(mesh.wearBytes, 12);

    const oldVbo = mesh.vbo;
    const oldIbo = mesh.ibo;
    const oldSbo = mesh.sbo;
    // Growing from 3 to 5 vertices destroys and reallocates vbo, ibo, and auxiliary buffers.
    assert.equal(replaceWgpuMesh(env.device, mesh, new Float32Array(30), Uint32Array.of(0, 1, 2, 2, 3, 4)), true);
    assert.notEqual(mesh.vbo, oldVbo);
    assert.notEqual(mesh.ibo, oldIbo);
    assert.notEqual(mesh.sbo, oldSbo);
    assert.equal(mesh.floats, 30);
    assert.equal(mesh.indexCount, 6);
    assert.equal(mesh.wearBytes, 20);

    // Shrinking back to 3 vertices keeps the larger auxiliary buffers without reallocating them.
    const bigSbo = mesh.sbo;
    assert.equal(replaceWgpuMesh(env.device, mesh, new Float32Array(18), Uint32Array.of(0, 1, 2)), true);
    assert.equal(mesh.sbo, bigSbo);
    assert.equal(mesh.floats, 18);
    assert.equal(mesh.indexCount, 3);
    assert.equal(replaceWgpuMesh(env.device, mesh, new Float32Array(5), Uint32Array.of(0, 1, 2)), false);
    assert.equal(replaceWgpuMesh(env.device, mesh, new Float32Array(18), Uint32Array.of(0, 1)), false);

    // Full WebGPUExecutor handles opcode 50 via both word-stream execute and decoded dispatchWgpuCommand.
    const exec = await WebGPUExecutor.create(
      env.canvas,
      { info: { vendor: "mock" } },
      env.device,
      { sources: env.sources, format: "bgra8unorm", prewarm: false, verifyShaders: false },
    );
    exec.uploadMesh(2, new Float32Array(18), Uint32Array.of(0, 1, 2));
    const f = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
    const head = (op, len) => op | (len << 8);
    const verts24 = Array(24).fill(0).map((_, i) => i * 0.5);
    const idx6 = [0, 1, 2, 1, 3, 2];
    const stream = Uint32Array.from([
      MAGIC, VERSION,
      head(50, 2 + verts24.length + idx6.length), 2, verts24.length, ...verts24.map(f), ...idx6,
    ]);
    exec.execute(stream);
    assert.equal(exec.meshes.get(2).floats, 24);
    assert.equal(exec.meshes.get(2).indexCount, 6);

    const frame = {
      encoder: env.device.createCommandEncoder(),
      pass: null,
      passTarget: null,
      hasOps: false,
      drawDirty: true,
      passDirty: true,
    };
    dispatchWgpuCommand(exec, frame, {
      op: "replaceMesh",
      id: 2,
      vertices: new Float32Array(18),
      indices: Uint32Array.of(0, 1, 2),
    });
    assert.equal(exec.meshes.get(2).floats, 18);
    assert.equal(exec.meshes.get(2).indexCount, 3);
    assert.throws(
      () => dispatchWgpuCommand(exec, frame, {
        op: "replaceMesh",
        id: 99,
        vertices: new Float32Array(18),
        indices: Uint32Array.of(0, 1, 2),
      }),
      /mesh 99 was never uploaded/,
    );
    exec.destroy();
  });
});
