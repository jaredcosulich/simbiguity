// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner verifying `air.frag`
// and `motes.frag` compile and match `shadow_cascades.rs` 2×2 quadrant selection.

import { runInWebGL2Browser } from "./webgl2-harness.js";

/**
 * Normalizes raw GPU radiance readings (`{ allLit, quadrantRadiances }`) from
 * `renderCascadeSelectionInPage` into per-quadrant visibility ratios and the
 * uniquely shadowed cascade index (`0..2`, or `-1` if ambiguous).
 */
export function summarizeCascadeProbes(rawByShader, probes, { shadowThreshold = 0.01 } = {}) {
  const summarizeList = (readings) =>
    readings.map((reading, i) => {
      const expectedCascade = probes[i].expectedCascade;
      const visByQuadrant = reading.quadrantRadiances.map((rad) =>
        reading.allLit > 0 ? rad / reading.allLit : -1,
      );
      const shadowedIndices = visByQuadrant
        .map((v, qi) => (v >= 0 && v < shadowThreshold ? qi : -1))
        .filter((qi) => qi >= 0);
      return {
        expectedCascade,
        allLit: reading.allLit,
        visByQuadrant,
        selectedCascade: shadowedIndices.length === 1 ? shadowedIndices[0] : -1,
      };
    });

  return {
    air: summarizeList(rawByShader.air),
    motes: summarizeList(rawByShader.motes),
  };
}

/**
 * Serialized browser-side WebGL2 renderer compiling `air.frag` and `motes.frag`
 * and returning raw GPU radiances for all-lit and single-shadowed-quadrant atlases.
 * Must stay self-contained so it serializes cleanly into the page context.
 */
