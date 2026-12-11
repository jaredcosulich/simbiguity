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

import {
  CommandBufferError, decodeCommands,
} from "./command-decode.js";
import {
  CLOUD_SHADOW_UNIT, FRESNEL_LUT_UNIT, HEIGHT_UNIT, LUT_UNIT, NEUTRAL, PROBE_UNIT, PROJECTOR_UNIT,
  attachCubeFace, attachShadowLayer, bindCloudShadowTarget, bindGradingLutAtlas, bindGrassBendAtlas,
  bindLightLutAtlas, bindOneProgramSamplers, bindPassTexture, bindProgramSamplers, bindShadowTarget,
  bindSkyIblAtlas, bindTerrainAtlas, bindTexturesSlot, bindUploadedMesh, bindUploadedTexture,
  bindUploadedVolume, clearBoundTarget, drawFullscreenPass, resetFrameTextures, setLightsUniform,
  updateUploadedMesh, uploadGradingLutAtlas, uploadGrassBendAtlas, uploadLightLutAtlas,
  uploadProbesAtlas, uploadSkyIblAtlas, uploadTerrainAtlas, upsertVolume,
} from "./gl-bindings.js";
import {
  createMesh, createTexture, drawInstanced, drawInstancedTransforms, setBlend, setCull, setDepth,
  setSurfaceDefaults, uploadVolumeTexture,
} from "./gl-ops.js";
import {
  HdrUnsupportedError, checkShader, createTarget, deleteTarget, finishProgram, getOrStartShader,
  linkProgram, startProgram, uploadProbeTexture,
} from "./gl-setup.js";
import { flushAndAwaitFence, isPaceFlushTarget } from "./gl-pace.js";
import { GpuTimer } from "./frame-pacer.js";

