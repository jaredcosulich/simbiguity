// webgpu-executor.js — replays a simbiguity draw-command buffer with WebGPU.
//
// Drop-in peer of `WebGL2Executor` (`webgl2-executor.js`): replays the exact
// draw-command buffer produced by `crates/simbiguity-render/src/commands.rs`
// using hand-written WGSL shaders under `site/js/shaders/wgsl/`, core WebGPU
// 1.0 limits only (<= 16 textures per stage, zero optional features required,
// opportunistic `timestamp-query` telemetry).

import { CommandBufferError, forEachValidatedCommand } from "./command-decode.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import { readSegmentIndirectArgs } from "./wgpu-cull.js";
import { dispatchWgpuWord, scanWgpuFrameStream } from "./wgpu-dispatch.js";
import {
  createWgpuFrameState,
  ensureFrameSlabs,
  flushFrameEncoder,
  resetWgpuFrameState,
} from "./wgpu-frame.js";
import { destroyExecutorResources, initExecutorResources } from "./wgpu-lifecycle.js";
import { createWgpuFramePacer } from "./wgpu-pace.js";
import { startExecutorPrewarm } from "./wgpu-pipeline-prewarm.js";
import {
  PROGRAM_LAYOUT_FAMILY,
  WGPU_PASS_PROGRAMS,
  WGSL_PROGRAMS,
  getOrCompileModule,
} from "./wgpu-pipelines.js";
import {
  evaluateSegmentCullAndHiz,
  readWgpuCanvasRgba,
  readWgpuPreTonemapHdr,
} from "./wgpu-readback.js";
import {
  ensureExecutorGiEngine,
  setExecutorGiQuality,
  setExecutorRtGiEnabled,
  setExecutorRtGiScale,
  uploadExecutorTraceScene,
} from "./wgpu-restir-gi.js";
import {
  createWgpuCompressedTexture,
  createWgpuMesh,
  createWgpuMipChainTexture,
  createWgpuTarget,
  createWgpuTexture,
  deleteWgpuTarget,
  destroyWgpuMesh,
  uploadWgpuHalfFloat2d,
  uploadWgpuVolume,
} from "./wgpu-resources.js";
import {
  allocateWgpuStreamedSlot,
  releaseWgpuStreamedSlot,
  writeWgpuStreamedSlot,
} from "./wgpu-streamed-texture.js";

export {
  CommandBufferError,
  INSTANCE_TRANSFORM_STRIDE,
  LIGHT_STRIDE,
  MAGIC,
  MAX_LIGHTS,
  NO_TEXTURE,
  SCREEN,
  UNIFORMS,
  VERSION,
  decodeCommands,
} from "./command-decode.js";
export {
  FrameHistogram,
  FramePacer,
  GpuTimer,
  NATIVE_SCALE,
  UPSCALER_BALANCED_SCALE,
  UPSCALER_MIN_SCALE,
  UPSCALER_QUALITY_SCALE,
  UPSCALER_ULTRA_QUALITY_SCALE,
  resolveViewportDimensions,
  startFrameLoop,
} from "./frame-pacer.js";
export {
  defaultPrewarmPipelineKeys,
  parsePipelineKey,
  prewarmPipelines,
} from "./wgpu-pipeline-prewarm.js";
export {
  PROGRAM_LAYOUT_FAMILY,
  WGPU_PASS_PROGRAMS,
  WGSL_PROGRAMS,
} from "./wgpu-pipelines.js";

const EAGER_MODULES = [
  "mesh_vert.wgsl",
  "fullscreen_vert.wgsl",
  "pbr.wgsl",
  "depth.wgsl",
  "gtao.wgsl",
  "ssr.wgsl",
  "taa.wgsl",
  "bloom_down.wgsl",
  "bloom_up.wgsl",
  "composite.wgsl",
];

async function fetchWgslText(name, baseUrl, fetchImpl) {
  const res = await fetchImpl(new URL(`./shaders/wgsl/${name}`, baseUrl));
  if (!res.ok) throw new Error(`could not load WGSL shader ${name}: HTTP ${res.status}`);
  return res.text();
}

