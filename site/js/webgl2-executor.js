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
  CommandBufferError, NO_TEXTURE, TARGET_GI_SCENE, TARGET_SCENE, TARGET_SHADOW, TARGET_SHADOW_CUBE, decodeCommands,
} from "./command-decode.js";
import {
  createMesh, createTexture, drawInstanced, setBlend, setCull, setDepth, setSurfaceDefaults,
  updateMeshVertices, uploadVolumeTexture,
} from "./gl-ops.js";
import {
  HdrUnsupportedError, colorImages, createTarget, deleteTarget, linkProgram, uploadProbeTexture,
} from "./gl-setup.js";

export {
  CommandBufferError, LIGHT_STRIDE, MAGIC, MAX_LIGHTS, NO_TEXTURE, SCREEN, UNIFORMS, VERSION, decodeCommands,
} from "./command-decode.js";
export { HdrUnsupportedError } from "./gl-setup.js";
// Frame pacing lives beside the executor: one rAF loop, a frame-time
// histogram and the dynamic-resolution safety net (frame-pacer.js).
export { FrameHistogram, FramePacer, startFrameLoop } from "./frame-pacer.js";

/**
 * The sampler each BindTextures slot feeds, in slot order. Texture unit
 * `k` serves slot `k`.
 */
export const TEXTURE_SLOTS = Object.freeze(["u_albedoMap", "u_metalRoughMap", "u_normalMap"]);

/**
 * The samplers a full-screen pass reads, by BindTexture unit: 0, 1 and 2
 * (TAA reads the scene, its history and the scene's depth), and 3 and 4
 * (the indirect light pass also reads the occlusion and the indirect
 * light).
 */
export const PASS_SLOTS = Object.freeze(["u_src0", "u_src1", "u_src2", "u_src3", "u_src4"]);

/**
 * The GL texture unit behind each PASS_SLOTS entry. Slots 3 and 4 sit
 * above the shadow and volume units, so a pass can read them while the
 * shadow maps stay bound (the air pass reads both).
 */
export const PASS_UNITS = Object.freeze([0, 1, 2, 13, 14]);

/**
 * The texture unit the probes' atlas (`u_probes`) is bound on: unit 15,
 * the last of the 16 every WebGL2 fragment shader is guaranteed, because
 * every lower one has a job (the projector's picture holds 12). The atlas
 * stays bound across frames, so no other command may share its unit.
 */
export const PROBE_UNIT = 15;

/**
 * The samplers the PBR shader reads shadow slot `s` through: a flat map
 * (sun, spot) on unit `SHADOW_UNIT + s`, or a point light's cube on unit
 * `SHADOW_CUBE_UNIT + s`. Separate units, because one unit cannot serve a
 * 2D sampler and a cube sampler in the same draw.
 */
export const SHADOW_SLOTS = Object.freeze(["u_shadow0", "u_shadow1", "u_shadow2", "u_shadow3"]);
export const SHADOW_CUBE_SLOTS = Object.freeze(["u_shadowCube0", "u_shadowCube1", "u_shadowCube2", "u_shadowCube3"]);
export const SHADOW_UNIT = 3;
export const SHADOW_CUBE_UNIT = 7;

/**
 * The texture unit the volume program samples its 3D density grid
 * (`u_volume`) through. BindVolume binds a volume's 3D texture here.
 */
export const VOLUME_UNIT = 11;

/**
 * The texture unit the PBR shader reads a projector light's picture
 * (`u_projMap`) from. BindProjector binds an uploaded texture here; with
 * none bound it samples white.
 */
export const PROJECTOR_UNIT = 12;

/**
 * What an empty slot samples: white for colour and metal/rough (so the
 * material's own values pass through unchanged) and a flat normal
 * (128, 128, 255) = (0, 0, 1) for the normal map.
 */
