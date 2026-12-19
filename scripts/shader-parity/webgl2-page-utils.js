// Shared browser-side WebGL2 utilities for P1 and P2 shader parity runners.
// Every function is self-contained (zero outer closures) so it can be injected
// via `runInWebGL2Browser(..., { helpers })` and unit-tested directly in Node.

/** Creates GLSL compile and program-link helpers supporting optional Transform Feedback varyings. */
export function createGlProgramHelpers(gl) {
  function compile(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(`shader compile failed: ${gl.getShaderInfoLog(s)}`);
    }
    return s;
  }

  function link(vsSrc, fsSrc, tfVaryings = null) {
    const p = gl.createProgram();
    const vs = compile(gl.VERTEX_SHADER, vsSrc);
    const fs = compile(gl.FRAGMENT_SHADER, fsSrc);
    gl.attachShader(p, vs);
    gl.attachShader(p, fs);
    if (tfVaryings) {
      gl.transformFeedbackVaryings(p, tfVaryings, gl.INTERLEAVED_ATTRIBS);
    }
    gl.linkProgram(p);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      throw new Error(`program link failed: ${gl.getProgramInfoLog(p)}`);
    }
    return p;
  }

  return { compile, link };
}

/** Creates WebGL2 texture upload/bind helpers (`RGBA32F`, `RGBA8`, depth, 3D `R8`, u32 unpack). */
export function createGlTextureHelpers(gl, hasFloatLinear) {
  function wordsToBytes(words) {
    const out = new Uint8Array(words.length * 4);
    for (let i = 0; i < words.length; i++) {
      const w = words[i] >>> 0;
      out[i * 4 + 0] = w & 0xff;
      out[i * 4 + 1] = (w >>> 8) & 0xff;
      out[i * 4 + 2] = (w >>> 16) & 0xff;
      out[i * 4 + 3] = (w >>> 24) & 0xff;
    }
    return out;
  }

  function makeRawFloatTex(w, h, f32, filter = gl.NEAREST) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    const fmt = filter === gl.LINEAR && !hasFloatLinear ? gl.RGBA16F : gl.RGBA32F;
    gl.texImage2D(gl.TEXTURE_2D, 0, fmt, w, h, 0, gl.RGBA, gl.FLOAT, f32);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  }

  function makeRgbaTex(w, h, list, filter = gl.NEAREST) {
    const data = new Float32Array(w * h * 4);
    for (let i = 0; i < list.length; i++) {
      const p = list[i];
      data[i * 4 + 0] = p[0];
      data[i * 4 + 1] = p[1];
      data[i * 4 + 2] = p[2];
      data[i * 4 + 3] = p.length > 3 ? p[3] : 1.0;
    }
    return makeRawFloatTex(w, h, data, filter);
  }

  function makeRgba8Tex(w, h, bytes, filter = gl.NEAREST) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(bytes));
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  }

  function makeDepthTex(w, h, depths) {
    const data = new Float32Array(w * h * 4);
    for (let i = 0; i < depths.length; i++) {
      data[i * 4] = depths[i];
      data[i * 4 + 3] = 1.0;
    }
    return makeRawFloatTex(w, h, data, gl.NEAREST);
  }

  function makeVol3D(size, bytes) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, tex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage3D(
      gl.TEXTURE_3D,
      0,
      gl.R8,
      size,
      size,
      size,
      0,
      gl.RED,
      gl.UNSIGNED_BYTE,
      new Uint8Array(bytes),
    );
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.REPEAT);
    return tex;
  }

  function makeRgbaVol3D(size, words) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, tex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage3D(
      gl.TEXTURE_3D,
      0,
      gl.RGBA8,
      size,
      size,
      size,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      wordsToBytes(words),
    );
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.REPEAT);
    return tex;
  }

  function bind2D(prog, name, unit, tex) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, tex);
    const loc = gl.getUniformLocation(prog, name);
    if (loc) gl.uniform1i(loc, unit);
  }

  return {
    wordsToBytes,
    makeRawFloatTex,
    makeRgbaTex,
    makeRgba8Tex,
    makeDepthTex,
    makeVol3D,
    makeRgbaVol3D,
    bind2D,
  };
}

/** Allocates type-segregated dummy 2D, 2DArray (unit 7), and CubeMap (units 8..11) textures. */
export function createGlDummySamplers(gl, tex) {
  const dummy2d = tex.makeRgbaTex(1, 1, [[0, 0, 0, 1]], gl.NEAREST);
  const dummyDepthHalf = tex.makeDepthTex(1, 1, [0.5]);
  const dummyDepthOne = tex.makeDepthTex(1, 1, [1.0]);

  const dummyArr = gl.createTexture();
  gl.activeTexture(gl.TEXTURE7);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, dummyArr);
  gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.R32F, 2, 2, 4, 0, gl.RED, gl.FLOAT, new Float32Array(16).fill(1e30));
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  for (let s = 0; s < 4; s++) {
    const cube = gl.createTexture();
    gl.activeTexture(gl.TEXTURE8 + s);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
    for (let f = 0; f < 6; f++) {
      gl.texImage2D(gl.TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, gl.R32F, 1, 1, 0, gl.RED, gl.FLOAT, new Float32Array([1e30]));
    }
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  }

  function bindCommonSamplers(prog) {
    const arrLoc = gl.getUniformLocation(prog, "u_shadowMaps");
    if (arrLoc) gl.uniform1i(arrLoc, 7);
    const bakedLoc = gl.getUniformLocation(prog, "u_bakedAtlas");
    if (bakedLoc) gl.uniform1i(bakedLoc, 7);
    for (let s = 0; s < 4; s++) {
      const cLoc = gl.getUniformLocation(prog, `u_shadowCube${s}`);
      if (cLoc) gl.uniform1i(cLoc, 8 + s);
    }
  }

  return { dummy2d, dummyDepthHalf, dummyDepthOne, bindCommonSamplers };
}

