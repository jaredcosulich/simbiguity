// gl-setup.js — the one-off WebGL2 plumbing the executor needs: compiling
// and linking shader programs, and (re)allocating the off-screen render
// targets Rust's CreateTarget commands ask for. No frame logic lives here:
// which targets exist, their sizes and what reads them are all decided in
// crates/simbiguity-render/src/pipeline.rs.

import {
  MAX_SHADOWS, TARGET_GI_SCENE, TARGET_SCENE, TARGET_SHADOW, TARGET_SHADOW_CUBE, UNIFORMS,
} from "./command-decode.js";
import { createProgramUniformCache } from "./gl-uniform-cache.js";

const checkedTargetFormats = new WeakMap();

/**
 * Uploads the irradiance probes' atlas (an UploadProbes command) as a
 * half-float RGBA texture, bilinearly filtered: into `tex` when it already
 * has this size, otherwise into a new texture. Returns the texture.
 */
export function uploadProbeTexture(gl, width, height, texels, tex = null, sameSize = false) {
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  if (sameSize) {
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.FLOAT, texels);
  } else {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.FLOAT, texels);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  return t;
}

/**
 * Uploads a per-light baked texture stack (`UploadBakedLightmaps`,
 * `UploadBakedRefl`, or `UploadBakedVolume`) as a half-float RGBA
 * `TEXTURE_2D_ARRAY` with bilinear filtering and clamped edges.
 */
export function uploadBakedArrayTexture(gl, width, height, layers, texels, tex = null, sameSize = false) {
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, t);
  if (sameSize) {
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, width, height, layers, gl.RGBA, gl.FLOAT, texels);
  } else {
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.RGBA16F, width, height, layers, 0, gl.RGBA, gl.FLOAT, texels);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  return t;
}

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

/** Starts compiling one shader stage without blocking on `COMPILE_STATUS`. */
export function startShader(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  return s;
}

/**
 * Returns the cached compiled/in-flight shader handle for `(type, name)`,
 * starting compilation from `sources[name]` on a cache miss.
 */
export function getOrStartShader(gl, cache, type, name, sources) {
  const key = `${type}:${name}`;
  let s = cache.get(key);
  if (!s) {
    s = startShader(gl, type, sources[name]);
    cache.set(key, s);
  }
  return s;
}

/** Verifies a compiled shader stage, throwing the driver's log on failure. */
export function checkShader(gl, shader, label) {
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(`shader ${label} failed to compile: ${gl.getShaderInfoLog(shader)}`);
  }
  return shader;
}

/** Compiles one shader stage, throwing the driver's log on failure. */
function compileShader(gl, type, src, label) {
  return checkShader(gl, startShader(gl, type, src), label);
}

/** Starts linking a program from already-compiled shader handles. */
export function startProgram(gl, vsShader, fsShader) {
  const prog = gl.createProgram();
  gl.attachShader(prog, vsShader);
  gl.attachShader(prog, fsShader);
  gl.linkProgram(prog);
  return prog;
}

/** Checks link status and looks up all uniform locations for a linked program. */
export function finishProgram(gl, prog, label) {
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(`program ${label} failed to link: ${gl.getProgramInfoLog(prog)}`);
  }
  const loc = UNIFORMS.map((u) => gl.getUniformLocation(prog, u));
  return {
    prog,
    loc,
    lights: gl.getUniformLocation(prog, "u_lights[0]"),
    lightCount: gl.getUniformLocation(prog, "u_lightCount"),
    lightBands: gl.getUniformLocation(prog, "u_lightBands[0]"),
    bones: gl.getUniformLocation(prog, "u_bones[0]"),
    ...createProgramUniformCache(loc),
  };
}

/**
 * Compiles and links a vertex + fragment pair and looks up every uniform
 * slot Rust can name, plus the PBR light array (absent in other programs,
 * where the lookups return `null` and GL ignores writes to them).
 * @returns {{ prog: WebGLProgram, loc: Array<WebGLUniformLocation|null>, lights: WebGLUniformLocation|null, lightCount: WebGLUniformLocation|null }}
 */
export function linkProgram(gl, vs, fs, label) {
  const vsShader = compileShader(gl, gl.VERTEX_SHADER, vs, label);
  const fsShader = compileShader(gl, gl.FRAGMENT_SHADER, fs, label);
  return finishProgram(gl, startProgram(gl, vsShader, fsShader), label);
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

/**
 * A 24-bit depth texture, read without filtering: TAA reads each pixel's
 * exact depth to find where it was last frame.
 */
function depthTexture(gl, width, height) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, width, height, 0, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  return tex;
}