const NEUTRAL = Object.freeze([[255, 255, 255, 255], [255, 255, 255, 255], [128, 128, 255, 255]]);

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
    return new WebGL2Executor(gl, sources, options);
  }

  constructor(gl, sources, options = {}) {
    this.gl = gl;
    this.programs = PROGRAMS.map(([vs, fs]) => linkProgram(gl, sources[vs], sources[fs], `${vs}+${fs}`));
    this.meshes = new Map();
    this.textures = new Map();
    this.volumes = new Map();
    this.targets = new Map();
    this.instanceBuffer = gl.createBuffer();
    this.current = null;
    this.currentId = -1;
    this.bound = null;
    const ext = gl.getExtension("EXT_color_buffer_float");
    /** `true` when this browser can render HDR frames (half-float targets). */
    this.supportsHdr = options.floatTargets ?? Boolean(ext);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    setSurfaceDefaults(gl);
    this.neutral = NEUTRAL.map((rgba, k) => createTexture(gl, 1, 1, new Uint8Array(rgba), k === 0));
    // Until a frame uploads probes, u_probes reads one dark texel.
    gl.activeTexture(gl.TEXTURE0 + PROBE_UNIT);
    this.probes = { tex: uploadProbeTexture(gl, 1, 1, new Float32Array(4)), width: 1, height: 1 };
    gl.activeTexture(gl.TEXTURE0);
    // Point each program's samplers at their texture units, once.
    for (const { prog } of this.programs) {
      gl.useProgram(prog);
      TEXTURE_SLOTS.forEach((name, k) => {
        const loc = gl.getUniformLocation(prog, name);
        if (loc) gl.uniform1i(loc, k);
      });
      PASS_SLOTS.forEach((name, k) => {
        const loc = gl.getUniformLocation(prog, name);
        if (loc) gl.uniform1i(loc, PASS_UNITS[k]);
      });
      const probes = gl.getUniformLocation(prog, "u_probes");
      if (probes) gl.uniform1i(probes, PROBE_UNIT);
      for (const [names, first] of [[SHADOW_SLOTS, SHADOW_UNIT], [SHADOW_CUBE_SLOTS, SHADOW_CUBE_UNIT]]) {
        names.forEach((name, s) => {
          const loc = gl.getUniformLocation(prog, name);
          if (loc) gl.uniform1i(loc, first + s);
        });
      }
      const volume = gl.getUniformLocation(prog, "u_volume");
      if (volume) gl.uniform1i(volume, VOLUME_UNIT);
      const projector = gl.getUniformLocation(prog, "u_projMap");
      if (projector) gl.uniform1i(projector, PROJECTOR_UNIT);
    }
    gl.useProgram(null);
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

  /**
   * Uploads (or refreshes) volume `id`: a `width × height × depth` grid of
   * densities, one byte each, x fastest, then y, then z. Called every
   * animation frame, so a volume of the same size is updated in place
   * rather than reallocated.
   */
  uploadVolume(id, width, height, depth, data) {
    const gl = this.gl;
    const old = this.volumes.get(id);
    if (old && old.width === width && old.height === height && old.depth === depth) {
      uploadVolumeTexture(gl, width, height, depth, data, old.tex);
      return;
    }
    if (old) gl.deleteTexture(old.tex);
    const tex = uploadVolumeTexture(gl, width, height, depth, data);
    this.volumes.set(id, { tex, width, height, depth });
  }

  /** Replays one frame. */
  execute(words) {
    const gl = this.gl;
    const cmds = decodeCommands(words);

    // Every frame starts on the screen with nothing bound for a pass to
    // read, so no target can be both drawn into and sampled.
    this.#bindTarget(null);
    for (const unit of PASS_UNITS) {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, null);
    }
    for (let s = 0; s < SHADOW_SLOTS.length; s++) {
      gl.activeTexture(gl.TEXTURE0 + SHADOW_UNIT + s);
      gl.bindTexture(gl.TEXTURE_2D, null);
      gl.activeTexture(gl.TEXTURE0 + SHADOW_CUBE_UNIT + s);
      gl.bindTexture(gl.TEXTURE_CUBE_MAP, null);
    }
    gl.activeTexture(gl.TEXTURE0 + VOLUME_UNIT);
    gl.bindTexture(gl.TEXTURE_3D, null);
    gl.activeTexture(gl.TEXTURE0 + PROJECTOR_UNIT);
    gl.bindTexture(gl.TEXTURE_2D, this.neutral[0]);
    gl.activeTexture(gl.TEXTURE0);
    gl.depthMask(true);
    setCull(gl, 0);

    for (const c of cmds) {
      switch (c.op) {
        case "clear":
          gl.depthMask(true);
          gl.clearColor(...c.rgba);
          gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
          // The background is not light: keep it out of a scene's glow
          // image (and a GI scene's surface and indirect images).
          if (this.bound?.format === TARGET_SCENE || this.bound?.format === TARGET_GI_SCENE) {
            for (let k = 1; k < colorImages(this.bound.format); k++) gl.clearBufferfv(gl.COLOR, k, [0, 0, 0, 0]);
          }
          break;
        case "viewport": gl.viewport(0, 0, c.width, c.height); break;
        case "program":
          this.current = this.programs[c.id];
          if (!this.current) throw new CommandBufferError(`unknown program ${c.id}`);
          this.currentId = c.id;
          gl.useProgram(this.current.prog);
          break;
        case "mat4": gl.uniformMatrix4fv(this.#loc(c.slot), false, c.value); break;
        case "vec4": gl.uniform4fv(this.#loc(c.slot), c.value); break;
        case "f32": gl.uniform1f(this.#loc(c.slot), c.value); break;
        case "lights":
          if (!this.current) throw new CommandBufferError("lights set before any program");
          if (c.count > 0) gl.uniform4fv(this.current.lights, c.value);
          gl.uniform1i(this.current.lightCount, c.count);
          break;
        case "mesh": {
          const m = this.meshes.get(c.id);
          if (!m) throw new CommandBufferError(`mesh ${c.id} was never uploaded`);
          gl.bindVertexArray(m.vao);
          break;
        }
        case "updateMesh": {
          const m = this.meshes.get(c.id);
          if (!m) throw new CommandBufferError(`mesh ${c.id} was never uploaded`);
          gl.bindVertexArray(null);
          if (!updateMeshVertices(gl, m, c.vertices)) {
            throw new CommandBufferError(`mesh ${c.id} has ${m.floats} vertex floats, update has ${c.vertices.length}`);
          }
          break;
        }
        case "textures":
          c.ids.forEach((id, unit) => {
            if (id !== NO_TEXTURE && !this.textures.has(id)) {
              throw new CommandBufferError(`texture ${id} was never uploaded`);
            }
            const tex = id === NO_TEXTURE ? this.neutral[unit] : this.textures.get(id);
            gl.activeTexture(gl.TEXTURE0 + unit);
            gl.bindTexture(gl.TEXTURE_2D, tex);
          });
          gl.activeTexture(gl.TEXTURE0);
          break;
        case "draw": gl.drawElements(gl.TRIANGLES, c.count, gl.UNSIGNED_INT, c.first * 4); break;
        case "instanced": drawInstanced(gl, this.instanceBuffer, c); break;
        case "blend": setBlend(gl, c.mode); break;
        case "depth": setDepth(gl, c.test, c.write); break;
        case "cull": setCull(gl, c.mode); break;
        case "target": this.#ensureTarget(c); break;
        case "bindTarget": this.#bindTarget(c.id === null ? null : this.#target(c.id)); break;
        case "bindTexture": {
          const t = this.#target(c.target);
          const tex = t.textures[c.attachment];
          if (!tex) throw new CommandBufferError(`target ${c.target} has no image ${c.attachment}`);
          if (c.unit >= PASS_UNITS.length) throw new CommandBufferError(`no pass texture unit ${c.unit}`);
          gl.activeTexture(gl.TEXTURE0 + PASS_UNITS[c.unit]);
          gl.bindTexture(gl.TEXTURE_2D, tex);
          gl.activeTexture(gl.TEXTURE0);
          break;
        }
        case "cubeFace": {
          const t = this.#target(c.target);
          if (!t.cube) throw new CommandBufferError(`target ${c.target} is not a cube`);
          this.#bindTarget(t);
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + c.face, t.textures[0], 0);
          break;
        }
        case "shadow": {
          const t = this.#target(c.target);
          if (t.format !== TARGET_SHADOW && t.format !== TARGET_SHADOW_CUBE) {
            throw new CommandBufferError(`target ${c.target} is not a shadow map`);
          }
          gl.activeTexture(gl.TEXTURE0 + (t.cube ? SHADOW_CUBE_UNIT : SHADOW_UNIT) + c.slot);
          gl.bindTexture(t.cube ? gl.TEXTURE_CUBE_MAP : gl.TEXTURE_2D, t.textures[0]);
          gl.activeTexture(gl.TEXTURE0);
          break;
        }
        case "volume": {
          const v = this.volumes.get(c.id);
          if (!v) throw new CommandBufferError(`volume ${c.id} was never uploaded`);
          gl.activeTexture(gl.TEXTURE0 + VOLUME_UNIT);
          gl.bindTexture(gl.TEXTURE_3D, v.tex);
          gl.activeTexture(gl.TEXTURE0);
          break;
        }
        case "projector": {
          const tex = this.textures.get(c.id);
          if (!tex) throw new CommandBufferError(`texture ${c.id} was never uploaded`);
          gl.activeTexture(gl.TEXTURE0 + PROJECTOR_UNIT);
          gl.bindTexture(gl.TEXTURE_2D, tex);
          gl.activeTexture(gl.TEXTURE0);
          break;
        }
        case "probes": {
          // Kept until the next upload: frames send the atlas only when
          // the probes change.
          const p = this.probes;
          const same = p.width === c.width && p.height === c.height;
          gl.activeTexture(gl.TEXTURE0 + PROBE_UNIT);
          if (!same) gl.deleteTexture(p.tex);
          const tex = uploadProbeTexture(gl, c.width, c.height, c.texels, same ? p.tex : null, same);
          this.probes = { tex, width: c.width, height: c.height };
          gl.activeTexture(gl.TEXTURE0);
          break;
        }
        case "pass":
          if (!PASS_PROGRAMS.has(c.id)) {
            throw new CommandBufferError(`program ${c.id} is not a full-screen pass`);
          }
          if (c.id !== this.currentId) throw new CommandBufferError(`pass ${c.id} drawn while program ${this.currentId} is bound`);
          gl.bindVertexArray(null);
          gl.drawArrays(gl.TRIANGLES, 0, 3);
          break;
      }
    }
    gl.bindVertexArray(null);
    this.#bindTarget(null);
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

  #loc(slot) {
    if (!this.current) throw new CommandBufferError("uniform set before any program");
    return this.current.loc[slot] ?? null;
  }
}