/** Creates RGBA32F MRT, fullscreen draw, vertex-array, and Transform Feedback readback helpers. */
export function createGlDrawHelpers(gl, fbo, emptyVao, bindCommonSamplers) {
  function drawMrt(prog, w, h, attachments, drawFn) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    const texs = [];
    const bufs = [];
    for (let a = 0; a < attachments; a++) {
      const t = gl.createTexture();
      gl.activeTexture(gl.TEXTURE15);
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, w, h, 0, gl.RGBA, gl.FLOAT, null);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + a, gl.TEXTURE_2D, t, 0);
      texs.push(t);
      bufs.push(gl.COLOR_ATTACHMENT0 + a);
    }
    gl.drawBuffers(bufs);
    gl.useProgram(prog);
    bindCommonSamplers(prog);
    gl.viewport(0, 0, w, h);
    drawFn(prog);
    gl.readBuffer(gl.COLOR_ATTACHMENT0);
    const raw = new Float32Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, raw);
    for (const t of texs) gl.deleteTexture(t);
    const out = new Array(w * h);
    for (let i = 0; i < w * h; i++) {
      out[i] = [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]];
    }
    return out;
  }

  function drawFs(prog, w, h, setup) {
    return drawMrt(prog, w, h, 1, (p) => {
      gl.bindVertexArray(emptyVao);
      setup(p);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    });
  }

  function makeQuadVao(verts, strideFloats, attribs) {
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    const vbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(verts), gl.STATIC_DRAW);
    for (const [loc, size, off] of attribs) {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, gl.FLOAT, false, strideFloats * 4, off * 4);
    }
    return { vao, vbo };
  }

  function runTfPoints(prog, count, setupVao, setupUniforms) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    const vao = setupVao();
    const tfBuf = gl.createBuffer();
    gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, tfBuf);
    gl.bufferData(gl.TRANSFORM_FEEDBACK_BUFFER, count * 12 * 4, gl.STREAM_READ);
    gl.useProgram(prog);
    setupUniforms(prog);
    gl.bindVertexArray(vao.vao);
    gl.enable(gl.RASTERIZER_DISCARD);
    gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, tfBuf);
    gl.beginTransformFeedback(gl.POINTS);
    gl.drawArrays(gl.POINTS, 0, count);
    gl.endTransformFeedback();
    gl.disable(gl.RASTERIZER_DISCARD);
    gl.bindBufferBase(gl.TRANSFORM_FEEDBACK_BUFFER, 0, null);
    gl.bindBuffer(gl.TRANSFORM_FEEDBACK_BUFFER, tfBuf);
    const outF32 = new Float32Array(count * 12);
    gl.getBufferSubData(gl.TRANSFORM_FEEDBACK_BUFFER, 0, outF32);
    gl.deleteBuffer(tfBuf);
    gl.deleteBuffer(vao.vbo);
    gl.deleteVertexArray(vao.vao);
    const rows = [];
    for (let i = 0; i < count; i++) {
      const o = i * 12;
      rows.push({
        world: [outF32[o], outF32[o + 1], outF32[o + 2]],
        normal: [outF32[o + 3], outF32[o + 4], outF32[o + 5]],
        uv: [outF32[o + 6], outF32[o + 7]],
        tint: [outF32[o + 8], outF32[o + 9], outF32[o + 10]],
      });
    }
    return rows;
  }

  return { drawMrt, drawFs, makeQuadVao, runTfPoints };
}

/** Initializes a headless WebGL2 canvas + RGBA32F render context shared by parity runners. */
export function createGlParityContext(canvasArg = null) {
  const canvas = canvasArg || document.createElement("canvas");
  canvas.width = 32;
  canvas.height = 32;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }
  const hasFloatLinear = Boolean(gl.getExtension("OES_texture_float_linear"));
  const prog = createGlProgramHelpers(gl);
  const tex = createGlTextureHelpers(gl, hasFloatLinear);
  const dummy = createGlDummySamplers(gl, tex);
  const fbo = gl.createFramebuffer();
  const emptyVao = gl.createVertexArray();
  gl.bindVertexArray(emptyVao);
  gl.disable(gl.CULL_FACE);
  gl.disable(gl.DEPTH_TEST);
  const draw = createGlDrawHelpers(gl, fbo, emptyVao, dummy.bindCommonSamplers);
  const ID = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
  const TF_DUMMY_FRAG = "#version 300 es\nprecision highp float;\nout vec4 o_out;\nvoid main() { o_out = vec4(0.0); }";
  const TF_VARYINGS = ["v_world", "v_normal", "v_uv", "v_tint"];
  return { gl, ID, TF_DUMMY_FRAG, TF_VARYINGS, ...prog, ...tex, ...dummy, ...draw };
}

/** Ordered list of browser-injectable helper functions for `runInWebGL2Browser`. */
export const WEBGL2_PAGE_HELPERS = Object.freeze([
  createGlProgramHelpers,
  createGlTextureHelpers,
  createGlDummySamplers,
  createGlDrawHelpers,
  createGlParityContext,
]);
