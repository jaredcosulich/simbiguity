// gl-setup.js — the one-off WebGL2 plumbing the executor needs: compiling
// and linking shader programs, and sizing the off-screen render targets the
// bloom pass draws into. No frame logic lives here.

import { UNIFORMS } from "./command-decode.js";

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

/**
 * (Re)allocates the half-float render targets at `width × height`: the
 * main + emissive pair the scene draws into (with a depth buffer) and the
 * two ping-pong textures the blur alternates between.
 * @param {WebGL2RenderingContext} gl
 * @param {{ mrtFbo, mainTex, emissiveTex, depthRenderbuffer, pingpongFbos, pingpongTexs }} t
 */
export function sizeRenderTargets(gl, t, width, height) {
  const setupTex = (tex) => {
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.HALF_FLOAT, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  };

  setupTex(t.mainTex);
  setupTex(t.emissiveTex);
  setupTex(t.pingpongTexs[0]);
  setupTex(t.pingpongTexs[1]);

  gl.bindFramebuffer(gl.FRAMEBUFFER, t.mrtFbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t.mainTex, 0);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT1, gl.TEXTURE_2D, t.emissiveTex, 0);

  gl.bindRenderbuffer(gl.RENDERBUFFER, t.depthRenderbuffer);
  gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT16, width, height);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, t.depthRenderbuffer);

  gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1]);

  for (let i = 0; i < 2; i++) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, t.pingpongFbos[i]);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t.pingpongTexs[i], 0);
  }

  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
}
