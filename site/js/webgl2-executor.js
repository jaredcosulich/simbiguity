// webgl2-executor.js — replays a simbiguity draw-command buffer with WebGL2.
//
// Rust (crates/simbiguity-render) decides everything about a frame: draw
// order, matrices, colours, blend state, and for HDR frames the render
// targets, their sizes, the bloom chain and the tone-map pass
// (crates/simbiguity-render/src/pipeline.rs). This file only turns those
// words into GL calls. It has no scene, no camera and no logic of its own.
//
//   const exec = await WebGL2Executor.create(canvas.getContext("webgl2"));
//   exec.uploadMesh(0, vertices /* Float32Array */, indices /* Uint32Array */);
//   exec.uploadVolume(0, w, h, d, densities /* Uint8Array, x fastest */);
//   exec.execute(words /* Uint32Array from any bridge's …_encode */);
//
// The byte layout is documented in crates/simbiguity-render/src/commands.rs;
// decoding lives in command-decode.js and GL setup in gl-setup.js.

import { takeEarlyText } from "./early-start.js";
import {
  CommandBufferError, forEachValidatedCommand, validateCommandStream,
} from "./command-decode.js";
import { resetFrameTextures, upsertVolume } from "./gl-bindings.js";
import {
  allocateGlStreamedSlot,
  releaseGlStreamedSlot,
  writeGlStreamedSlot,
} from "./gl-streamed-texture.js";
import {
  createCompressedTexture,
  createMesh,
  createMipChainTexture,
  createTexture,
  probeGlCompressedFormats,
  setCull,
  uploadHalfFloatTexture,
  uploadVolumeTexture,
} from "./gl-ops.js";
import { readCanvasRgbaFrame, readPreTonemapHdrFrame } from "./gl-readback.js";
import { HdrUnsupportedError, createTarget, deleteTarget, linkProgram, uploadProbeTexture } from "./gl-setup.js";
import {
  compileEagerPrograms,
  compileProgramAsync,
  dispatchGlWord,
  getOrCompileProgram,
  initExecutorGlState,
  resetGlFrameTracking,
  runPacedStream,
} from "./webgl2-dispatch.js";
import { GpuTimer } from "./frame-pacer.js";

export {
  CommandBufferError, INSTANCE_TRANSFORM_STRIDE, LIGHT_STRIDE, MAGIC, MAX_BONES, MAX_LIGHTS, NO_TEXTURE, SCREEN, SKIN_STRIDE, UNIFORMS, VERSION, decodeCommands,
} from "./command-decode.js";
export {
  BAKED_ATLAS_UNIT,
  CLOUD_DETAIL_UNIT,
  CLOUD_SHADOW_UNIT, FRESNEL_LUT_UNIT, GRADING_LUT_UNIT, GRASS_BEND_UNIT, HEIGHT_UNIT, LUT_UNIT, PASS_SLOTS, PASS_UNITS, PROBE_UNIT, PROJECTOR_UNIT, REFL_PROBES_UNIT, SHADOW_CUBE_SLOTS, SHADOW_CUBE_UNIT,
  SHADOW_SAMPLER, SHADOW_UNIT, SKY_IBL_UNIT, TERRAIN_HEIGHT_UNIT, TEXTURE_SLOTS, VOLUME_UNIT,
} from "./gl-bindings.js";
export { HdrUnsupportedError } from "./gl-setup.js";
// Frame pacing lives beside the executor: one rAF loop, a frame-time
// histogram, GPU timer queries, and the dynamic-resolution safety net (frame-pacer.js).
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

