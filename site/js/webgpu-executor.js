// webgpu-executor.js — replays a simbiguity draw-command buffer with WebGPU.
//
// Drop-in peer of `WebGL2Executor` (`webgl2-executor.js`): replays the exact
// draw-command buffer produced by `crates/simbiguity-render/src/commands.rs`
// using hand-written WGSL shaders under `site/js/shaders/wgsl/`, core WebGPU
// 1.0 limits only (<= 16 textures per stage, zero optional features required,
// opportunistic `timestamp-query` telemetry).

import { CommandBufferError, decodeCommands } from "./command-decode.js";
import {
  countFrameRequirements,
  dispatchWgpuCommand,
  ensureFrameSlabs,
  flushFrameEncoder,
  resetWgpuFrameState,
} from "./wgpu-dispatch.js";
import { destroyExecutorResources, initExecutorResources } from "./wgpu-lifecycle.js";
import { createWgpuFramePacer } from "./wgpu-pace.js";
import {
  PROGRAM_LAYOUT_FAMILY,
  WGPU_PASS_PROGRAMS,
  WGSL_PROGRAMS,
  getOrCompileModule,
} from "./wgpu-pipelines.js";
import { readWgpuCanvasRgba, readWgpuPreTonemapHdr } from "./wgpu-readback.js";
import {
  ensureExecutorGiEngine,
  setExecutorGiQuality,
  setExecutorRtGiEnabled,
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
export { PROGRAM_LAYOUT_FAMILY, WGPU_PASS_PROGRAMS, WGSL_PROGRAMS } from "./wgpu-pipelines.js";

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

/** Loads all unique WGSL shader source files referenced by `WGSL_PROGRAMS`. */
export async function loadWgslSources(options = {}) {
  if (options.sources) return options.sources;
  const fetchImpl = options.fetchImpl ?? globalThis.fetch;
  const baseUrl = options.shaderBaseUrl ?? import.meta.url;
  const names = [...new Set(WGSL_PROGRAMS.flat())];
  const entries = await Promise.all(
    names.map(async (n) => [n, await fetchWgslText(n, baseUrl, fetchImpl)]),
  );
  return Object.fromEntries(entries);
}

async function precompileModules(device, modules, sources) {
  for (const name of EAGER_MODULES) {
    if (!sources[name]) continue;
    const mod = getOrCompileModule(device, modules, sources, name);
    if (typeof mod.getCompilationInfo !== "function") continue;
    const info = await mod.getCompilationInfo();
    const errs = info.messages.filter((m) => m.type === "error");
    if (errs.length > 0) {
      throw new Error(
        `WGSL shader ${name} failed to compile: ${errs.map((e) => `L${e.lineNum}:${e.linePos} ${e.message}`).join("; ")}`,
      );
    }
  }
}

function replaceWgpuTexture(exec, id, entry) {
  const old = exec.textures.get(id);
  if (old && !old.external) old.texture?.destroy?.();
  exec.textures.set(id, entry);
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

function runExecutorFrame(exec, words) {
  const cmds = decodeCommands(words);
  for (const c of cmds) if (c.op === "target") exec.ensureTarget(c);
  ensureFrameSlabs(exec, countFrameRequirements(cmds));
  resetWgpuFrameState(exec);
  const frame = {
    encoder: exec.device.createCommandEncoder(),
    pass: null,
    passSpec: null,
    screenTexture: null,
    screenView: null,
    drawCount: 0,
    instanceFloatCursor: 0,
    hasOps: false,
    timestampWritten: false,
    velocityRendered: false,
    giTs: null,
  };
  for (const c of cmds) dispatchWgpuCommand(exec, frame, c);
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
    return new WebGPUExecutor(canvas, adapter, device, sources, { ...options, modules });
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

  /** Uploads (or replaces) mesh `id` (pos+norm, indices, optional UV+tangent and lightmap UVs). */
  uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null) {
    const old = this.meshes.get(id);
    if (old) destroyWgpuMesh(old);
    this.meshes.set(id, createWgpuMesh(this.device, vertices, indices, surface, lightmapUvs));
  }

  /** Whether mesh `id` has been uploaded. */
  hasMesh(id) { return this.meshes.has(id); }

  /** Uploads (or replaces) RGBA8 / SRGB8_ALPHA8 2D texture `id` with mipmaps. */
  uploadTexture(id, width, height, pixels, srgb) {
    replaceWgpuTexture(this, id, createWgpuTexture(this.device, width, height, pixels, srgb));
  }

  /** Uploads (or updates in place) a 2D `rgba16float` texture `id` from packed binary16 `Uint16Array` words. */
  uploadHalfFloatTexture(id, width, height, halfPixels) {
    const prev = this.textures.get(id) ?? null;
    this.textures.set(id, uploadWgpuHalfFloat2d(this.device, width, height, halfPixels, prev));
  }

  /** Reports which GPU compressed texture formats (`bc3`, `etc2`, `astc`) this device supports. */
  supportedCompressedFormats() {
    const f = this.device?.features;
    return {
      bc3: Boolean(f?.has?.("texture-compression-bc")),
      etc2: Boolean(f?.has?.("texture-compression-etc2")),
      astc: Boolean(f?.has?.("texture-compression-astc")),
    };
  }

  /** Uploads (or replaces) texture `id` from a pre-compressed GPU mip chain (`bc3`, `etc2`, `astc`). */
  uploadCompressedTexture(id, mips, formatTag, srgb) {
    replaceWgpuTexture(this, id, createWgpuCompressedTexture(this.device, mips, formatTag, srgb));
  }

  /** Uploads (or replaces) texture `id` from an explicit uncompressed RGBA8 mip chain. */
  uploadMipChainTexture(id, mips, srgb) {
    replaceWgpuTexture(this, id, createWgpuMipChainTexture(this.device, mips, srgb));
  }

  /** Attaches a GPU-resident `GPUTexture` directly to slot `id` with zero CPU readback. */
  attachExternalTexture(id, texture, view = null, width = 0, height = 0, srgb = false) {
    attachExecutorExternalTexture(this, id, texture, view, width, height, srgb);
  }

  detachExternalTexture(id) {
    const old = this.textures.get(id);
    if (old?.external) this.textures.delete(id);
  }

  hasExternalTexture(id) { return Boolean(this.textures.get(id)?.external); }

  /** Compatibility timer view mirroring `WebGL2Executor.gpuTimer` for paced demos. */
  get gpuTimer() {
    return { busy: () => false, lastMs: () => this.lastMeasuredGpuMs };
  }

  /** Uploads (or refreshes in place) 3D density volume `id`. */
  uploadVolume(id, width, height, depth, data, repeat = false) {
    const old = this.volumes.get(id) ?? null;
    this.volumes.set(id, uploadWgpuVolume(this.device, width, height, depth, data, old, repeat));
  }

  /** Polls the latest completed GPU frame time in milliseconds, or `null`. */
  lastGpuMs() { return this.lastMeasuredGpuMs; }
  ensureGiEngine(options = {}) { return ensureExecutorGiEngine(this, options); }
  uploadTraceScene(bytes, options = {}) { return uploadExecutorTraceScene(this, bytes, options); }
  setRtGiEnabled(enabled) { setExecutorRtGiEnabled(this, enabled); }
  setGiQuality(quality = {}) { setExecutorGiQuality(this, quality); }
  isRtGiFrameActive() { return Boolean(this.rtGiEnabled && this.giEngine?.hasScene); }
  lastGiGpuMs() { return this.giEngine?.lastGiGpuMs ?? null; }
  lastGiStageMs() { return this.giEngine?.lastStageMs ?? null; }
  enableReadback(enabled = true) { this._canvasReadback = Boolean(enabled); }
  readPreTonemapHdr(targetId = this.lastPreTonemapTargetId) { return readWgpuPreTonemapHdr(this, targetId); }
  readCanvasRgba() { return readWgpuCanvasRgba(this); }

  startTimestampReadback() {
    startExecutorTimestampReadback(this);
  }

  ensureScreenDepth(width, height) {
    ensureExecutorScreenDepth(this, width, height);
  }

  ensureTarget(c) {
    const old = this.targets.get(c.id);
    if (old && old.width === c.width && old.height === c.height && old.format === c.format) return;
    if (old) deleteWgpuTarget(old);
    this.targets.set(c.id, createWgpuTarget(this.device, c.width, c.height, c.format));
  }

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

  /** Replays one frame asynchronously with at most one GPU frame in flight. */
  executePaced(words) { return this.#pacer.executePaced(words); }

  /** Releases all GPU buffers, textures, and query sets owned by this executor. */
  destroy() {
    this.#pacer.invalidate();
    destroyExecutorResources(this);
  }
}