/** Frees everything a target holds (its depth image is one of its textures). */
export function deleteTarget(gl, t) {
  t.textures.forEach((tex) => gl.deleteTexture(tex));
  // Shadow maps keep a depth renderbuffer; scene targets keep theirs as a texture.
  if (t.depth) gl.deleteRenderbuffer(t.depth);
  gl.deleteFramebuffer(t.fbo);
}

/**
 * Six 32-bit float images on the faces of a TEXTURE_CUBE_MAP, read texel by
 * texel: averaging distances across an edge would invent surfaces that are
 * not there, so the shader does its own filtering on the comparisons instead.
 */
function shadowCubeTexture(gl, size) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_CUBE_MAP, tex);
  for (let k = 0; k < 6; k++) {
    gl.texImage2D(gl.TEXTURE_CUBE_MAP_POSITIVE_X + k, 0, gl.R32F, size, size, 0, gl.RED, gl.FLOAT, null);
  }
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
  gl.bindTexture(gl.TEXTURE_CUBE_MAP, null);
  return tex;
}

/**
 * A `layers`-slice 32-bit float TEXTURE_2D_ARRAY holding all flat (sun, spot,
 * projector, rect-area) shadow maps in one sampler unit so fragment shaders
 * stay within WebGL2's 16 guaranteed texture units. Read with NEAREST and
 * clamped per layer.
 */
function shadowArrayTexture(gl, size, layers) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, tex);
  gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.R32F, size, size, layers, 0, gl.RED, gl.FLOAT, null);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, null);
  return tex;
}

/**
 * Allocates the shared 4-layer flat shadow-map array (format 2) or a point
 * light's cube of shadow faces (format 3), each with a depth renderbuffer.
 * A cube starts with its +x face attached (`BindCubeFace` switches faces);
 * the array starts with layer 0 attached (`BindShadowLayer` switches layers).
 */
function createShadowTarget(gl, width, height, format) {
  const cube = format === TARGET_SHADOW_CUBE;
  const fbo = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  let tex;
  if (cube) {
    tex = shadowCubeTexture(gl, width);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X, tex, 0);
  } else {
    tex = shadowArrayTexture(gl, width, MAX_SHADOWS);
    gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, tex, 0, 0);
  }
  const depth = gl.createRenderbuffer();
  gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
  gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, width, height);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
  gl.drawBuffers([gl.COLOR_ATTACHMENT0]);
  return { fbo, textures: [tex], depth, width, height, format, cube, array: !cube };
}

/** How many colour images a target of `format` draws into. */
export function colorImages(format) {
  if (format === TARGET_GI_SCENE) return 4;
  return format === TARGET_SCENE ? 2 : 1;
}

/**
 * Allocates a render target for a CreateTarget command: a framebuffer with
 * one half-float image (format 1), or two plus a depth image for a scene
 * (format 0: attachment 0 the light, 1 the glow, 2 the depth), or for a GI
 * scene (format 4) those plus the surface (3) and indirect light (4)
 * images. Throws if the driver reports the framebuffer incomplete, rather
 * than drawing nothing silently.
 * @returns {{ fbo, textures: WebGLTexture[], width, height, format }}
 */
export function createTarget(gl, width, height, format) {
  let t;
  if (format === TARGET_SHADOW || format === TARGET_SHADOW_CUBE) {
    t = createShadowTarget(gl, width, height, format);
  } else {
    const images = colorImages(format);
    const scene = images > 1;
    const fbo = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    const attach = (k) => {
      const tex = floatTexture(gl, width, height);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + k, gl.TEXTURE_2D, tex, 0);
      return tex;
    };
    const textures = (scene ? [0, 1] : [0]).map(attach);
    if (scene) {
      // The scene's depth is a texture (attachment 2), so the TAA pass can
      // read each pixel's depth to find where it was last frame.
      const depth = depthTexture(gl, width, height);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, depth, 0);
      textures.push(depth);
    }
    // A GI scene's surface and indirect images draw through colour
    // attachments 2 and 3 but are read as attachments 3 and 4.
    for (let k = 2; k < images; k++) textures.push(attach(k));
    gl.drawBuffers(Array.from({ length: images }, (_, k) => gl.COLOR_ATTACHMENT0 + k));
    t = { fbo, textures, depth: null, width, height, format, cube: false };
  }
  let checked = checkedTargetFormats.get(gl);
  if (!checked) {
    checked = new Set();
    checkedTargetFormats.set(gl, checked);
  }
  const status = checked.has(format) ? gl.FRAMEBUFFER_COMPLETE : gl.checkFramebufferStatus(gl.FRAMEBUFFER);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  if (status !== gl.FRAMEBUFFER_COMPLETE) {
    deleteTarget(gl, t);
    throw new Error(`render target ${width}×${height} is incomplete (status 0x${status.toString(16)})`);
  }
  checked.add(format);
  return t;
}