/** Loads all unique WGSL shader source files referenced by `WGSL_PROGRAMS` plus compute shaders. */
export async function loadWgslSources(options = {}) {
  if (options.sources) return options.sources;
  const fetchImpl = options.fetchImpl ?? globalThis.fetch;
  const baseUrl = options.shaderBaseUrl ?? import.meta.url;
  const names = [...new Set([...WGSL_PROGRAMS.flat(), "cull.wgsl"])];
  const entries = await Promise.all(
    names.map(async (n) => [n, await fetchWgslText(n, baseUrl, fetchImpl)]),
  );
  return Object.fromEntries(entries);
}

async function precompileModules(device, modules, sources) {
  const entries = [];
  for (const name of EAGER_MODULES) {
    if (!sources[name]) continue;
    entries.push([name, getOrCompileModule(device, modules, sources, name)]);
  }
  await Promise.all(
    entries.map(async ([name, mod]) => {
      if (typeof mod.getCompilationInfo !== "function") return;
      const info = await mod.getCompilationInfo();
      const errs = info.messages.filter((m) => m.type === "error");
      if (errs.length > 0) {
        throw new Error(
          `WGSL shader ${name} failed to compile: ${errs.map((e) => `L${e.lineNum}:${e.linePos} ${e.message}`).join("; ")}`,
        );
      }
    }),
  );
}

function replaceWgpuTexture(exec, id, entry) {
  const old = exec.textures.get(id);
  if (old && !old.external) old.texture?.destroy?.();
  exec.textures.set(id, entry);
  invalidateGroup1BindGroupCache(exec);
}

function startExecutorTimestampReadback(exec) {
  if (!exec.timestampReadBuf || exec.timestampPending) return;
  exec.timestampPending = true;
  exec.timestampReadBuf
    .mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(exec.timestampReadBuf.getMappedRange());
      const dtNs = ts[1] >= ts[0] ? Number(ts[1] - ts[0]) : 0;
      exec.timestampReadBuf.unmap();
      if (dtNs > 0) exec.lastMeasuredGpuMs = dtNs / 1e6;
    })
    .catch(() => {})
    .finally(() => {
      exec.timestampPending = false;
    });
}

function ensureExecutorScreenDepth(exec, width, height) {
  if (exec.screenDepthTex && exec.screenDepthW === width && exec.screenDepthH === height) return;
  exec.screenDepthTex?.destroy?.();
  exec.screenDepthTex = exec.device.createTexture({
    size: [width, height, 1],
    format: "depth32float",
    usage: globalThis.GPUTextureUsage.RENDER_ATTACHMENT,
  });
  exec.screenDepthView = exec.screenDepthTex.createView();
  exec.screenDepthW = width;
  exec.screenDepthH = height;
}

function uploadExecutorHalfFloat(exec, id, width, height, halfPixels) {
  const prev = exec.textures.get(id) ?? null;
  const next = uploadWgpuHalfFloat2d(exec.device, width, height, halfPixels, prev);
  exec.textures.set(id, next);
  if (next !== prev) invalidateGroup1BindGroupCache(exec);
}

function attachExecutorExternalTexture(exec, id, texture, view, width, height, srgb) {
  const old = exec.textures.get(id);
  if (old && !old.external) old.texture?.destroy?.();
  exec.textures.set(id, {
    texture,
    view: view ?? texture.createView(),
    width: width || texture.width || 0,
    height: height || texture.height || 0,
    srgb: Boolean(srgb),
    external: true,
  });
  invalidateGroup1BindGroupCache(exec);
}

function detachExecutorExternalTexture(exec, id) {
  const old = exec.textures.get(id);
  if (old?.external) {
    exec.textures.delete(id);
    invalidateGroup1BindGroupCache(exec);
  }
}

function attachExecutorExternalVolume(exec, id, texture, view, width, height, depth) {
  const old = exec.volumes.get(id);
  const resolvedView = view ?? texture.createView({ dimension: "3d" });
  const w = width || texture.width || 0;
  const h = height || texture.height || 0;
  const d = depth || texture.depthOrArrayLayers || 0;
  if (
    old?.external &&
    old.texture === texture &&
    old.view === resolvedView &&
    old.width === w &&
    old.height === h &&
    old.depth === d
  ) {
    return;
  }
  if (old && !old.external) old.texture?.destroy?.();
  exec.volumes.set(id, {
    texture,
    view: resolvedView,
    width: w,
    height: h,
    depth: d,
    repeat: false,
    external: true,
  });
  invalidateGroup1BindGroupCache(exec);
}