/** Shader sources per program id (Rust's `Program`), relative to this module. */
export const PROGRAMS = Object.freeze([
  ["mesh.vert", "unlit.frag"],
  ["mesh.vert", "lit.frag"],
  ["mesh.vert", "glow.frag"],
  ["instanced.vert", "instanced.frag"],
  ["mesh.vert", "pbr.frag"],
  ["fullscreen.vert", "bloom_down.frag"],
  ["fullscreen.vert", "bloom_up.frag"],
  ["fullscreen.vert", "composite.frag"],
  ["mesh.vert", "depth.frag"],
  ["fullscreen.vert", "taa.frag"],
  ["fullscreen.vert", "air.frag"],
  ["fullscreen.vert", "air_apply.frag"],
  ["instanced.vert", "motes.frag"],
  ["mesh.vert", "volume.frag"],
  ["fullscreen.vert", "gtao.frag"],
  ["fullscreen.vert", "ssr.frag"],
  ["mesh.vert", "transmission.frag"],
  ["fullscreen.vert", "sss.frag"],
  ["fullscreen.vert", "clouds.frag"],
  ["fullscreen.vert", "cloud_apply.frag"],
  ["fullscreen.vert", "cloud_shadow.frag"],
  ["terrain.vert", "pbr.frag"],
  ["instanced_xform.vert", "pbr.frag"],
  ["impostor.vert", "impostor.frag"],
  ["grass.vert", "grass.frag"],
  ["ocean.vert", "water.frag"],
  ["fullscreen.vert", "dof.frag"],
  ["fullscreen.vert", "motion_blur.frag"],
  ["mesh.vert", "velocity.frag"],
  ["instanced_depth.vert", "depth.frag"],
  ["mesh_skinned.vert", "pbr.frag"],
  ["mesh_skinned.vert", "depth.frag"],
  ["fullscreen.vert", "glare.frag"],
  ["fullscreen.vert", "air_inject.frag"],
  ["fullscreen.vert", "air_integrate.frag"],
]);

/**
 * The full-screen program ids: every program drawn with fullscreen.vert
 * (bloom down/up, tone map, the TAA resolve, the two air passes and the
 * two indirect light passes — 5, 6, 7, 9, 10, 11, 14 and 15; the shadow
 * depth program 8 and the dust motes 12 draw meshes).
 */
export const PASS_PROGRAMS = Object.freeze(
  new Set(PROGRAMS.flatMap(([vs], id) => (vs === "fullscreen.vert" ? [id] : []))),
);

async function fetchText(name) {
  const url = new URL(`./shaders/${name}`, import.meta.url);
  const early = takeEarlyText(url);
  if (early) {
    try {
      return await early;
    } catch {
      // Fall back to on-demand fetch when the early shader request fails.
    }
  }
  const res = await fetch(url);
  if (!res.ok) throw new Error(`could not load shader ${name}: HTTP ${res.status}`);
  return res.text();
}

function beginFrameStream(exec, words) {
  const gl = exec.gl;
  const f32 = validateCommandStream(words, (op, w, _f, p) => {
    if (op === 15) exec.ensureTargetValues(w[p], w[p + 1], w[p + 2], w[p + 3]);
  });
  exec.gpuTimer.begin();
  exec.bindTarget(null);
  resetFrameTextures(gl, exec.neutral[0]);
  resetGlFrameTracking(exec);
  gl.depthMask(true);
  setCull(gl, 0);
  return f32;
}

function endFrame(exec) {
  exec.gl.bindVertexArray(null);
  exec._boundMeshId = -1;
  exec.bindTarget(null);
  exec.gpuTimer.end();
}

function replaceGlTexture(exec, id, tex) {
  const old = exec.textures.get(id);
  if (old && old !== tex) exec.gl.deleteTexture(old);
  exec.textures.set(id, tex);
  exec._halfFloatMeta?.delete(id);
  exec._boundTex0 = null;
  exec._boundTex1 = null;
  exec._boundTex2 = null;
}

function initWebGL2ExecutorFields(exec, gl, sources, options) {
  exec.gl = gl;
  exec.sources = sources;
  exec.shaders = options.shaders ?? new Map();
  exec.programs = options.lazyPrograms
    ? new Array(PROGRAMS.length).fill(null)
    : (options.programs ?? PROGRAMS.map(([vs, fs]) => linkProgram(gl, sources[vs], sources[fs], `${vs}+${fs}`)));
  exec.meshes = new Map();
  exec.textures = new Map();
  exec._halfFloatMeta = new Map();
  exec.volumes = new Map();
  exec.targets = new Map();
  exec.terrain = null;
  exec.grassBend = null;
  exec.skyIbl = null;
  exec.reflProbes = null;
  exec.lightLut = null;
  exec.gradingLut = null;
  exec.cloudDetail = null;
  exec.instanceBuffer = gl.createBuffer();
  exec.current = null;
  exec.currentId = -1;
  exec.bound = null;
  exec.lastPreTonemapTargetId = null;
  const ext = gl.getExtension("EXT_color_buffer_float");
  exec.supportsHdr = options.floatTargets ?? Boolean(ext);
  exec.gpuTimer = new GpuTimer(gl);
  initExecutorGlState(exec, gl, options);
  if (typeof globalThis !== "undefined") {
    globalThis.__simbiguityLastExecutor = exec;
  }
}