export {
  CommandBufferError, INSTANCE_TRANSFORM_STRIDE, LIGHT_STRIDE, MAGIC, MAX_LIGHTS, NO_TEXTURE, SCREEN, UNIFORMS, VERSION, decodeCommands,
} from "./command-decode.js";
export {
  CLOUD_SHADOW_UNIT, FRESNEL_LUT_UNIT, GRADING_LUT_UNIT, GRASS_BEND_UNIT, HEIGHT_UNIT, LUT_UNIT, PASS_SLOTS, PASS_UNITS, PROBE_UNIT, PROJECTOR_UNIT, SHADOW_CUBE_SLOTS, SHADOW_CUBE_UNIT,
  SHADOW_SAMPLER, SHADOW_UNIT, SKY_IBL_UNIT, TERRAIN_HEIGHT_UNIT, TEXTURE_SLOTS, VOLUME_UNIT,
} from "./gl-bindings.js";
export { HdrUnsupportedError } from "./gl-setup.js";
// Frame pacing lives beside the executor: one rAF loop, a frame-time
// histogram, GPU timer queries, and the dynamic-resolution safety net (frame-pacer.js).
export { FrameHistogram, FramePacer, GpuTimer, startFrameLoop } from "./frame-pacer.js";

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
  ["ocean.vert", "pbr.frag"],
  ["fullscreen.vert", "dof.frag"],
  ["fullscreen.vert", "motion_blur.frag"],
  ["mesh.vert", "velocity.frag"],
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
  const res = await fetch(new URL(`./shaders/${name}`, import.meta.url));
  if (!res.ok) throw new Error(`could not load shader ${name}: HTTP ${res.status}`);
  return res.text();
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
    // Pre-compile the shared core PBR + HDR/GI programs one per event-loop
    // turn so software WebGL2 backends never block the main thread, and compile
    // specialized scene programs (terrain, ocean, clouds, SSS, camera passes) lazily.
    const EAGER_PROGRAMS = [4, 5, 6, 7, 8, 9, 14, 15];
    const yieldTask = (ms = 0) => new Promise((r) => setTimeout(r, ms));
    const parallel = gl.getExtension("KHR_parallel_shader_compile");
    const shaders = new Map();
    const programs = new Array(PROGRAMS.length).fill(null);
    for (const i of EAGER_PROGRAMS) {
      const [vs, fs] = PROGRAMS[i];
      const label = `${vs}+${fs}`;
      const vsShader = getOrStartShader(gl, shaders, gl.VERTEX_SHADER, vs, sources);
      const fsShader = getOrStartShader(gl, shaders, gl.FRAGMENT_SHADER, fs, sources);
      const prog = startProgram(gl, vsShader, fsShader);
      if (parallel) {
        while (!gl.getProgramParameter(prog, parallel.COMPLETION_STATUS_KHR)) {
          await yieldTask(16);
        }
      }
      checkShader(gl, vsShader, label);
      checkShader(gl, fsShader, label);
      const entry = finishProgram(gl, prog, label);
      bindOneProgramSamplers(gl, entry.prog);
      programs[i] = entry;
      await yieldTask(0);
    }
    gl.useProgram(null);
    return new WebGL2Executor(gl, sources, { ...options, programs, shaders, samplersBound: true });
  }

  constructor(gl, sources, options = {}) {
    this.gl = gl;
    this.sources = sources;
    this.shaders = options.shaders ?? new Map();
    this.programs = options.lazyPrograms
      ? new Array(PROGRAMS.length).fill(null)
      : (options.programs ?? PROGRAMS.map(([vs, fs]) => linkProgram(gl, sources[vs], sources[fs], `${vs}+${fs}`)));
    this.meshes = new Map();
    this.textures = new Map();
    this.volumes = new Map();
    this.targets = new Map();
    this.terrain = null;
    this.grassBend = null;
    this.skyIbl = null;
    this.lightLut = null;
    this.gradingLut = null;
    this.instanceBuffer = gl.createBuffer();
    this.current = null;
    this.currentId = -1;
    this.bound = null;
    const ext = gl.getExtension("EXT_color_buffer_float");
    /** `true` when this browser can render HDR frames (half-float targets). */
    this.supportsHdr = options.floatTargets ?? Boolean(ext);
    /** Non-blocking GPU frame timer via EXT_disjoint_timer_query_webgl2 when available. */
    this.gpuTimer = new GpuTimer(gl);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    setSurfaceDefaults(gl);
    this.neutral = NEUTRAL.map((rgba, k) => createTexture(gl, 1, 1, new Uint8Array(rgba), k === 0));
    // Until a frame uploads probes, u_probes reads one dark texel.
    gl.activeTexture(gl.TEXTURE0 + PROBE_UNIT);
    this.probes = { tex: uploadProbeTexture(gl, 1, 1, new Float32Array(4)), width: 1, height: 1 };
    gl.activeTexture(gl.TEXTURE0);
    if (!options.samplersBound) bindProgramSamplers(gl, this.programs);
  }

  /**
   * Uploads (or replaces) mesh `id`: interleaved position+normal floats and
   * u32 triangle indices.
   */
  uploadMesh(id, vertices, indices, surface = null) {
    this.meshes.set(id, createMesh(this.gl, vertices, indices, surface));
  }

  /** Whether mesh `id` has been uploaded (a demo uploads each mesh once). */
  hasMesh(id) {
    return this.meshes.has(id);
  }

  /**
   * Uploads (or replaces) texture `id`: `width × height` RGBA8 texels,
   * rows from v = 0. `srgb` marks colour (decoded to linear on sampling).
   */
  uploadTexture(id, width, height, pixels, srgb) {
    const old = this.textures.get(id);
    if (old) this.gl.deleteTexture(old);
    this.textures.set(id, createTexture(this.gl, width, height, pixels, srgb));
  }

  /** Uploads (or refreshes in place) 3D density volume `id`. */
  uploadVolume(id, width, height, depth, data, repeat = false) {
    upsertVolume(this.gl, this.volumes, id, width, height, depth, data, uploadVolumeTexture, repeat);
  }

  /** Polls the latest completed GPU frame time in milliseconds, or `null`. */
  lastGpuMs() {
    return this.gpuTimer.poll();
  }

  /** Replays one frame. */
  execute(words) {
    this.#paceToken += 1;
    const gl = this.gl;
    const cmds = decodeCommands(words);
    this.gpuTimer.begin();

    // Pre-allocate all render targets before issuing any draws so
    // checkFramebufferStatus never stalls the main thread flushing earlier passes.
    for (const c of cmds) {
      if (c.op === "target") this.#ensureTarget(c);
    }

    // Every frame starts on the screen with nothing bound for a pass to
    // read, so no target can be both drawn into and sampled.
    this.#bindTarget(null);
    resetFrameTextures(gl, this.neutral[0]);
    gl.depthMask(true);
    setCull(gl, 0);

    for (const c of cmds) this.#execCommand(c);
    gl.bindVertexArray(null);
    this.#bindTarget(null);
    this.gpuTimer.end();
  }

  /**
   * Replays one frame while yielding to the browser event loop between
   * offscreen render passes (via non-blocking `fenceSync` polling). Every
   * offscreen pass completes before the final screen pass draws to the default
   * framebuffer, preventing software WebGL2 compositors (SwiftShader) from
   * stalling the main thread during `ReadPixels`.
   * @returns {Promise<boolean>} `true` if completed, `false` if superseded.
   */
  async executePaced(words) {
    const token = ++this.#paceToken;
    const gl = this.gl;
    const cmds = decodeCommands(words);
    this.gpuTimer.begin();

    for (const c of cmds) {
      if (c.op === "target") this.#ensureTarget(c);
    }

    this.#bindTarget(null);
    resetFrameTextures(gl, this.neutral[0]);
    gl.depthMask(true);
    setCull(gl, 0);

    let drawsSinceFlush = 0;
    for (const c of cmds) {
      if (drawsSinceFlush > 0 && this.bound !== null && c.op === "bindTarget") {
        if (c.id === null) {
          drawsSinceFlush = 0;
          await flushAndAwaitFence(gl);
          if (this.#paceToken !== token) return false;
        } else if (isPaceFlushTarget(c.id)) {
          drawsSinceFlush = 0;
          if (typeof gl.flush === "function") gl.flush();
        }
      }
      this.#execCommand(c);
      if (c.op === "draw" || c.op === "instanced" || c.op === "instancedXform" || c.op === "pass") {
        drawsSinceFlush += 1;
      }
    }
    gl.bindVertexArray(null);
    this.#bindTarget(null);
    this.gpuTimer.end();
    return true;
  }

  #paceToken = 0;

  #execCommand(c) {
    const gl = this.gl;
    switch (c.op) {
      case "clear": clearBoundTarget(gl, this.bound, c.rgba); break;
      case "viewport": gl.viewport(0, 0, c.width, c.height); break;
      case "viewportRect": gl.viewport(c.x, c.y, c.width, c.height); break;
      case "program":
        this.current = this.#program(c.id);
        this.currentId = c.id;
        gl.useProgram(this.current.prog);
        if (c.id === 7 && this.gradingLut) bindGradingLutAtlas(gl, this.gradingLut);
        if (c.id === 21 && this.terrain) bindTerrainAtlas(gl, this.terrain);
        if (c.id === 24 && this.grassBend) bindGrassBendAtlas(gl, this.grassBend);
        if (c.id === 15 && this.skyIbl) bindSkyIblAtlas(gl, this.skyIbl);
        if ((c.id === 4 || c.id === 21 || c.id === 22 || c.id === 24 || c.id === 25) && this.lightLut) {
          bindLightLutAtlas(gl, this.lightLut);
        }
        break;
      case "mat4": gl.uniformMatrix4fv(this.#loc(c.slot), false, c.value); break;
      case "vec4": gl.uniform4fv(this.#loc(c.slot), c.value); break;
      case "f32": gl.uniform1f(this.#loc(c.slot), c.value); break;
      case "lights": setLightsUniform(gl, this.current, c.count, c.value); break;
      case "mesh": bindUploadedMesh(gl, this.meshes, c.id); break;
      case "updateMesh": updateUploadedMesh(gl, this.meshes, c.id, c.vertices); break;
      case "textures": bindTexturesSlot(gl, this.textures, this.neutral, c.ids); break;
      case "draw": gl.drawElements(gl.TRIANGLES, c.count, gl.UNSIGNED_INT, c.first * 4); break;
      case "instanced": drawInstanced(gl, this.instanceBuffer, c); break;
      case "instancedXform": drawInstancedTransforms(gl, this.instanceBuffer, c); break;
      case "terrain": this.terrain = uploadTerrainAtlas(gl, this.terrain, c); break;
      case "grass": this.grassBend = uploadGrassBendAtlas(gl, this.grassBend, c); break;
      case "skyIbl": this.skyIbl = uploadSkyIblAtlas(gl, this.skyIbl, c); break;
      case "lightLut": this.lightLut = uploadLightLutAtlas(gl, this.lightLut, c); break;
      case "gradingLut": this.gradingLut = uploadGradingLutAtlas(gl, this.gradingLut, c); break;
      case "blend": setBlend(gl, c.mode); break;
      case "depth": setDepth(gl, c.test, c.write); break;
      case "cull": setCull(gl, c.mode); break;
      case "target": this.#ensureTarget(c); break;
      case "bindTarget": this.#bindTarget(c.id === null ? null : this.#target(c.id)); break;
      case "bindTexture": bindPassTexture(gl, this.#target(c.target), c.unit, c.attachment, c.target); break;
      case "cubeFace": this.bound = attachCubeFace(gl, this.#target(c.target), c.target, c.face); break;
      case "shadowLayer": this.bound = attachShadowLayer(gl, this.#target(c.target), c.target, c.layer); break;
      case "shadow": bindShadowTarget(gl, this.#target(c.target), c.slot, c.target); break;
      case "volume": bindUploadedVolume(gl, this.volumes, c.id); break;
      case "projector": bindUploadedTexture(gl, this.textures, c.id, PROJECTOR_UNIT); break;
      case "probes": this.probes = uploadProbesAtlas(gl, this.probes, c); break;
      case "lut": bindUploadedTexture(gl, this.textures, c.id, LUT_UNIT); break;
      case "fresnelLut": bindUploadedTexture(gl, this.textures, c.id, FRESNEL_LUT_UNIT); break;
      case "heightMap": bindUploadedTexture(gl, this.textures, c.id, HEIGHT_UNIT); break;
      case "cloudShadow": bindCloudShadowTarget(gl, this.#target(c.target), c.target); break;
      case "pass": drawFullscreenPass(gl, PASS_PROGRAMS, this.currentId, c.id); break;
    }
  }

  /** Allocates target `c.id`, or reallocates it if its size or format changed. */
  #ensureTarget(c) {
    if (!this.supportsHdr) throw new HdrUnsupportedError();
    const old = this.targets.get(c.id);
    if (old && old.width === c.width && old.height === c.height && old.format === c.format) return;
    if (old) deleteTarget(this.gl, old);
    this.targets.set(c.id, createTarget(this.gl, c.width, c.height, c.format));
  }

  #target(id) {
    const t = this.targets.get(id);
    if (!t) throw new CommandBufferError(`render target ${id} was never created`);
    return t;
  }

  #bindTarget(t) {
    this.bound = t;
    this.gl.bindFramebuffer(this.gl.FRAMEBUFFER, t ? t.fbo : null);
  }

  #program(id) {
    if (id < 0 || id >= PROGRAMS.length) {
      throw new CommandBufferError(`unknown program ${id}`);
    }
    let entry = this.programs[id];
    if (!entry) {
      const [vs, fs] = PROGRAMS[id];
      const label = `${vs}+${fs}`;
      const gl = this.gl;
      const vsShader = checkShader(gl, getOrStartShader(gl, this.shaders, gl.VERTEX_SHADER, vs, this.sources), label);
      const fsShader = checkShader(gl, getOrStartShader(gl, this.shaders, gl.FRAGMENT_SHADER, fs, this.sources), label);
      const prog = startProgram(gl, vsShader, fsShader);
      entry = finishProgram(gl, prog, label);
      bindOneProgramSamplers(gl, entry.prog);
      this.programs[id] = entry;
    }
    return entry;
  }

  #loc(slot) {
    if (!this.current) throw new CommandBufferError("uniform set before any program");
    return this.current.loc[slot] ?? null;
  }
}