function detachExecutorExternalVolume(exec, id) {
  const old = exec.volumes.get(id);
  if (old?.external) {
    exec.volumes.delete(id);
    invalidateGroup1BindGroupCache(exec);
  }
}

function uploadExecutorVolume(exec, id, width, height, depth, data, repeat) {
  const old = exec.volumes.get(id) ?? null;
  const next = uploadWgpuVolume(exec.device, width, height, depth, data, old, repeat);
  exec.volumes.set(id, next);
  if (next !== old) invalidateGroup1BindGroupCache(exec);
}

function ensureExecutorTarget(exec, id, width, height, format) {
  const old = exec.targets.get(id);
  if (old && old.width === width && old.height === height && old.format === format) return;
  if (old) {
    deleteWgpuTarget(old);
    invalidateGroup1BindGroupCache(exec);
  }
  exec.targets.set(id, createWgpuTarget(exec.device, width, height, format));
}

function uploadExecutorMesh(exec, id, vertices, indices, surface, lightmapUvs, skin = null) {
  const old = exec.meshes.get(id);
  if (old) {
    destroyWgpuMesh(old);
    exec.meshGeneration = (exec.meshGeneration ?? 0) + 1;
  }
  exec.meshes.set(id, createWgpuMesh(exec.device, vertices, indices, surface, lightmapUvs, skin));
}

function querySupportedCompressedFormats(device) {
  const f = device?.features;
  return {
    bc3: Boolean(f?.has?.("texture-compression-bc")),
    etc2: Boolean(f?.has?.("texture-compression-etc2")),
    astc: Boolean(f?.has?.("texture-compression-astc")),
  };
}

function consumeExecutorSegmentMiss(exec) {
  const miss = Boolean(exec.segmentMiss);
  exec.segmentMiss = false;
  return miss;
}

function runExecutorFrame(exec, words) {
  const reqs = scanWgpuFrameStream(exec, words);
  ensureFrameSlabs(exec, reqs);
  resetWgpuFrameState(exec);
  const frame = createWgpuFrameState(exec);
  forEachValidatedCommand(words, reqs.f32, (op, w, f, p, len) => {
    dispatchWgpuWord(exec, frame, op, w, f, p, len);
  });
  flushFrameEncoder(exec, frame, false);
}

/** WebGPU draw-command buffer executor at full API and visual parity with `WebGL2Executor`. */
export class WebGPUExecutor {
  /** Fetches all WGSL shader sources, configures the canvas context, and returns a ready executor. */
  static async create(canvas, adapter, device, options = {}) {
    if (!canvas || !device) throw new Error("WebGPU canvas and device are required");
    const sources = await loadWgslSources(options);
    const modules = new Map();
    // Verify shaders BEFORE calling canvas.getContext("webgpu") so a compile
    // error never locks the canvas against falling back to WebGL2.
    if (options.verifyShaders !== false) await precompileModules(device, modules, sources);
    const exec = new WebGPUExecutor(canvas, adapter, device, sources, { ...options, modules });
    if (options.prewarm !== false) {
      exec.prewarmPipelines(options.prewarmKeys);
    }
    return exec;
  }

  #pacer;

  constructor(canvas, adapter, device, sources, options = {}) {
    initExecutorResources(this, canvas, adapter, device, sources, options);
    this.#pacer = createWgpuFramePacer(device, (words) => runExecutorFrame(this, words));
  }

  /** Pre-compiles core PBR & HDR pass shader modules and checks compilation info. */
  async precompileCoreModules() {
    await precompileModules(this.device, this.modules, this.sources);
  }

  /** Compiles render pipeline variants asynchronously via `createRenderPipelineAsync`. */
  prewarmPipelines(keys = undefined) { return startExecutorPrewarm(this, keys); }

