// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for `pbr.frag`
// shadow-filter parity checks (re-exports cascade runner for compatibility).

import { loadPlaywright, runInWebGL2Browser } from "./webgl2-harness.js";

export { loadPlaywright };
export {
  summarizeCascadeProbes,
  renderCascadeSelectionInPage,
  launchAndRenderCascadeSelection,
} from "./cascade-runner.js";

/**
 * Builds the flat XZ receiver plane (`y = -4.0`, `refDist = 2.0`) and matching
 * orthographic view/shadow matrix mapping `z -> +u` and `-x -> +v`.
 */
export function buildShadowSceneGeometry(size) {
  if (!Number.isInteger(size) || size <= 0) {
    throw new RangeError(`size must be a positive integer, got ${size}`);
  }
  const yPlane = -4.0;
  const verts = [
    0, yPlane, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1,
    0, yPlane, size, 0, 1, 0, 1, 0, 1, 0, 0, 1,
    -size, yPlane, size, 0, 1, 0, 1, 1, 1, 0, 0, 1,
    0, yPlane, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1,
    -size, yPlane, size, 0, 1, 0, 1, 1, 1, 0, 0, 1,
    -size, yPlane, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1,
  ];
  const invHalf = 2.0 / size;
  const orthoMat = [
    0, -invHalf, 0, 0,
    0, 0, 0, 0,
    invHalf, 0, 0, 0,
    -1, -1, 0, 1,
  ];
  const identity = [
    1, 0, 0, 0,
    0, 1, 0, 0,
    0, 0, 1, 0,
    0, 0, 0, 1,
  ];
  return { verts, orthoMat, identity, yPlane, refDist: 2.0 };
}

/** Builds typed `R32F` test shadow maps directly from the Rust `xtask` reference payload. */
export function buildShadowMaps(rustRef) {
  if (!rustRef || !Number.isInteger(rustRef.size) || rustRef.size <= 0) {
    throw new RangeError("rustRef with positive integer size is required");
  }
  const count = rustRef.size * rustRef.size;
  if (!Array.isArray(rustRef.maps?.edge) || rustRef.maps.edge.length !== count) {
    throw new RangeError(`rustRef.maps.edge must have length ${count}`);
  }
  if (!Array.isArray(rustRef.maps?.allDark) || rustRef.maps.allDark.length !== count) {
    throw new RangeError(`rustRef.maps.allDark must have length ${count}`);
  }
  const far = Number.isFinite(rustRef.far) ? rustRef.far : 1.0e30;
  return {
    edgeMap: Float32Array.from(rustRef.maps.edge),
    allLitMap: new Float32Array(count).fill(far),
    allDarkMap: Float32Array.from(rustRef.maps.allDark),
  };
}

/**
 * Serialized browser-side WebGL2 renderer passed to Playwright/CDP evaluation.
 * Must stay self-contained so it serializes cleanly into the page context.
 */