/** Uploads or refreshes a 2D RGBA16F texture on `exec`, invalidating cached texture bindings. */
export function uploadGlHalfFloatTexture(exec, id, width, height, halfPixels) {
  const prevTex = exec.textures.get(id) ?? null;
  const prevMeta = exec._halfFloatMeta.get(id) ?? null;
  const same = Boolean(prevTex && prevMeta && prevMeta.width === width && prevMeta.height === height);
  if (prevTex && !same) exec.gl.deleteTexture(prevTex);
  const tex = uploadHalfFloatTexture(exec.gl, width, height, halfPixels, same ? prevTex : null, same);
  exec.textures.set(id, tex);
  exec._halfFloatMeta.set(id, { width, height });
  exec._boundTex0 = null;
  if (!same) {
    exec._boundTex1 = null;
    exec._boundTex2 = null;
  }
}

/** Creates or resizes an HDR offscreen render target on `exec`, throwing if float targets lack support. */
export function ensureGlTarget(exec, id, width, height, format) {
  if (!exec.supportsHdr) throw new HdrUnsupportedError();
  const old = exec.targets.get(id);
  if (old && old.width === width && old.height === height && old.format === format) return;
  if (old) deleteTarget(exec.gl, old);
  exec.targets.set(id, createTarget(exec.gl, width, height, format));
  exec._boundTex0 = null;
}

function uploadGlCausticMap(exec, width, height, floats) {
  const prev = exec.causticMap;
  const same = Boolean(prev && prev.width === width && prev.height === height);
  const tex = uploadProbeTexture(exec.gl, width, height, floats, prev?.tex ?? null, same);
  exec.causticMap = { tex, width, height };
}

function getGlCausticStats(exec) {
  return {
    active: Boolean(exec.causticMap && (exec._causticBound ?? true)),
    resolution: exec.causticMap?.width ?? 0,
    rebuildCount: exec._causticRebuildCount ?? 0,
    lastRebuildGpuMs: null,
    lastRevisionKey: exec._lastCausticRevisionKey ?? null,
  };
}

export class WebGL2Executor {
  /**
   * Compiles the built-in programs and returns a ready executor.
   * `options.floatTargets = false` behaves as if the browser lacked
   * EXT_color_buffer_float (to show what such a browser would see).
   * @param {WebGL2RenderingContext} gl
   * @param {{ floatTargets?: boolean }} [options]
   */
  static async create(gl, options = {}) {
    if (!gl) throw new Error("WebGL2 is not available in this browser");
    const names = [...new Set(PROGRAMS.flat())];
    const sources = Object.fromEntries(await Promise.all(names.map(async (n) => [n, await fetchText(n)])));
    const { programs, shaders } = await compileEagerPrograms(gl, PROGRAMS, sources);
    return new WebGL2Executor(gl, sources, { ...options, programs, shaders, samplersBound: true });
  }

  constructor(gl, sources, options = {}) {
    initWebGL2ExecutorFields(this, gl, sources, options);
  }

