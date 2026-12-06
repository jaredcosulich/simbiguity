// webgl2-executor.js — replays a simbiguity draw-command buffer with WebGL2.
//
// Rust (crates/simbiguity-render) decides everything about a frame: draw
// order, matrices, colours, blend state. This file only turns those words
// into GL calls. It has no scene, no camera and no logic of its own.
//
//   const exec = await WebGL2Executor.create(canvas.getContext("webgl2"));
//   exec.uploadMesh(0, vertices /* Float32Array */, indices /* Uint32Array */);
//   exec.execute(words /* Uint32Array from c3d_encode */);
//
// The byte layout is documented in crates/simbiguity-render/src/commands.rs;
// decoding lives in command-decode.js, GL setup in gl-setup.js and the
// bloom post-pass in bloom-pass.js.

import { runBloomPass } from "./bloom-pass.js";
import { CommandBufferError, NO_TEXTURE, decodeCommands } from "./command-decode.js";
import { createMeshVao, createTexture, drawInstanced, setBlend, setDepth, setSurfaceDefaults } from "./gl-ops.js";
import { linkProgram, sizeRenderTargets } from "./gl-setup.js";

export {
  CommandBufferError, LIGHT_STRIDE, MAGIC, MAX_LIGHTS, NO_TEXTURE, UNIFORMS, VERSION, decodeCommands,
} from "./command-decode.js";

/**
 * The sampler each BindTextures slot feeds, in slot order. Texture unit
 * `k` serves slot `k`.
 */
export const TEXTURE_SLOTS = Object.freeze(["u_albedoMap", "u_metalRoughMap", "u_normalMap"]);

/**
 * What an empty slot samples: white for colour and metal/rough (so the
 * material's own values pass through unchanged) and a flat normal
 * (128, 128, 255) = (0, 0, 1) for the normal map.
 */
const NEUTRAL = Object.freeze([[255, 255, 255, 255], [255, 255, 255, 255], [128, 128, 255, 255]]);

/** Shader sources per program id, relative to this module. */
const PROGRAMS = Object.freeze([
  ["mesh.vert", "unlit.frag"],
  ["mesh.vert", "lit.frag"],
  ["mesh.vert", "glow.frag"],
  ["instanced.vert", "instanced.frag"],
  ["mesh.vert", "pbr.frag"],
]);

/** The post-pass programs, linked after the ones Rust can name. */
const BLUR = PROGRAMS.length;
const COMPOSITE = PROGRAMS.length + 1;
const POST = Object.freeze([
  ["fullscreen.vert", "blur.frag"],
  ["fullscreen.vert", "composite.frag"],
]);

async function fetchText(name) {
  const res = await fetch(new URL(`./shaders/${name}`, import.meta.url));
  if (!res.ok) throw new Error(`could not load shader ${name}: HTTP ${res.status}`);
  return res.text();
}

export class WebGL2Executor {
  /**
   * Compiles the built-in programs and returns a ready executor.
   * @param {WebGL2RenderingContext} gl
   */
  static async create(gl) {
    if (!gl) throw new Error("WebGL2 is not available in this browser");
    const names = [...new Set([...PROGRAMS, ...POST].flat())];
    const sources = Object.fromEntries(await Promise.all(names.map(async (n) => [n, await fetchText(n)])));
    return new WebGL2Executor(gl, sources);
  }

  constructor(gl, sources) {
    this.gl = gl;
    this.programs = [...PROGRAMS, ...POST].map(([vs, fs]) => linkProgram(gl, sources[vs], sources[fs], `${vs}+${fs}`));
    this.drawPrograms = PROGRAMS.length;
    this.meshes = new Map();
    this.textures = new Map();
    this.instanceBuffer = gl.createBuffer();
    this.current = null;
    gl.getExtension("EXT_color_buffer_float");
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    setSurfaceDefaults(gl);
    this.neutral = NEUTRAL.map((rgba, k) => createTexture(gl, 1, 1, new Uint8Array(rgba), k === 0));
    // Point each program's samplers at their texture units, once.
    for (const { prog } of this.programs) {
      gl.useProgram(prog);
      TEXTURE_SLOTS.forEach((name, unit) => {
        const loc = gl.getUniformLocation(prog, name);
        if (loc) gl.uniform1i(loc, unit);
      });
    }
    gl.useProgram(null);

    this.width = 0;
    this.height = 0;

    this.mrtFbo = gl.createFramebuffer();
    this.mainTex = gl.createTexture();
    this.emissiveTex = gl.createTexture();
    this.depthRenderbuffer = gl.createRenderbuffer();

    this.pingpongFbos = [gl.createFramebuffer(), gl.createFramebuffer()];
    this.pingpongTexs = [gl.createTexture(), gl.createTexture()];

    // The post-pass uniforms never move, so look them up once here.
    const blur = this.programs[BLUR].prog;
    const composite = this.programs[COMPOSITE].prog;
    this.post = {
      image: gl.getUniformLocation(blur, "u_image"),
      dir: gl.getUniformLocation(blur, "u_dir"),
      main: gl.getUniformLocation(composite, "u_main"),
      bloom: gl.getUniformLocation(composite, "u_bloom"),
    };
  }

  #resize(width, height) {
    if (this.width === width && this.height === height) return;
    this.width = width;
    this.height = height;
    sizeRenderTargets(this.gl, this, width, height);
  }

  /**
   * Uploads (or replaces) mesh `id`: interleaved position+normal floats and
   * u32 triangle indices.
   */
  uploadMesh(id, vertices, indices, surface = null) {
    this.meshes.set(id, { vao: createMeshVao(this.gl, vertices, indices, surface) });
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
   * Replays one frame. Rust decides whether the frame blooms (the `bloom`
   * flag); without it the frame is drawn straight to the screen.
   */
  execute(words) {
    const gl = this.gl;
    const cmds = decodeCommands(words);
    const bloom = cmds.some((c) => c.op === "bloom");

    if (bloom) {
      const vp = cmds.find((c) => c.op === "viewport");
      if (vp) this.#resize(vp.width, vp.height);
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.mrtFbo);
    } else {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    }
    // A clear skips the depth buffer while depth writes are off, and the
    // post-pass below leaves them off, so turn them back on before clearing.
    gl.depthMask(true);
    if (bloom) {
      gl.clearColor(0.0, 0.0, 0.0, 1.0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    }

    for (const c of cmds) {
      switch (c.op) {
        case "clear":
          gl.depthMask(true);
          gl.clearColor(...c.rgba);
          gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
          // The background is not light: keep it out of the bloom target.
          if (bloom) gl.clearBufferfv(gl.COLOR, 1, [0, 0, 0, 0]);
          break;
        case "viewport": gl.viewport(0, 0, c.width, c.height); break;
        case "program":
          this.current = c.id < this.drawPrograms ? this.programs[c.id] : undefined;
          if (!this.current) throw new CommandBufferError(`unknown program ${c.id}`);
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
      }
    }
    gl.bindVertexArray(null);
    if (!bloom) return;
    runBloomPass(gl, {
      blur: this.programs[BLUR].prog,
      composite: this.programs[COMPOSITE].prog,
      post: this.post,
      mainTex: this.mainTex,
      emissiveTex: this.emissiveTex,
      pingpongFbos: this.pingpongFbos,
      pingpongTexs: this.pingpongTexs,
    });
  }

  #loc(slot) {
    if (!this.current) throw new CommandBufferError("uniform set before any program");
    return this.current.loc[slot] ?? null;
  }
}