export function renderCascadeSelectionInPage({
  fullscreenVertSrc,
  airFragSrc,
  instancedVertSrc,
  motesFragSrc,
  atlasSize,
  quadrantSize,
  far,
  sunDir,
  splits,
  texels,
  matrices,
  probes,
}) {
  const fboSize = 4;
  const canvas = document.createElement("canvas");
  canvas.width = fboSize;
  canvas.height = fboSize;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }

  function compileShader(type, src, label) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(`${label} compile failed: ${gl.getShaderInfoLog(s)}`);
    }
    return s;
  }

  function linkProgram(vsSrc, fsSrc, label) {
    const prog = gl.createProgram();
    gl.attachShader(prog, compileShader(gl.VERTEX_SHADER, vsSrc, `${label}.vert`));
    gl.attachShader(prog, compileShader(gl.FRAGMENT_SHADER, fsSrc, `${label}.frag`));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      throw new Error(`${label} link failed: ${gl.getProgramInfoLog(prog)}`);
    }
    return prog;
  }

  const airProg = linkProgram(fullscreenVertSrc, airFragSrc, "air");
  const motesProg = linkProgram(instancedVertSrc, motesFragSrc, "motes");

  // Depth texture (0.5) for air.frag on unit 0.
  const depthTex = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, depthTex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, 1, 1, 0, gl.RED, gl.FLOAT, new Float32Array([0.5]));
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

  // Dummy cube shadow maps on units 7..10.
  const far1 = new Float32Array([far]);
  for (let s = 0; s < 4; s++) {
    const cube = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + 7 + s);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
    for (let f = 0; f < 6; f++) {
      gl.texImage2D(gl.TEXTURE_CUBE_MAP_POSITIVE_X + f, 0, gl.R32F, 1, 1, 0, gl.RED, gl.FLOAT, far1);
    }
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  }

  // Packed 2×2 cascade atlas on unit 3.
  const shadowTex = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0 + 3);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowTex);
  gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.R32F, atlasSize, atlasSize, 4, 0, gl.RED, gl.FLOAT, null);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

  // Float FBO.
  const fbo = gl.createFramebuffer();
  const colorTex = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0 + 1);
  gl.bindTexture(gl.TEXTURE_2D, colorTex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, fboSize, fboSize, 0, gl.RGBA, gl.FLOAT, null);
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, colorTex, 0);
  if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
    throw new Error("Cascade RGBA32F FBO incomplete");
  }

  // Empty VAO for fullscreen.vert, quad VAO for instanced.vert.
  const emptyVao = gl.createVertexArray();
  const moteVao = gl.createVertexArray();
  gl.bindVertexArray(moteVao);
  const quadVerts = new Float32Array([
    -1, -1, 0, 0, 0, 1,
     1, -1, 0, 0, 0, 1,
     1,  1, 0, 0, 0, 1,
    -1, -1, 0, 0, 0, 1,
     1,  1, 0, 0, 0, 1,
    -1,  1, 0, 0, 0, 1,
  ]);
  const moteVbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, moteVbo);
  gl.bufferData(gl.ARRAY_BUFFER, quadVerts, gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
  gl.disableVertexAttribArray(2);

  function buildAtlasWithShadowedQuadrant(shadowedQuadrant) {
    const data = new Float32Array(atlasSize * atlasSize).fill(far);
    if (shadowedQuadrant >= 0) {
      const half = atlasSize / 2;
      const ox = shadowedQuadrant === 1 ? half : 0;
      const oy = shadowedQuadrant === 2 ? half : 0;
      for (let y = oy; y < oy + half; y++) {
        for (let x = ox; x < ox + half; x++) {
          data[y * atlasSize + x] = -1000.0;
        }
      }
    }
    return data;
  }

  const atlases = [
    buildAtlasWithShadowedQuadrant(-1),
    buildAtlasWithShadowedQuadrant(0),
    buildAtlasWithShadowedQuadrant(1),
    buildAtlasWithShadowedQuadrant(2),
  ];

  const lights = new Float32Array(32 * 4);
  lights[0] = sunDir[0];
  lights[1] = sunDir[1];
  lights[2] = sunDir[2];
  lights[3] = 0; // directional sun
  lights[4] = 1;
  lights[5] = 1;
  lights[6] = 1;
  lights[7] = 1;
  lights[14] = 1; // shadow slot 0 (`int(k.z + 0.5) - 1 == 0`)

  const mat0 = new Float32Array(matrices[0]);
  const mat1 = new Float32Array(matrices[1]);
  const mat2 = new Float32Array(matrices[2]);

  function bindCommonShadowUniforms(prog) {
    const u = (name) => gl.getUniformLocation(prog, name);
    gl.uniform1i(u("u_shadowMaps"), 3);
    gl.uniform1i(u("u_shadowCube0"), 7);
    gl.uniform1i(u("u_shadowCube1"), 8);
    gl.uniform1i(u("u_shadowCube2"), 9);
    gl.uniform1i(u("u_shadowCube3"), 10);
    gl.uniform4fv(u("u_lights[0]"), lights);
    gl.uniform1i(u("u_lightCount"), 1);
    gl.uniformMatrix4fv(u("u_shadowMat[0]"), false, mat0);
    gl.uniformMatrix4fv(u("u_shadowCascadeMat1"), false, mat1);
    gl.uniformMatrix4fv(u("u_shadowCascadeMat2"), false, mat2);
    gl.uniform4f(u("u_shadowCascadeSplits"), splits[0], splits[1], splits[2], 1.0);
    gl.uniform4f(u("u_shadowCascadeTexels"), texels[0], texels[1], texels[2], quadrantSize);
    gl.uniform4f(u("u_shadowParams[0]"), texels[0], 0.0, 0.0, atlasSize);
  }

  function uploadAtlas(data) {
    gl.activeTexture(gl.TEXTURE0 + 3);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowTex);
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, atlasSize, atlasSize, 1, gl.RED, gl.FLOAT, data);
  }

  function readCenterRed() {
    const px = new Float32Array(4);
    gl.readPixels(2, 2, 1, 1, gl.RGBA, gl.FLOAT, px);
    return px[0];
  }

  function evalAirAt(point, atlas) {
    uploadAtlas(atlas);
    gl.useProgram(airProg);
    bindCommonShadowUniforms(airProg);
    const u = (name) => gl.getUniformLocation(airProg, name);
    gl.uniform1i(u("u_src0"), 0);
    const invVp = new Float32Array([
      0.001, 0, 0, 0,
      0, 0.001, 0, 0,
      0, 0, 0.001, 0,
      point[0], point[1], point[2] - 0.05, 1,
    ]);
    gl.uniformMatrix4fv(u("u_invViewProj"), false, invVp);
    gl.uniformMatrix4fv(u("u_reproject"), false, invVp);
    gl.uniform4f(u("u_eye"), point[0], point[1], point[2] + 0.05, 1.0);
    gl.uniform1f(u("u_exposure"), 100.0);
    gl.uniform1f(u("u_ambient"), 0.0);
    gl.uniform4f(u("u_airMedium"), 1.0, 0.0, 0.0, 0.1);
    gl.uniform4f(u("u_airGrid"), 1.0, 1.0, 0.01, 0.0);
    gl.uniform4f(u("u_airVolume0Min"), 0, 0, 0, 0);
    gl.uniform4f(u("u_airVolume0Max"), 0, 0, 0, 0);
    gl.uniform4f(u("u_airVolume1Min"), 0, 0, 0, 0);
    gl.uniform4f(u("u_airVolume1Max"), 0, 0, 0, 0);
    gl.uniform4f(u("u_airFroxel"), fboSize, fboSize, 1.0, 1.0);
    gl.uniform4f(u("u_airTemporal"), 0, 0, 0, 0);
    gl.uniform4f(u("u_atmosRayleigh"), 0, 0, 0, 0);
    gl.uniform4f(u("u_pass"), 0.5, 0, 1 / fboSize, 1 / fboSize);
    gl.viewport(0, 0, fboSize, fboSize);
    gl.bindVertexArray(emptyVao);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return readCenterRed();
  }

  function evalMoteAt(point, atlas) {
    uploadAtlas(atlas);
    gl.useProgram(motesProg);
    bindCommonShadowUniforms(motesProg);
    const u = (name) => gl.getUniformLocation(motesProg, name);
    const s = 200.0;
    const ortho = new Float32Array([
      s, 0, 0, 0,
      0, s, 0, 0,
      0, 0, -1, 0,
      -point[0] * s, -point[1] * s, point[2], 1,
    ]);
    gl.uniformMatrix4fv(u("u_viewProj"), false, ortho);
    gl.uniform1f(u("u_scale"), 0.01);
    gl.uniform4f(u("u_color"), 1, 1, 1, 0.0);
    gl.uniform4f(u("u_eye"), point[0], point[1], point[2] + 1.0, 1.0);
    gl.uniform1f(u("u_exposure"), 100.0);
    gl.uniform1f(u("u_ambient"), 0.0);
    gl.viewport(0, 0, fboSize, fboSize);
    gl.bindVertexArray(moteVao);
    gl.vertexAttrib3f(2, point[0], point[1], point[2]);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
    return readCenterRed();
  }

  function sampleProbe(evalFn, probe) {
    return {
      allLit: evalFn(probe.point, atlases[0]),
      quadrantRadiances: [1, 2, 3].map((idx) => evalFn(probe.point, atlases[idx])),
    };
  }

  return {
    air: probes.map((probe) => sampleProbe(evalAirAt, probe)),
    motes: probes.map((probe) => sampleProbe(evalMoteAt, probe)),
  };
}

/**
 * Launches headless Chromium (ANGLE + SwiftShader) via `webgl2-harness.js` and
 * verifies `air.frag` and `motes.frag` compile and match `shadow_cascades.rs`
 * quadrant selection across all 3 cascades.
 */
export async function launchAndRenderCascadeSelection({
  repoRoot,
  fullscreenVertSrc,
  airFragSrc,
  instancedVertSrc,
  motesFragSrc,
  cascadeRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const run = await runInWebGL2Browser(
    renderCascadeSelectionInPage,
    {
      fullscreenVertSrc,
      airFragSrc,
      instancedVertSrc,
      motesFragSrc,
      atlasSize: cascadeRef.atlasSize,
      quadrantSize: cascadeRef.quadrantSize,
      far: cascadeRef.far,
      sunDir: cascadeRef.sunDir,
      splits: cascadeRef.splits,
      texels: cascadeRef.texels,
      matrices: cascadeRef.matrices,
      probes: cascadeRef.probes,
    },
    { repoRoot, backend, chromePath, requireBrowser },
  );
  if (!run.available) return run;
  return {
    available: true,
    backend: run.backend,
    results: summarizeCascadeProbes(run.value, cascadeRef.probes),
  };
}