  /** Uploads (or replaces) mesh `id` (pos+norm, indices, optional surface/lightmap/skin). */
  uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null, skin = null) {
    this.meshes.set(id, createMesh(this.gl, vertices, indices, surface, lightmapUvs, skin));
    this._boundMeshId = -1;
  }
  /** Whether mesh `id` has been uploaded (a demo uploads each mesh once). */
  hasMesh(id) { return this.meshes.has(id); }
  /** Uploads (or replaces) texture `id`: `width × height` RGBA8 texels (`srgb` decodes to linear). */
  uploadTexture(id, width, height, pixels, srgb) {
    replaceGlTexture(this, id, createTexture(this.gl, width, height, pixels, srgb));
  }
  /** Uploads (or refreshes in place) a 2D `RGBA16F` half-float texture `id` from `Uint16Array`. */
  uploadHalfFloatTexture(id, width, height, halfPixels) { uploadGlHalfFloatTexture(this, id, width, height, halfPixels); }
  /** Reports which GPU compressed texture formats (`bc3`, `etc2`, `astc`) this context supports. */
  supportedCompressedFormats() {
    const { bc3, etc2, astc } = probeGlCompressedFormats(this.gl);
    return { bc3, etc2, astc };
  }
  /** Uploads (or replaces) texture `id` from a pre-compressed GPU mip chain (`bc3`, `etc2`, `astc`). */
  uploadCompressedTexture(id, mips, formatTag, srgb) {
    replaceGlTexture(this, id, createCompressedTexture(this.gl, mips, formatTag, srgb));
  }
  /** Uploads (or replaces) texture `id` from an explicit uncompressed RGBA8 mip chain. */
  uploadMipChainTexture(id, mips, srgb) {
    replaceGlTexture(this, id, createMipChainTexture(this.gl, mips, srgb));
  }
  /** Allocates immutable mipmapped GPU storage once for texture `id` at `topDim` with `levels`. */
  allocateStreamedTexture(id, formatTag, srgb, topDim, levels) {
    allocateGlStreamedSlot(this, id, formatTag, srgb, topDim, levels, replaceGlTexture);
  }
  /** Uploads one mip level into a previously allocated streamed texture slot `id`. */
  writeStreamedLevel(id, level, mip) { writeGlStreamedSlot(this, id, level, mip); }
  /** Releases or shrinks streamed texture `id` (`keepTopDim > 0` reallocates smaller). */
  releaseStreamedTexture(id, keepTopDim = 0) { releaseGlStreamedSlot(this, id, keepTopDim, replaceGlTexture); }
  /** Uploads (or refreshes in place) 3D density volume `id`. */
  uploadVolume(id, width, height, depth, data, repeat = false) {
    upsertVolume(this.gl, this.volumes, id, width, height, depth, data, uploadVolumeTexture, repeat);
  }
  /** Uploads (or refreshes in place) the CPU-traced RGBA float light-space caustic ratio map. */
  uploadCausticMap(width, height, floats) { uploadGlCausticMap(this, width, height, floats); }
  /** Reports caustic map status for the WebGL2 CPU fallback path. */
  causticStats() { return getGlCausticStats(this); }
  /** Polls the latest completed GPU frame time in milliseconds, or `null`. */
  lastGpuMs() { return this.gpuTimer.poll(); }
  /** Reads the last pre-tonemap HDR offscreen target as top-down linear RGB floats. */
  readPreTonemapHdr() { return readPreTonemapHdrFrame(this); }
  /** Reads the tone-mapped default canvas framebuffer as top-down RGBA8 bytes. */
  readCanvasRgba() { return readCanvasRgbaFrame(this); }

  /** Replays one frame. */
  execute(words) {
    this.#paceToken += 1;
    const f32 = beginFrameStream(this, words);
    forEachValidatedCommand(words, f32, (op, w, f, p, len) => {
      dispatchGlWord(this, PASS_PROGRAMS, op, w, f, p, len);
    });
    endFrame(this);
  }

  /** Replays one frame while yielding between offscreen passes. */
  async executePaced(words) {
    const token = ++this.#paceToken;
    // Snapshot transferable worker command buffers so ping-pong recycling cannot
    // detach ArrayBuffers backing decoded subarrays (grass, skyIbl, gradingLut)
    // across async pass yields.
    if (ArrayBuffer.isView(words) && words.buffer.byteLength === 0) return false;
    const owned = words instanceof Uint32Array ? words.slice() : words;
    const f32 = beginFrameStream(this, owned);
    const done = await runPacedStream(this, PASS_PROGRAMS, owned, f32, () => this.#paceToken === token);
    if (!done) return false;
    endFrame(this);
    return true;
  }

  #paceToken = 0;

  ensureTargetValues(id, width, height, format) {
    ensureGlTarget(this, id, width, height, format);
  }

  ensureTarget(c) {
    this.ensureTargetValues(c.id, c.width, c.height, c.format);
  }

  getTarget(id) {
    const t = this.targets.get(id);
    if (!t) throw new CommandBufferError(`render target ${id} was never created`);
    return t;
  }

  bindTarget(t) {
    this.bound = t;
    this.gl.bindFramebuffer(this.gl.FRAMEBUFFER, t ? t.fbo : null);
  }

  getProgram(id) { return getOrCompileProgram(this, PROGRAMS, id); }

  async ensureProgramAsync(id) { return compileProgramAsync(this, PROGRAMS, id); }

  uniformLoc(slot) {
    if (!this.current) throw new CommandBufferError("uniform set before any program");
    return this.current.loc[slot] ?? null;
  }
}
