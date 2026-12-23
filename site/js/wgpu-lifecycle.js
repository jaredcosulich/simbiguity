// wgpu-lifecycle.js — WebGPUExecutor resource initialization and teardown
// extracted from `webgpu-executor.js`.

import { destroyAllSegments } from "./wgpu-bundles.js";
import { destroyCullResources } from "./wgpu-cull.js";
import { WGSL_PROGRAMS, createPipelineLayouts } from "./wgpu-pipelines.js";
import {
  createNeutralResources,
  createSharedSamplers,
  deleteWgpuTarget,
  destroyWgpuMesh,
  uploadWgpuFloat2d,
  uploadWgpuFloat2dArray,
} from "./wgpu-resources.js";
import {
  DRAW_UNIFORM_BANK_OFFSET,
  DRAW_UNIFORM_STRIDE_FLOATS,
  PASS_UNIFORM_STRIDE_FLOATS,
  createUniformBank,
} from "./wgpu-uniforms.js";

function createInitialWgpuState(exec, canvas) {
  return {
    currentId: -1,
    boundTarget: null,
    boundSlice: 0,
    blendMode: 0,
    depthTest: false,
    depthWrite: true,
    cullMode: 0,
    boundMesh: null,
    boundTextures: exec.neutral.neutral.map((e) => e.view),
    passViews: [null, null, null, null, null],
    passTargetIds: [null, null, null, null, null],
    shadowArrayView: exec.neutral.shadowArray.view,
    shadowCubeViews: [
      exec.neutral.shadowCube.view,
      exec.neutral.shadowCube.view,
      exec.neutral.shadowCube.view,
      exec.neutral.shadowCube.view,
    ],
    volumeEntry: exec.neutral.zeroVolume3d,
    heightView: exec.neutral.whiteLin.view,
    projView: exec.neutral.whiteLin.view,
    causticDedicatedView: null,
    essLutView: exec.neutral.whiteLin.view,
    fresnelLutView: exec.neutral.whiteLin.view,
    viewport: { x: 0, y: 0, width: Math.max(1, canvas.width | 0), height: Math.max(1, canvas.height | 0) },
  };
}