  /** Resolves once all in-flight asynchronous pipeline prewarm tasks have settled. */
  waitForPrewarm() { return this.prewarmPromise ?? Promise.resolve({ warmed: 0, failed: 0, total: 0 }); }

  /** Uploads (or replaces) mesh `id` (pos+norm, indices, optional UV+tangent, lightmap UVs, and skinning). */
  uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null, skin = null) {
    uploadExecutorMesh(this, id, vertices, indices, surface, lightmapUvs, skin);
  }

  /** Whether mesh `id` has been uploaded. */
  hasMesh(id) { return this.meshes.has(id); }

  /** Uploads (or replaces) RGBA8 / SRGB8_ALPHA8 2D texture `id` with mipmaps. */
  uploadTexture(id, width, height, pixels, srgb) {
    replaceWgpuTexture(this, id, createWgpuTexture(this.device, width, height, pixels, srgb));
  }

  /** Uploads (or updates in place) a 2D `rgba16float` texture `id` from packed binary16 `Uint16Array` words. */
  uploadHalfFloatTexture(id, width, height, halfPixels) {
    uploadExecutorHalfFloat(this, id, width, height, halfPixels);
  }

  /** Reports which GPU compressed texture formats (`bc3`, `etc2`, `astc`) this device supports. */
  supportedCompressedFormats() { return querySupportedCompressedFormats(this.device); }

  /** Uploads (or replaces) texture `id` from a pre-compressed GPU mip chain (`bc3`, `etc2`, `astc`). */
  uploadCompressedTexture(id, mips, formatTag, srgb) {
    replaceWgpuTexture(this, id, createWgpuCompressedTexture(this.device, mips, formatTag, srgb));
  }

  /** Uploads (or replaces) texture `id` from an explicit uncompressed RGBA8 mip chain. */
  uploadMipChainTexture(id, mips, srgb) {
    replaceWgpuTexture(this, id, createWgpuMipChainTexture(this.device, mips, srgb));
  }

  /** Allocates mipmapped GPU storage once for texture `id` at `topDim` with `levels`. */
  allocateStreamedTexture(id, formatTag, srgb, topDim, levels) {
    allocateWgpuStreamedSlot(this, id, formatTag, srgb, topDim, levels, replaceWgpuTexture);
  }

  /** Writes one mip level into a previously allocated streamed texture slot `id`. */
  writeStreamedLevel(id, level, mip) {
    writeWgpuStreamedSlot(this, id, level, mip, invalidateGroup1BindGroupCache);
  }

  /** Releases or shrinks streamed texture `id` (`keepTopDim > 0` reallocates smaller). */
  releaseStreamedTexture(id, keepTopDim = 0) {
    releaseWgpuStreamedSlot(this, id, keepTopDim, replaceWgpuTexture, invalidateGroup1BindGroupCache);
  }

  /** Attaches a GPU-resident `GPUTexture` directly to slot `id` with zero CPU readback. */
  attachExternalTexture(id, texture, view = null, width = 0, height = 0, srgb = false) {
    attachExecutorExternalTexture(this, id, texture, view, width, height, srgb);
  }

  detachExternalTexture(id) { detachExecutorExternalTexture(this, id); }
  hasExternalTexture(id) { return Boolean(this.textures.get(id)?.external); }

  /** Compatibility timer view mirroring `WebGL2Executor.gpuTimer` for paced demos. */
  get gpuTimer() { return { busy: () => false, lastMs: () => this.lastMeasuredGpuMs }; }

  /** Uploads (or refreshes in place) 3D density volume `id`. */
  uploadVolume(id, width, height, depth, data, repeat = false) {
    uploadExecutorVolume(this, id, width, height, depth, data, repeat);
  }

  /** Attaches a GPU-resident 3D `GPUTexture` directly to volume slot `id` with zero CPU readback. */
  attachExternalVolume(id, texture, view = null, width = 0, height = 0, depth = 0) {
    attachExecutorExternalVolume(this, id, texture, view, width, height, depth);
  }

  detachExternalVolume(id) { detachExecutorExternalVolume(this, id); }
  hasExternalVolume(id) { return Boolean(this.volumes.get(id)?.external); }

  /** Polls the latest completed GPU frame time in milliseconds, or `null`. */
  lastGpuMs() { return this.lastMeasuredGpuMs; }
  /** Polls the latest completed GPU frustum-cull compute time in milliseconds, or `null`. */
  lastCullGpuMsValue() { return this.lastCullGpuMs; }
  /** Reads back the GPU `DrawIndexedIndirectArgs` for cached static segment `segmentId`. */
  readSegmentIndirectArgs(segmentId) { return readSegmentIndirectArgs(this, segmentId); }
  /** Verifies GPU frustum-cull agreement with CPU `planes_intersect_aabb` and measures advisory Hi-Z occlusion potential. */
  evaluateSegmentCullAndHiz(segmentId = 0, opts = {}) { return evaluateSegmentCullAndHiz(this, segmentId, opts); }
  /** Returns and clears the production segment-miss flag set when an unknown segment replay occurs. */
  consumeSegmentMiss() { return consumeExecutorSegmentMiss(this); }
  /** Returns cumulative segment record/replay/re-record/cull dispatch counters. */
  getSegmentStats() { return { ...this.segmentStats }; }
  /** Resets cumulative segment counters. */
  resetSegmentStats() { this.segmentStats = { recorded: 0, replayed: 0, rerecorded: 0, cullDispatches: 0 }; }
  ensureGiEngine(options = {}) { return ensureExecutorGiEngine(this, options); }
  uploadTraceScene(bytes, options = {}) { return uploadExecutorTraceScene(this, bytes, options); }
  setRtGiEnabled(enabled) { setExecutorRtGiEnabled(this, enabled); }
  setGiQuality(quality = {}) { setExecutorGiQuality(this, quality); }
  setRtGiScale(scale) { setExecutorRtGiScale(this, scale); }
  invalidateGiLighting(frames = 3) { this.giEngine?.invalidateLightingHistory?.(frames); }
  isRtGiFrameActive() { return Boolean(this.rtGiEnabled && this.giEngine?.hasScene); }
  lastGiGpuMs() { return this.giEngine?.lastGiGpuMs ?? null; }
  lastGiStageMs() { return this.giEngine?.lastStageMs ?? null; }
  lastGiPerPassMs() { return this.giEngine?.lastPerPassMs ?? this.giEngine?.lastStageMs?.perPassMs ?? null; }
  lastGiRefitMs() { return this.giEngine?.lastRefitMs ?? null; }
  enableReadback(enabled = true) { this._canvasReadback = Boolean(enabled); }
  readPreTonemapHdr(targetId = this.lastPreTonemapTargetId) { return readWgpuPreTonemapHdr(this, targetId); }
  readCanvasRgba() { return readWgpuCanvasRgba(this); }
  startTimestampReadback() { startExecutorTimestampReadback(this); }
  ensureScreenDepth(width, height) { ensureExecutorScreenDepth(this, width, height); }
  ensureTargetValues(id, width, height, format) { ensureExecutorTarget(this, id, width, height, format); }
  ensureTarget(c) { ensureExecutorTarget(this, c.id, c.width, c.height, c.format); }

  getTarget(id) {
    const t = this.targets.get(id);
    if (!t) throw new CommandBufferError(`render target ${id} was never created`);
    return t;
  }

  /** Replays one draw-command buffer frame synchronously onto the WebGPU queue. */
  execute(words) {
    this.#pacer.invalidate();
    runExecutorFrame(this, words);
  }

  /** Resolves once the previous paced GPU frame's work has completed. */
  whenSlotFree() { return this.#pacer.whenSlotFree(); }

  /** Submits one paced frame and calls `onDone(now)` when GPU work finishes. */
  submitPaced(words, onDone) { return this.#pacer.submit(words, onDone); }

  /** Replays one frame asynchronously with at most one GPU frame in flight. */
  executePaced(words, onDone) { return this.#pacer.executePaced(words, onDone); }

  /** Releases all GPU buffers, textures, and query sets owned by this executor. */
  destroy() {
    this.#pacer.invalidate();
    destroyExecutorResources(this);
  }
}
