// webgpu-executor.js — replays a simbiguity draw-command buffer with WebGPU.
//
// Drop-in peer of `WebGL2Executor` (`webgl2-executor.js`): replays the exact
// draw-command buffer produced by `crates/simbiguity-render/src/commands.rs`
// using hand-written WGSL shaders under `site/js/shaders/wgsl/`, core WebGPU
// 1.0 limits only (<= 16 textures per stage, zero optional features required,
// opportunistic `timestamp-query` telemetry).

import { forEachValidatedCommand } from "./command-decode.js";
import { invalidateGroup1BindGroupCache } from "./wgpu-bindgroups.js";
import { dispatchWgpuWord, scanWgpuFrameStream } from "./wgpu-dispatch.js";
import { installWgpuExecutorMethods } from "./wgpu-executor-methods.js";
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
  createWgpuCompressedTexture,
  createWgpuMesh,
  createWgpuMipChainTexture,
  createWgpuTexture,
  destroyWgpuMesh,
  updateWgpuMeshWear,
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

/** Loads WGSL shader source files referenced by `WGSL_PROGRAMS` (or `options.wgslShaderNames`) plus compute shaders. */
export async function loadWgslSources(options = {}) {
  if (options.sources) return options.sources;
  const fetchImpl = options.fetchImpl ?? globalThis.fetch;
  const baseUrl = options.shaderBaseUrl ?? import.meta.url;
  const requested = options.wgslShaderNames ?? options.shaderNames;
  const names =
    Array.isArray(requested) && requested.length > 0
      ? [...new Set(requested)]
      : [...new Set([...WGSL_PROGRAMS.flat(), "cull.wgsl"])];
  const entries = await Promise.all(
    names.map(async (n) => [n, await fetchWgslText(n, baseUrl, fetchImpl)]),
  );
  return Object.fromEntries(entries);
}

async function precompileModules(device, modules, sources, moduleNames = EAGER_MODULES) {
  const list = Array.isArray(moduleNames) ? moduleNames : EAGER_MODULES;
  const entries = [];
  for (const name of list) {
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

function uploadExecutorHalfFloat(exec, id, width, height, halfPixels) {
  const prev = exec.textures.get(id) ?? null;
  const next = uploadWgpuHalfFloat2d(exec.device, width, height, halfPixels, prev);
  exec.textures.set(id, next);
  if (next !== prev) invalidateGroup1BindGroupCache(exec);
}

function uploadExecutorVolume(exec, id, width, height, depth, data, repeat) {
  const old = exec.volumes.get(id) ?? null;
  const next = uploadWgpuVolume(exec.device, width, height, depth, data, old, repeat);
  exec.volumes.set(id, next);
  if (next !== old) invalidateGroup1BindGroupCache(exec);
}

function uploadExecutorMesh(exec, id, vertices, indices, surface, lightmapUvs, skin = null, wear = null) {
  const old = exec.meshes.get(id);
  if (old) {
    destroyWgpuMesh(old);
    exec.meshGeneration = (exec.meshGeneration ?? 0) + 1;
  }
  exec.meshes.set(id, createWgpuMesh(exec.device, vertices, indices, surface, lightmapUvs, skin, wear));
}

function querySupportedCompressedFormats(device) {
  const f = device?.features;
  return {
    bc3: Boolean(f?.has?.("texture-compression-bc")),
    etc2: Boolean(f?.has?.("texture-compression-etc2")),
    astc: Boolean(f?.has?.("texture-compression-astc")),
  };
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
    if (options.verifyShaders !== false) {
      await precompileModules(device, modules, sources, options.eagerModules);
    }
    const exec = new WebGPUExecutor(canvas, adapter, device, sources, { ...options, modules });
    if (options.prewarm !== false) {
      const prewarmKeys =
        typeof options.prewarmKeys === "function"
          ? options.prewarmKeys(exec.format)
          : options.prewarmKeys;
      exec.prewarmPipelines(prewarmKeys);
    }
    return exec;
  }

  #pacer;

  constructor(canvas, adapter, device, sources, options = {}) {
    initExecutorResources(this, canvas, adapter, device, sources, options);
    this.#pacer = createWgpuFramePacer(device, (words) => runExecutorFrame(this, words));
  }

  async precompileCoreModules() { await precompileModules(this.device, this.modules, this.sources); }
  prewarmPipelines(keys = undefined) { return startExecutorPrewarm(this, keys); }
  waitForPrewarm() { return this.prewarmPromise ?? Promise.resolve({ warmed: 0, failed: 0, total: 0 }); }
  /** Uploads (or replaces) mesh `id` (pos+norm, indices, optional UV+tangent, lightmap UVs, skinning, and wear). */
  uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null, skin = null, wear = null) {
    uploadExecutorMesh(this, id, vertices, indices, surface, lightmapUvs, skin, wear);
  }

  /** Updates mesh `id`'s normalized RGBA8 wear stream in place without rebuilding GPU buffers or bundles. */
  updateMeshWear(id, wear) {
    const mesh = this.meshes.get(id);
    if (!mesh) return false;
    return updateWgpuMeshWear(this.device, mesh, wear);
  }
  hasMesh(id) { return this.meshes.has(id); }
  uploadTexture(id, width, height, pixels, srgb) {
    replaceWgpuTexture(this, id, createWgpuTexture(this.device, width, height, pixels, srgb));
  }
  uploadHalfFloatTexture(id, width, height, halfPixels) { uploadExecutorHalfFloat(this, id, width, height, halfPixels); }
  supportedCompressedFormats() { return querySupportedCompressedFormats(this.device); }
  uploadCompressedTexture(id, mips, formatTag, srgb) {
    replaceWgpuTexture(this, id, createWgpuCompressedTexture(this.device, mips, formatTag, srgb));
  }
  uploadMipChainTexture(id, mips, srgb) {
    replaceWgpuTexture(this, id, createWgpuMipChainTexture(this.device, mips, srgb));
  }
  allocateStreamedTexture(id, formatTag, srgb, topDim, levels) {
    allocateWgpuStreamedSlot(this, id, formatTag, srgb, topDim, levels, replaceWgpuTexture);
  }
  writeStreamedLevel(id, level, mip) { writeWgpuStreamedSlot(this, id, level, mip, invalidateGroup1BindGroupCache); }
  releaseStreamedTexture(id, keepTopDim = 0) {
    releaseWgpuStreamedSlot(this, id, keepTopDim, replaceWgpuTexture, invalidateGroup1BindGroupCache);
  }
  /** Compatibility timer view mirroring `WebGL2Executor.gpuTimer` for paced demos. */
  get gpuTimer() { return { busy: () => false, lastMs: () => this.lastMeasuredGpuMs }; }
  uploadVolume(id, width, height, depth, data, repeat = false) {
    uploadExecutorVolume(this, id, width, height, depth, data, repeat);
  }
  /** Replays one draw-command buffer frame synchronously onto the WebGPU queue. */
  execute(words) {
    this.#pacer.invalidate();
    runExecutorFrame(this, words);
  }

  /** Resolves once the previous paced GPU frame's work has completed. */
  whenSlotFree() { return this.#pacer.whenSlotFree(); }
  submitPaced(words, onDone) { return this.#pacer.submit(words, onDone); }
  executePaced(words, onDone) { return this.#pacer.executePaced(words, onDone); }
  destroy() { this.#pacer.invalidate(); destroyExecutorResources(this); }
}

installWgpuExecutorMethods(WebGPUExecutor.prototype);