export function renderShadowVariantsInPage({
  meshVertSrc,
  shaderVariants,
  size,
  verts,
  orthoMat,
  identity,
  edgeArr,
  litArr,
  darkArr,
  softRadius = 5.0,
  sunLightSize = 0.00465,
}) {
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }

  function compileShader(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(`shader compile failed: ${gl.getShaderInfoLog(s)}`);
    }
    return s;
  }

  function linkProgram(vsSrc, fsSrc) {
    const prog = gl.createProgram();
    gl.attachShader(prog, compileShader(gl.VERTEX_SHADER, vsSrc));
    gl.attachShader(prog, compileShader(gl.FRAGMENT_SHADER, fsSrc));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      throw new Error(`program link failed: ${gl.getProgramInfoLog(prog)}`);
    }
    return prog;
  }

  function create1x1Texture(unit, target, internalFormat, format, type, data) {
    const tex = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(target, tex);
    if (target === gl.TEXTURE_2D) {
      gl.texImage2D(target, 0, internalFormat, 1, 1, 0, format, type, data);
    } else {
      for (let f = 0; f < 6; f++) {
        gl.texImage2D(
          gl.TEXTURE_CUBE_MAP_POSITIVE_X + f,
          0,
          internalFormat,
          1,
          1,
          0,
          format,
          type,
          data,
        );
      }
    }
    gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(target, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }

  function initDefaultSamplers() {
    const white = new Uint8Array([255, 255, 255, 255]);
    const flatN = new Uint8Array([128, 128, 255, 255]);
    const far1 = new Float32Array([1.0e30]);
    create1x1Texture(0, gl.TEXTURE_2D, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, white);
    create1x1Texture(1, gl.TEXTURE_2D, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, white);
    create1x1Texture(2, gl.TEXTURE_2D, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, flatN);
    for (let s = 0; s < 4; s++) {
      create1x1Texture(7 + s, gl.TEXTURE_CUBE_MAP, gl.R32F, gl.RED, gl.FLOAT, far1);
    }
    for (const u of [11, 12, 13, 14, 15]) {
      create1x1Texture(u, gl.TEXTURE_2D, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, white);
    }
    const bakedTex = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + 4);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, bakedTex);
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.RGBA16F, 1, 1, 1, 0, gl.RGBA, gl.FLOAT, new Float32Array(4));
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }

  function initShadowTexture() {
    const shadowTex = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + 3);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowTex);
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.R32F, size, size, 4, 0, gl.RED, gl.FLOAT, null);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return shadowTex;
  }

  function initReceiverVao() {
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    const vbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(verts), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 48, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 48, 12);
    gl.enableVertexAttribArray(3);
    gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 48, 24);
    gl.enableVertexAttribArray(4);
    gl.vertexAttribPointer(4, 4, gl.FLOAT, false, 48, 32);
  }

  function initFloatFbo() {
    const fbo = gl.createFramebuffer();
    const colorTex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, colorTex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, size, size, 0, gl.RGBA, gl.FLOAT, null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, colorTex, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      throw new Error("RGBA32F FBO incomplete");
    }
  }

  initDefaultSamplers();
  const shadowTex = initShadowTexture();
  initReceiverVao();
  initFloatFbo();

  const orthoF32 = new Float32Array(orthoMat);
  const identityF32 = new Float32Array(identity);
  const samplerUnits = {
    u_albedoMap: 0, u_metalRoughMap: 1, u_normalMap: 2, u_shadowMaps: 3, u_bakedAtlas: 4,
    u_shadowCube0: 7, u_shadowCube1: 8, u_shadowCube2: 9, u_shadowCube3: 10,
    u_heightMap: 11, u_projMap: 12,
    u_essLut: 13, u_fresnelLut: 14, u_probes: 15,
  };
  const lights = new Float32Array(32 * 4);
  lights[1] = 1;
  lights[4] = 1;
  lights[5] = 1;
  lights[6] = 1;
  lights[7] = 1;
  lights[14] = 1;

  function drawShadowPass(prog, lightSize, frame, dataArr) {
    gl.useProgram(prog);
    for (const [name, unit] of Object.entries(samplerUnits)) {
      const loc = gl.getUniformLocation(prog, name);
      if (loc) gl.uniform1i(loc, unit);
    }
    const u = (name) => gl.getUniformLocation(prog, name);
    gl.uniformMatrix4fv(u("u_model"), false, identityF32);
    gl.uniformMatrix4fv(u("u_viewProj"), false, orthoF32);
    gl.uniform4f(u("u_color"), 1, 1, 1, 1);
    gl.uniform4f(u("u_surface"), 1, 0, 0, 1.5);
    gl.uniform4f(u("u_coat"), 0, 0, 0, 0);
    gl.uniform4f(u("u_sheen"), 0, 0, 0, 1);
    gl.uniform4f(u("u_film"), 0, 0, 1, 0);
    gl.uniform4f(u("u_subsurface"), 0, 0, 0, 0);
    gl.uniform4f(u("u_snow"), 0, 0, 0, 0);
    gl.uniform4f(u("u_eye"), -size * 0.5, 1e5, size * 0.5, 1);
    gl.uniform1f(u("u_emissive"), 0);
    gl.uniform1f(u("u_exposure"), 3.0);
    gl.uniform1f(u("u_ambient"), 0);
    gl.uniform1f(u("u_linearOut"), 1);
    gl.uniform4f(u("u_uvScale"), 1, 1, 0, 0);
    gl.uniform4f(u("u_triplanar"), 0, 0, 1, 0);
    gl.uniform4f(u("u_cloudShadow"), 0, 0, 1, 0);
    gl.uniform4f(u("u_lightLutParams"), 32, 32, 0, 0);
    gl.uniform4f(u("u_skySh6"), 0, 0, 0, 0);
    gl.uniform4f(u("u_skyIblParams"), 0, 0, 0, 0);
    gl.uniform4f(u("u_probeCounts"), 0, 0, 0, 0);
    gl.uniform4f(u("u_bakedParams"), 0, 0, 0, 0);
    gl.vertexAttrib2f(8, -1, -1);
    gl.uniform4f(u("u_gi"), 0, 0, 0, 0);
    gl.uniform1f(u("u_parallax"), 0);
    gl.uniform1f(u("u_transmissionDiffuse"), 0);
    gl.uniform4fv(u("u_lights[0]"), lights);
    gl.uniform1i(u("u_lightCount"), 1);
    gl.uniformMatrix4fv(u("u_shadowMat[0]"), false, orthoF32);
    gl.uniform4f(u("u_shadowCascadeSplits"), 0, 0, 0, 0);
    gl.uniform4f(u("u_shadowParams[0]"), 1.0, lightSize, 0.0, size);
    gl.uniform1f(u("u_shadowFrame"), frame);

    gl.activeTexture(gl.TEXTURE0 + 3);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowTex);
    gl.texSubImage3D(
      gl.TEXTURE_2D_ARRAY,
      0,
      0,
      0,
      0,
      size,
      size,
      1,
      gl.RED,
      gl.FLOAT,
      new Float32Array(dataArr),
    );

    gl.viewport(0, 0, size, size);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 6);

    const buf = new Float32Array(size * size * 4);
    gl.readPixels(0, 0, size, size, gl.RGBA, gl.FLOAT, buf);
    return Array.from({ length: size * size }, (_, i) => buf[i * 4]);
  }

  const softLightSize = softRadius / 1.5;
  const out = {};
  for (const [name, fsSrc] of Object.entries(shaderVariants)) {
    const prog = linkProgram(meshVertSrc, fsSrc);
    out[name] = {
      unlit: drawShadowPass(prog, softLightSize, 0, litArr),
      soft0: drawShadowPass(prog, softLightSize, 0, edgeArr),
      soft7: drawShadowPass(prog, softLightSize, 7, edgeArr),
      soft16: drawShadowPass(prog, softLightSize, 16, edgeArr),
      sunHard: drawShadowPass(prog, sunLightSize, 0, edgeArr),
      allDark: drawShadowPass(prog, softLightSize, 0, darkArr),
    };
  }
  return out;
}

/**
 * Launches headless Chromium (ANGLE + SwiftShader) via `webgl2-harness.js` and
 * renders every `pbr.frag` shader variant against the Rust-emitted shadow maps.
 */
export async function launchAndRenderShadowVariants({
  repoRoot,
  meshVertSrc,
  variants,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const geometry = buildShadowSceneGeometry(rustRef.size);
  const maps = buildShadowMaps(rustRef);
  const run = await runInWebGL2Browser(
    renderShadowVariantsInPage,
    {
      meshVertSrc,
      shaderVariants: variants,
      size: rustRef.size,
      verts: geometry.verts,
      orthoMat: geometry.orthoMat,
      identity: geometry.identity,
      edgeArr: Array.from(maps.edgeMap),
      litArr: Array.from(maps.allLitMap),
      darkArr: Array.from(maps.allDarkMap),
      softRadius: rustRef.softRadius,
      sunLightSize: rustRef.sunLightSize,
    },
    { repoRoot, backend, chromePath, requireBrowser },
  );
  if (!run.available) return run;
  return { available: true, backend: run.backend, rendered: run.value, maps };
}
