// gl-setup.js — the one-off WebGL2 plumbing the executor needs: compiling
// and linking shader programs, and (re)allocating the off-screen render
// targets Rust's CreateTarget commands ask for. No frame logic lives here:
// which targets exist, their sizes and what reads them are all decided in
// crates/simbiguity-render/src/pipeline.rs.

import { TARGET_SCENE, UNIFORMS } from "./command-decode.js";

/**
 * Thrown when this browser cannot draw HDR frames: its WebGL2 lacks
 * EXT_color_buffer_float, so it cannot render into half-float targets.
 * There is deliberately no lower-precision fallback.
 */
export class HdrUnsupportedError extends Error {
  constructor() {
    super(
      "This browser's WebGL2 cannot render into floating-point images (EXT_color_buffer_float is missing), " +
      "so it cannot draw light brighter than white. HDR scenes need it; there is no lower-quality fallback.",
    );
    this.name = "HdrUnsupportedError";
  }
}

/** Compiles one shader stage, throwing the driver's log on failure. */
function compileShader(gl, type, src, label) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    throw new Error(`shader ${label} failed to compile: ${gl.getShaderInfoLog(s)}`);
  }
  return s;
}

/**
 * Compiles and links a vertex + fragment pair and looks up every uniform
 * slot Rust can name, plus the PBR light array (absent in other programs,
 * where the lookups return `null` and GL ignores writes to them).
 * @returns {{ prog: WebGLProgram, loc: Array<WebGLUniformLocation|null>, lights: WebGLUniformLocation|null, lightCount: WebGLUniformLocation|null }}
 */
export function linkProgram(gl, vs, fs, label) {
  const prog = gl.createProgram();
  gl.attachShader(prog, compileShader(gl, gl.VERTEX_SHADER, vs, label));
  gl.attachShader(prog, compileShader(gl, gl.FRAGMENT_SHADER, fs, label));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(`program ${label} failed to link: ${gl.getProgramInfoLog(prog)}`);
  }
  return {
    prog,
    loc: UNIFORMS.map((u) => gl.getUniformLocation(prog, u)),
    lights: gl.getUniformLocation(prog, "u_lights[0]"),
    lightCount: gl.getUniformLocation(prog, "u_lightCount"),
  };
}

/** One half-float RGBA texture, linearly filtered and clamped at the edges. */
function floatTexture(gl, width, height) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.HALF_FLOAT, null);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  return tex;
}

/** Frees everything a target holds. */
export function deleteTarget(gl, t) {
  t.textures.forEach((tex) => gl.deleteTexture(tex));
  if (t.depth) gl.deleteRenderbuffer(t.depth);
  gl.deleteFramebuffer(t.fbo);
}

/**
 * Allocates a render target for a CreateTarget command: a framebuffer with
 * one half-float image (format 1), or two plus a depth buffer for a scene
 * (format 0: attachment 0 the light, 1 the glow). Throws if the driver
 * reports the framebuffer incomplete, rather than drawing nothing silently.
 * @returns {{ fbo, textures: WebGLTexture[], depth: WebGLRenderbuffer|null, width, height, format }}
 */
export function createTarget(gl, width, height, format) {
  const scene = format === TARGET_SCENE;
  const fbo = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  const textures = (scene ? [0, 1] : [0]).map((k) => {
    const tex = floatTexture(gl, width, height);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + k, gl.TEXTURE_2D, tex, 0);
    return tex;
  });
  let depth = null;
  if (scene) {
    depth = gl.createRenderbuffer();
    gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, width, height);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
  }
  gl.drawBuffers(scene ? [gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT0 + 1] : [gl.COLOR_ATTACHMENT0]);
  const status = gl.checkFramebufferStatus(gl.FRAMEBUFFER);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  const t = { fbo, textures, depth, width, height, format };
  if (status !== gl.FRAMEBUFFER_COMPLETE) {
    deleteTarget(gl, t);
    throw new Error(`render target ${width}×${height} is incomplete (status 0x${status.toString(16)})`);
  }
  return t;
}