/** Initializes all canvas context, GPU resource maps, neutral bindings, and state on `exec`. */
export function initExecutorResources(exec, canvas, adapter, device, sources, options) {
  exec.backend = "webgpu";
  exec.canvas = canvas;
  exec.adapter = adapter;
  exec.adapterInfo = adapter?.info ?? null;
  exec.device = device;
  exec.sources = sources;
  exec.supportsHdr = true;
  exec.lost = false;
  exec.lostReason = null;
  exec._destroying = false;
  exec._onDeviceLost = options.onDeviceLost ?? null;

  exec.context = options.context ?? canvas.getContext("webgpu");
  if (!exec.context) throw new Error("Could not acquire WebGPU canvas context");
  const gpu = options.gpu ?? globalThis.navigator?.gpu;
  exec.format = options.format ?? gpu?.getPreferredCanvasFormat?.() ?? "bgra8unorm";
  exec.context.configure({
    device,
    format: exec.format,
    alphaMode: options.alphaMode ?? "opaque",
    usage:
      (globalThis.GPUTextureUsage?.RENDER_ATTACHMENT ?? 0x10) |
      (globalThis.GPUTextureUsage?.COPY_SRC ?? 0x01),
  });

  exec.layouts = createPipelineLayouts(device);
  exec.samplers = createSharedSamplers(device);
  exec.neutral = createNeutralResources(device);
  exec.modules = options.modules ?? new Map();
  exec.pipelines = new Map();
  exec.syncPipelineCreateCount = 0;
  exec.asyncPipelineCreateCount = 0;
  exec.prewarmPromise = null;
  exec.prewarmSettled = false;
  exec.meshes = new Map();
  exec.textures = new Map();
  exec.volumes = new Map();
  exec.targets = new Map();
  exec.uniformBank = createUniformBank(WGSL_PROGRAMS.length);
  exec.uniformPassViews = exec.uniformBank.map((b) => b.subarray(0, PASS_UNIFORM_STRIDE_FLOATS));
  exec.uniformDrawViews = exec.uniformBank.map((b) =>
    b.subarray(DRAW_UNIFORM_BANK_OFFSET, DRAW_UNIFORM_BANK_OFFSET + DRAW_UNIFORM_STRIDE_FLOATS),
  );
  exec.group1Cache = new Map();
  exec.group1Generation = 0;
  exec.pipelineGeneration = 0;
  exec.meshGeneration = 0;
  exec.segments = new Map();
  exec.pendingSegmentDestroy = [];
  exec.throwOnSegmentMiss = true;
  exec.segmentMiss = false;
  exec.segmentStats = { recorded: 0, replayed: 0, rerecorded: 0, cullDispatches: 0 };
  exec.cullPipeline = null;
  exec.cullBindGroupLayout = null;
  exec.cullTimestampQuerySet = null;
  exec.cullTimestampResolveBuf = null;
  exec.cullTimestampReadBuf = null;
  exec.cullTimestampPending = false;
  exec.lastCullGpuMs = null;
  exec._group1Views = new Array(16);
  exec._dynOffsets = new Uint32Array(2);

  exec.probes = uploadWgpuFloat2d(device, 1, 1, new Float32Array(4));
  exec.bakedAtlas = uploadWgpuFloat2dArray(device, 1, 1, 1, new Float32Array(4));
  exec.terrain = null;
  exec.grassBend = null;
  exec.skyIbl = null;
  exec.reflProbes = null;
  exec.lightLut = null;
  exec.gradingLut = null;
  exec.cloudDetail = null;
  exec.passUniformBuffer = null;
  exec.passUniformCapacityBytes = 0;
  exec.passUniformCpu = null;
  exec.uniformCpu = null;
  exec.drawUniformBuffer = null;
  exec.drawUniformCapacityBytes = 0;
  exec.drawUniformCpu = null;
  exec.group0BindGroup = null;
  exec.instanceBuffer = null;
  exec.instanceCapacityBytes = 0;
  exec.instanceCpu = null;
  exec.screenDepthTex = null;
  exec.screenDepthView = null;
  exec.screenDepthW = 0;
  exec.screenDepthH = 0;
  exec.giEngine = null;
  exec.giEnginePromise = null;
  exec.causticEngine = null;
  exec.causticEnginePromise = null;
  exec.causticView = null;
  exec.causticPendingFrame = null;
  exec.rtGiEnabled = true;
  exec.rtGiScale = undefined;
  exec.lastPreTonemapTargetId = null;
  exec.lastLitHdrTargetId = null;
  exec._canvasReadback = false;
  exec.canvasSnapTex = null;
  exec.canvasSnapW = 0;
  exec.canvasSnapH = 0;
  globalThis.__simbiguityLastExecutor = exec;

  exec.hasTimestampQuery = Boolean(device.features?.has?.("timestamp-query"));
  exec.timestampQuerySet = null;
  exec.timestampResolveBuf = null;
  exec.timestampReadBuf = null;
  exec.timestampPending = false;
  exec.lastMeasuredGpuMs = null;
  if (exec.hasTimestampQuery && typeof device.createQuerySet === "function") {
    const U = globalThis.GPUBufferUsage;
    exec.timestampQuerySet = device.createQuerySet({ type: "timestamp", count: 2 });
    exec.timestampResolveBuf = device.createBuffer({ size: 16, usage: U.QUERY_RESOLVE | U.COPY_SRC });
    exec.timestampReadBuf = device.createBuffer({ size: 16, usage: U.COPY_DST | U.MAP_READ });
  }

  exec.state = createInitialWgpuState(exec, canvas);

  if (device.lost && typeof device.lost.then === "function") {
    device.lost.then((info) => {
      if (exec._destroying || info?.reason === "destroyed") return;
      exec.lost = true;
      exec.lostReason = info?.message || info?.reason || "WebGPU device lost";
      exec._onDeviceLost?.({ reason: info?.reason || "unknown", message: exec.lostReason });
    });
  }
}

/** Releases all GPU buffers, textures, targets, and query sets owned by `exec`. */
export function destroyExecutorResources(exec) {
  exec._destroying = true;
  for (const m of exec.meshes.values()) destroyWgpuMesh(m);
  for (const t of exec.textures.values()) {
    if (!t.external) t.texture?.destroy?.();
  }
  for (const v of exec.volumes.values()) {
    if (!v.external) v.texture?.destroy?.();
  }
  for (const tgt of exec.targets.values()) deleteWgpuTarget(tgt);
  for (const r of [
    exec.probes,
    exec.bakedAtlas,
    exec.terrain,
    exec.grassBend,
    exec.skyIbl,
    exec.reflProbes,
    exec.lightLut,
    exec.gradingLut,
    exec.cloudDetail,
  ]) {
    r?.texture?.destroy?.();
  }
  for (const b of [
    exec.screenDepthTex,
    exec.canvasSnapTex,
    exec.passUniformBuffer,
    exec.drawUniformBuffer,
    exec.instanceBuffer,
    exec.timestampQuerySet,
    exec.timestampResolveBuf,
    exec.timestampReadBuf,
  ]) {
    b?.destroy?.();
  }
  exec.giEngine?.destroy?.();
  exec.giEngine = null;
  exec.causticEngine?.destroy?.();
  exec.causticEngine = null;
  exec.causticView = null;
  exec.causticPendingFrame = null;
  destroyAllSegments(exec);
  destroyCullResources(exec);
  exec.neutral?.destroy?.();
  if (globalThis.__simbiguityLastExecutor === exec) {
    globalThis.__simbiguityLastExecutor = null;
  }
  exec.meshes.clear();
  exec.textures.clear();
  exec.volumes.clear();
  exec.targets.clear();
  exec.pipelines.clear();
  exec.group1Cache?.clear?.();
  exec.prewarmPromise = null;
  exec.prewarmSettled = false;
}
