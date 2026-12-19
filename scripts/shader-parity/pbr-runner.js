// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for all P0 `pbr.frag`
// shader-vs-Rust parity checks (BRDF, layered lobes, Fresnel LUT, multiscatter,
// sphere lights, diffuse transmission, LTC area lights, probes, sky SH IBL,
// IES photometry, projector, screen GI env_brdf, subsurface thinT, triplanar).

import fs from "node:fs";
import path from "node:path";
import { runInWebGL2Browser } from "./webgl2-harness.js";
import { buildPbrParityVariants } from "./pbr-mutations.js";
import {
  groupByKey,
  loadRustParityRef,
  rgbError,
  scanNamedRgbCases,
} from "./parity-common.js";

export { rgbError };

/** Measured P0 `pbr.frag` parity tolerances (set just above honest f32/LUT residuals). */
export const PBR_PARITY_TOLERANCES = Object.freeze({
  maxRel: 2e-3,
  maxAbsFallback: 5e-3,
});

/** Maps each `pbr.frag` mutation name to the suite category slice(s) it targets. */
export const PBR_MUTATION_TARGETS = Object.freeze({
  ggxD: ["brdf:base"],
  visibility: ["brdf:base"],
  schlick: ["brdf:base", "ambient"],
  clearcoat: ["brdf:clearcoat"],
  sheen: ["brdf:sheen"],
  anisotropy: ["brdf:anisotropy"],
  multiscatter: ["brdf:multiscatter"],
  fresnelLut: ["brdf:fresnel_lut"],
  sphereFormFactor: ["sphereLight"],
  diffuseTransmission: ["brdf:diffuse_transmission"],
  ltcEdge: ["ltc"],
  probeOct: ["probes"],
  skySh: ["ibl"],
  iesProfile: ["ies"],
  projector: ["projector"],
  envBrdf: ["screenGi"],
  thinSss: ["subsurface"],
  triplanar: ["triplanar"],
  specularAa: ["specularAa"],
  bakedLightmap: ["baked"],
  bakedReflection: ["baked"],
  bakedVolume: ["baked"],
});

/** Loads exact `f64` Rust P0 PBR reference payloads via `xtask shader-parity-ref pbr`. */
export function loadRustPbrRef(repoRoot) {
  return loadRustParityRef(repoRoot, "pbr");
}

/**
 * Serialized browser-side WebGL2 renderer for all P0 `pbr.frag` cases and
 * targeted broken-shader mutation checks. Uses a 4-attachment `RGBA32F` MRT
 * framebuffer so `o_color`, `o_emissive`, `o_surface`, and `o_indirect` are
 * read back directly as exact 32-bit floats.
 */
export function renderPbrParityInPage({
  meshVertSrc,
  variants,
  rustRef,
  mutationTargets = {},
}) {
  const canvas = document.createElement("canvas");
  canvas.width = 4;
  canvas.height = 4;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }
  const hasFloatLinear = Boolean(gl.getExtension("OES_texture_float_linear"));

  function compileShader(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(`shader compile failed: ${gl.getShaderInfoLog(s)}`);
    }
    return s;
  }

  const compiledVert = compileShader(gl.VERTEX_SHADER, meshVertSrc);

  function linkProgram(fsSrc) {
    const fs = compileShader(gl.FRAGMENT_SHADER, fsSrc);
    const prog = gl.createProgram();
    gl.attachShader(prog, compiledVert);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      throw new Error(`program link failed: ${gl.getProgramInfoLog(prog)}`);
    }
    return prog;
  }

  function makeTex2D(
    w,
    h,
    internalFormat,
    format,
    type,
    data,
    filter = gl.NEAREST,
    wrap = gl.CLAMP_TO_EDGE,
  ) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, internalFormat, w, h, 0, format, type, data);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
    return tex;
  }

  function makeFloatTex2D(w, h, floatData) {
    const internalFormat = hasFloatLinear ? gl.RGBA32F : gl.RGBA16F;
    return makeTex2D(
      w,
      h,
      internalFormat,
      gl.RGBA,
      gl.FLOAT,
      new Float32Array(floatData),
      gl.LINEAR,
      gl.CLAMP_TO_EDGE,
    );
  }

  function makeCubeTex(unit) {
    const tex = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, tex);
    const far1 = new Float32Array([1.0e30]);
    for (let f = 0; f < 6; f++) {
      gl.texImage2D(
        gl.TEXTURE_CUBE_MAP_POSITIVE_X + f,
        0,
        gl.R32F,
        1,
        1,
        0,
        gl.RED,
        gl.FLOAT,
        far1,
      );
    }
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  }

  const whiteTex = makeTex2D(
    1,
    1,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array([255, 255, 255, 255]),
  );
  const flatNormalTex = makeTex2D(
    1,
    1,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array([128, 128, 255, 255]),
  );

  // Triplanar test texture (4x4 NEAREST, REPEAT) at v_world=(0.125, 0.375, 0.875):
  //   uvX=(0.875,0.375)->(3,1)=RED, uvY=(0.125,0.875)->(0,3)=GREEN, uvZ=(0.125,0.375)->(0,1)=BLUE.
  const triPixels = new Uint8Array(4 * 4 * 4);
  for (let i = 0; i < 16; i++) triPixels[i * 4 + 3] = 255;
  triPixels[(1 * 4 + 3) * 4 + 0] = 255;
  triPixels[(3 * 4 + 0) * 4 + 1] = 255;
  triPixels[(1 * 4 + 0) * 4 + 2] = 255;
  const triAlbedoTex = makeTex2D(
    4,
    4,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    triPixels,
    gl.NEAREST,
    gl.REPEAT,
  );

  const essAsset = rustRef.assets.essLut;
  const essTex = makeTex2D(
    essAsset.width,
    essAsset.height,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(essAsset.pixels),
    gl.LINEAR,
    gl.CLAMP_TO_EDGE,
  );
  const goldAsset = rustRef.assets.goldFresnelLut;
  const goldTex = makeTex2D(
    goldAsset.width,
    goldAsset.height,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(goldAsset.pixels),
    gl.LINEAR,
    gl.CLAMP_TO_EDGE,
  );
  const filmAsset = rustRef.assets.ironFilmLut;
  const filmTex = makeTex2D(
    filmAsset.width,
    filmAsset.height,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(filmAsset.pixels),
    gl.LINEAR,
    gl.CLAMP_TO_EDGE,
  );
  const lightLutAsset = rustRef.assets.lightLut;
  const lightLutTex = makeFloatTex2D(
    lightLutAsset.width,
    lightLutAsset.height,
    lightLutAsset.texels,
  );

  const probeAsset = rustRef.probes;
  const probeTex = makeFloatTex2D(
    probeAsset.atlasWidth,
    probeAsset.atlasHeight,
    probeAsset.texels,
  );

  const projAsset = rustRef.projector;
  const projTex = makeTex2D(
    projAsset.width,
    projAsset.height,
    gl.RGBA8,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array(projAsset.pixels),
    gl.NEAREST,
    gl.CLAMP_TO_EDGE,
  );

  const shadowArrTex = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0 + 3);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, shadowArrTex);
  gl.texImage3D(
    gl.TEXTURE_2D_ARRAY,
    0,
    gl.R32F,
    2,
    2,
    4,
    0,
    gl.RED,
    gl.FLOAT,
    new Float32Array(2 * 2 * 4).fill(1.0e30),
  );
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  for (let s = 0; s < 4; s++) makeCubeTex(7 + s);

  function makeBakedArrayTex(unit, w = 1, h = 1, layers = 1, data = null) {
    const tex = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, tex);
    const internalFormat = hasFloatLinear ? gl.RGBA32F : gl.RGBA16F;
    const pixels = data ? new Float32Array(data) : new Float32Array(w * h * layers * 4);
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, internalFormat, w, h, layers, 0, gl.RGBA, gl.FLOAT, pixels);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  }
  const bakedAtlasPlaceholder = makeBakedArrayTex(4);
  const bakedParityTex = rustRef.baked
    ? makeBakedArrayTex(
        4,
        rustRef.baked.atlasWidth,
        rustRef.baked.atlasHeight,
        rustRef.baked.layers,
        rustRef.baked.texels,
      )
    : bakedAtlasPlaceholder;

  const fbo = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  for (let a = 0; a < 4; a++) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 2, 2, 0, gl.RGBA, gl.FLOAT, null);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + a, gl.TEXTURE_2D, tex, 0);
  }
  gl.drawBuffers([
    gl.COLOR_ATTACHMENT0,
    gl.COLOR_ATTACHMENT1,
    gl.COLOR_ATTACHMENT2,
    gl.COLOR_ATTACHMENT3,
  ]);
  if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
    throw new Error("RGBA32F MRT FBO incomplete");
  }

  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, 6 * 12 * 4, gl.DYNAMIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 48, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 48, 12);
  gl.enableVertexAttribArray(3);
  gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 48, 24);
  gl.enableVertexAttribArray(4);
  gl.vertexAttribPointer(4, 4, gl.FLOAT, false, 48, 32);

  const identity = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
  const samplerUnits = {
    u_albedoMap: 0,
    u_metalRoughMap: 1,
    u_normalMap: 2,
    u_shadowMaps: 3,
    u_bakedAtlas: 4,
    u_skyIbl: 5,
    u_reflProbes: 6,
    u_shadowCube0: 7,
    u_shadowCube1: 8,
    u_shadowCube2: 9,
    u_shadowCube3: 10,
    u_heightMap: 11,
    u_projMap: 12,
    u_cloudShadowMap: 12,
    u_essLut: 13,
    u_fresnelLut: 14,
    u_probes: 15,
  };

  function bindTex(unit, tex) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, tex);
  }

  function evalSinglePoint(prog, cfg) {
    const pt = cfg.point || [0, 0, 0];
    const n = cfg.normal || [0, 1, 0];
    const t = cfg.tangent || [1, 0, 0, -1];
    const v = cfg.v || [0, 1, 0];
    const eye = [pt[0] + v[0] * 2.0, pt[1] + v[1] * 2.0, pt[2] + v[2] * 2.0];

    const h = 0.01;
    const verts = new Float32Array([
      pt[0] - h, pt[1] - h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
      pt[0] + h, pt[1] - h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
      pt[0] + h, pt[1] + h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
      pt[0] - h, pt[1] - h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
      pt[0] + h, pt[1] + h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
      pt[0] - h, pt[1] + h, pt[2], n[0], n[1], n[2], 0, 0, t[0], t[1], t[2], t[3],
    ]);
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, verts);

    const scale = 1.0 / h;
    const viewProj = new Float32Array([
      scale, 0, 0, 0,
      0, scale, 0, 0,
      0, 0, 0, 0,
      -pt[0] * scale, -pt[1] * scale, 0, 1,
    ]);

    gl.useProgram(prog);
    for (const [name, unit] of Object.entries(samplerUnits)) {
      const loc = gl.getUniformLocation(prog, name);
      if (loc) gl.uniform1i(loc, unit);
    }

    bindTex(0, cfg.albedoTex || whiteTex);
    bindTex(1, whiteTex);
    bindTex(2, cfg.normalTex || flatNormalTex);
    bindTex(5, cfg.skyIblTex || whiteTex);
    bindTex(6, cfg.reflProbesTex || whiteTex);
    bindTex(11, whiteTex);
    bindTex(12, cfg.projTex || whiteTex);
    bindTex(13, cfg.essTex || essTex);
    bindTex(14, cfg.fresnelTex || whiteTex);
    bindTex(15, cfg.probeTex || whiteTex);
    gl.activeTexture(gl.TEXTURE0 + 4);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, cfg.bakedAtlasTex || bakedAtlasPlaceholder);
    const uv2 = cfg.uv2 || [-1, -1];
    gl.vertexAttrib2f(8, uv2[0], uv2[1]);

    const u = (name) => gl.getUniformLocation(prog, name);
    gl.uniformMatrix4fv(u("u_model"), false, identity);
    gl.uniformMatrix4fv(u("u_viewProj"), false, viewProj);

    const col = cfg.color || [1, 1, 1, 1];
    const surf = cfg.surface || [0.5, 0, 0, 1.5];
    const coat = cfg.coat || [0, 0, 0, 0];
    const sheen = cfg.sheen || [0, 0, 0, 1];
    const film = cfg.film || [0, 0, 1, 0];
    const sss = cfg.subsurface || [0, 0, 0, 0];
    gl.uniform4f(u("u_color"), col[0], col[1], col[2], col[3] ?? 1);
    gl.uniform4f(u("u_surface"), surf[0], surf[1], surf[2], surf[3]);
    gl.uniform4f(u("u_coat"), coat[0], coat[1], coat[2], coat[3]);
    gl.uniform4f(u("u_sheen"), sheen[0], sheen[1], sheen[2], sheen[3]);
    gl.uniform4f(u("u_film"), film[0], film[1], film[2], film[3]);
    gl.uniform4f(u("u_subsurface"), sss[0], sss[1], sss[2], sss[3]);
    gl.uniform4f(u("u_snow"), 0, 0, 0, 0);
    gl.uniform4f(u("u_eye"), eye[0], eye[1], eye[2], 1);
    gl.uniform1f(u("u_emissive"), cfg.emissive ?? 0);
    gl.uniform1f(u("u_exposure"), cfg.exposure ?? 1.0);
    gl.uniform1f(u("u_ambient"), cfg.ambient ?? 0.0);
    gl.uniform1f(u("u_linearOut"), 1.0);
    gl.uniform4f(u("u_uvScale"), 1, 1, cfg.normalStrength ?? 0, cfg.multiscatter ? 1 : 0);
    const tri = cfg.triplanar || [0, 0, 1, 0];
    gl.uniform4f(u("u_triplanar"), tri[0], tri[1], tri[2], tri[3]);
    gl.uniform4f(u("u_cloudShadow"), 0, 0, 1, 0);
    const llp = cfg.lightLutParams || [32, 32, 0, 0];
    gl.uniform4f(u("u_lightLutParams"), llp[0], llp[1], llp[2], llp[3]);

    const skySh = cfg.skySh || [
      [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0],
      [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0],
      [0, 0, 0, 0],
    ];
    for (let i = 0; i < 7; i++) {
      const s = skySh[i];
      gl.uniform4f(u(`u_skySh${i}`), s[0], s[1], s[2], s[3]);
    }
    const skyParams = cfg.skyIblParams || [0, 0, 0, 0];
    gl.uniform4f(u("u_skyIblParams"), skyParams[0], skyParams[1], skyParams[2], skyParams[3]);
    const rpParams = cfg.reflProbeParams || [0, 0, 0, 0];
    gl.uniform4f(u("u_reflProbeParams"), rpParams[0], rpParams[1], rpParams[2], rpParams[3]);

    const pOrig = cfg.probeOrigin || [0, 0, 0, 0];
    const pSpac = cfg.probeSpacing || [1, 1, 1, 1];
    const pCnt = cfg.probeCounts || [0, 0, 0, 0];
    gl.uniform4f(u("u_probeOrigin"), pOrig[0], pOrig[1], pOrig[2], pOrig[3]);
    gl.uniform4f(u("u_probeSpacing"), pSpac[0], pSpac[1], pSpac[2], pSpac[3]);
    gl.uniform4f(u("u_probeCounts"), pCnt[0], pCnt[1], pCnt[2], pCnt[3]);
    const bParams = cfg.bakedParams || [0, 0, 0, 0];
    gl.uniform4f(u("u_bakedParams"), bParams[0], bParams[1], bParams[2], bParams[3]);
    if (cfg.bakedScene) {
      const names = [
        "u_bakedParams",
        "u_bakedReflPos",
        "u_bakedBoxMin",
        "u_bakedBoxMax",
        "u_bakedVolOrigin",
        "u_bakedVolSpacing",
        "u_bakedVolCounts",
      ];
      for (let i = 0; i < names.length; i++) {
        const v4 = cfg.bakedScene[i] || [0, 0, 0, 0];
        gl.uniform4f(u(names[i]), v4[0], v4[1], v4[2], v4[3]);
      }
      const ws = cfg.bakedWeights || [];
      for (let i = 0; i < 8; i++) {
        const w4 = ws[i] || [0, 0, 0, 0];
        gl.uniform4f(u(`u_bakedWeight${i}`), w4[0], w4[1], w4[2], w4[3]);
      }
    }
    gl.uniform4f(u("u_gi"), cfg.giSplit ? 1 : 0, 0, 0, 0);
    gl.uniform1f(u("u_parallax"), 0);
    gl.uniform1f(u("u_transmissionDiffuse"), cfg.transmissionDiffuse ?? 0);

    const lights = new Float32Array(32 * 4);
    if (cfg.lightWords) {
      lights.set(cfg.lightWords, 0);
    }
    gl.uniform4fv(u("u_lights[0]"), lights);
    gl.uniform1i(u("u_lightCount"), cfg.lightWords ? 1 : 0);
    gl.uniform4f(u("u_shadowCascadeSplits"), 0, 0, 0, 0);
    gl.uniform1f(u("u_shadowFrame"), 0);

    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.viewport(0, 0, 1, 1);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 6);

    const att = cfg.attachment ?? 0;
    gl.readBuffer(gl.COLOR_ATTACHMENT0 + att);
    const buf = new Float32Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, buf);
    return [buf[0], buf[1], buf[2]];
  }

  function evalSpecularAaCase(prog, c) {
    const t = [1, 0, 0, -1];
    const v = c.v;
    const eye = [v[0] * 2.0, v[1] * 2.0, v[2] * 2.0];
    const h = 1e-4;
    const kx = c.kx;
    const ky = c.ky;
    const nBL = [-kx, 1, -ky];
    const nBR = [kx, 1, -ky];
    const nTR = [kx, 1, ky];
    const nTL = [-kx, 1, ky];
    const verts = new Float32Array([
      -h, -h, 0, nBL[0], nBL[1], nBL[2], 0, 0, t[0], t[1], t[2], t[3],
       h, -h, 0, nBR[0], nBR[1], nBR[2], 1, 0, t[0], t[1], t[2], t[3],
       h,  h, 0, nTR[0], nTR[1], nTR[2], 1, 1, t[0], t[1], t[2], t[3],
      -h, -h, 0, nBL[0], nBL[1], nBL[2], 0, 0, t[0], t[1], t[2], t[3],
       h,  h, 0, nTR[0], nTR[1], nTR[2], 1, 1, t[0], t[1], t[2], t[3],
      -h,  h, 0, nTL[0], nTL[1], nTL[2], 0, 1, t[0], t[1], t[2], t[3],
    ]);
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, verts);

    const scale = 1.0 / h;
    const viewProj = new Float32Array([
      scale, 0, 0, 0,
      0, scale, 0, 0,
      0, 0, 0, 0,
      0, 0, 0, 1,
    ]);
    const normalTex = makeTex2D(
      1,
      1,
      gl.RGBA8,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      new Uint8Array([128, 128, c.normalBz, 255]),
    );

    gl.useProgram(prog);
    for (const [name, unit] of Object.entries(samplerUnits)) {
      const loc = gl.getUniformLocation(prog, name);
      if (loc) gl.uniform1i(loc, unit);
    }
    bindTex(0, whiteTex);
    bindTex(1, whiteTex);
    bindTex(2, normalTex);
    bindTex(11, whiteTex);
    bindTex(12, whiteTex);
    bindTex(13, essTex);
    bindTex(14, whiteTex);
    bindTex(15, whiteTex);

    const u = (name) => gl.getUniformLocation(prog, name);
    gl.uniformMatrix4fv(u("u_model"), false, identity);
    gl.uniformMatrix4fv(u("u_viewProj"), false, viewProj);
    gl.uniform4f(u("u_color"), c.color[0], c.color[1], c.color[2], 1);
    gl.uniform4f(u("u_surface"), c.surface[0], c.surface[1], c.surface[2], c.surface[3]);
    gl.uniform4f(u("u_coat"), c.coat[0], c.coat[1], c.coat[2], c.coat[3]);
    gl.uniform4f(u("u_sheen"), c.sheen[0], c.sheen[1], c.sheen[2], c.sheen[3]);
    gl.uniform4f(u("u_film"), 0, 0, 1, 0);
    gl.uniform4f(u("u_subsurface"), 0, 0, 0, 0);
    gl.uniform4f(u("u_snow"), 0, 0, 0, 0);
    gl.uniform4f(u("u_eye"), eye[0], eye[1], eye[2], 1);
    gl.uniform1f(u("u_emissive"), 0);
    gl.uniform1f(u("u_exposure"), 1.0);
    gl.uniform1f(u("u_ambient"), 0.0);
    gl.uniform1f(u("u_linearOut"), 1.0);
    gl.uniform4f(u("u_uvScale"), 1, 1, c.normalStrength, 0);
    gl.uniform4f(u("u_triplanar"), 0, 0, 1, c.triplanar ? 1 : 0);
    gl.uniform4f(u("u_cloudShadow"), 0, 0, 1, 0);
    gl.uniform4f(u("u_lightLutParams"), 32, 32, 0, 0);
    for (let i = 0; i < 7; i++) gl.uniform4f(u(`u_skySh${i}`), 0, 0, 0, 0);
    gl.uniform4f(u("u_skyIblParams"), 0, 0, 0, 0);
    gl.uniform4f(u("u_probeOrigin"), 0, 0, 0, 0);
    gl.uniform4f(u("u_probeSpacing"), 1, 1, 1, 1);
    gl.uniform4f(u("u_probeCounts"), 0, 0, 0, 0);
    gl.uniform4f(u("u_gi"), 1, 0, 0, 0);
    gl.uniform1f(u("u_parallax"), 0);
    gl.uniform1f(u("u_transmissionDiffuse"), 0);

    const lights = new Float32Array(32 * 4);
    lights.set(sunLightWords(c.l, c.lux), 0);
    gl.uniform4fv(u("u_lights[0]"), lights);
    gl.uniform1i(u("u_lightCount"), 1);
    gl.uniform4f(u("u_shadowCascadeSplits"), 0, 0, 0, 0);
    gl.uniform1f(u("u_shadowFrame"), 0);

    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.viewport(0, 0, 2, 2);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 6);

    gl.readBuffer(gl.COLOR_ATTACHMENT0);
    const colBuf = new Float32Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, colBuf);
    gl.readBuffer(gl.COLOR_ATTACHMENT2);
    const surfBuf = new Float32Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, surfBuf);
    gl.deleteTexture(normalTex);
    return { rgb: [colBuf[0], colBuf[1], colBuf[2]], roughness: surfBuf[3] };
  }

  function sunLightWords(l, lux) {
    return [l[0], l[1], l[2], 0, 1, 1, 1, lux, 0, 0, 0, 0, 0, 0, 0, 0];
  }

  function runSuite(prog, onlyTargets = null) {
    const want = (tag) => !onlyTargets || onlyTargets.includes(tag);
    const res = {
      brdf: {},
      ambient: {},
      sphereLight: {},
      spotRange: {},
      ltc: {},
      probes: {},
      ibl: {},
      iblClearcoat: null,
      ies: {},
      projector: {},
      screenGi: {},
      subsurface: {},
      triplanar: {},
      specularAa: {},
      specularAaRoughness: {},
      baked: {},
    };

    for (const c of rustRef.brdfCases) {
      if (!want("brdf") && !want(`brdf:${c.group}`)) continue;
      let fTex = whiteTex;
      let hasFilm = 0;
      if (c.fresnelLut === "gold") {
        fTex = goldTex;
        hasFilm = 1;
      } else if (c.fresnelLut === "iron_film") {
        fTex = filmTex;
        hasFilm = 1;
      }
      const useCombinedLut = c.name === "multiscatter_combined_lut";
      res.brdf[c.name] = evalSinglePoint(prog, {
        color: c.color,
        surface: c.surface,
        coat: c.coat,
        sheen: c.sheen,
        multiscatter: c.multiscatter,
        transmissionDiffuse: c.transmissionDiffuse,
        film: [hasFilm, c.filmThicknessNm, c.filmMaxNm, 0],
        fresnelTex: fTex,
        essTex: useCombinedLut ? lightLutTex : essTex,
        lightLutParams: useCombinedLut
          ? [lightLutAsset.ltcSize, lightLutAsset.height, lightLutAsset.iesRows, 1]
          : [32, 32, 0, 0],
        v: c.v,
        lightWords: sunLightWords(c.l, c.lux),
      });
    }

    if (want("ambient")) {
      for (const c of rustRef.ambientCases) {
        res.ambient[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          coat: c.coat,
          sheen: c.sheen,
          v: c.v,
          ambient: c.ambientLux,
        });
      }
    }

    if (want("sphereLight")) {
      for (const c of rustRef.sphereLightCases) {
        res.sphereLight[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          v: c.v,
          lightWords: c.lightWords,
        });
      }
    }

    if (want("spotRange")) {
      for (const c of rustRef.spotRangeCases) {
        res.spotRange[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          point: c.point,
          v: c.v,
          lightWords: c.lightWords,
        });
      }
    }

    if (want("ltc")) {
      for (const c of rustRef.ltcCases) {
        res.ltc[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          point: c.point,
          v: c.v,
          essTex: c.useLightLut ? lightLutTex : essTex,
          lightLutParams: c.useLightLut
            ? [lightLutAsset.ltcSize, lightLutAsset.height, lightLutAsset.iesRows, 1]
            : [32, 32, 0, 0],
          lightWords: c.lightWords,
        });
      }
    }

    const PI = Math.PI;
    // Invert `diffuseIndirect = (1 - env_brdf(0.04, 0.8, 1.0)) * irradiance / PI`
    // for the rough white dielectric probe/IBL readout target (`surface = [0.8, 0, 0, 1.5]`, `n·v = 1`).
    const envBrdfAt08 = (() => {
      const r0 = -0.8 + 1.0;
      const r1 = 0.8 * -0.0275 + 0.0425;
      const r2 = 0.8 * -0.572 + 1.04;
      const r3 = 0.8 * 0.022 - 0.04;
      const a004 = Math.min(r0 * r0, 2 ** -9.28) * r0 + r1;
      const abX = -1.04 * a004 + r2;
      const abY = 1.04 * a004 + r3;
      return Math.min(1.0, Math.max(0.0, 0.04 * abX + abY));
    })();
    const diffScaleAt08 = 1.0 - envBrdfAt08;
    if (want("probes")) {
      const [pOrigin, pSpacing, pCounts] = rustRef.probes.uniforms;
      for (const c of rustRef.probes.cases) {
        const ind = evalSinglePoint(prog, {
          color: [1, 1, 1, 1],
          surface: [0.8, 0, 0, 1.5],
          point: c.point,
          normal: c.normal,
          v: c.normal,
          ambient: rustRef.probes.ambientFallback,
          probeOrigin: pOrigin,
          probeSpacing: pSpacing,
          probeCounts: pCounts,
          probeTex,
          giSplit: true,
          attachment: 3,
        });
        const inCoverage =
          pCounts[3] >= 0.5 &&
          [0, 1, 2].every(
            (k) =>
              c.point[k] >= pOrigin[k] - 0.5 * pSpacing[k] - 1e-4 &&
              c.point[k] <= pOrigin[k] + (pCounts[k] - 0.5) * pSpacing[k] + 1e-4,
          );
        const scale = inCoverage ? diffScaleAt08 : 0.96;
        res.probes[c.name] = ind.map((x) => (x * PI) / scale);
      }
    }

    if (want("ibl")) {
      for (const c of rustRef.ibl.cases) {
        const ind = evalSinglePoint(prog, {
          color: [1, 1, 1, 1],
          surface: [0.8, 0, 0, 1.5],
          normal: c.normal,
          v: c.normal,
          skySh: rustRef.ibl.shUniforms,
          skyIblParams: [5, 32, 34, 1],
          giSplit: true,
          attachment: 3,
        });
        res.ibl[c.name] = ind.map((x) => (x * PI) / diffScaleAt08);
      }
      const cc = rustRef.ibl.clearcoatIndirect;
      res.iblClearcoat = evalSinglePoint(prog, {
        color: [cc.color[0], cc.color[1], cc.color[2], 1],
        surface: [cc.roughness, 0, 0, 1.5],
        coat: [cc.clearcoat, cc.clearcoatRoughness, 0, 0],
        normal: cc.normal,
        v: cc.v,
        skySh: rustRef.ibl.shUniforms,
        skyIblParams: [0, 0, 0, 1],
      });
    }

    if (want("ies")) {
      for (const c of rustRef.iesCases) {
        res.ies[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          point: c.point,
          v: c.v,
          essTex: lightLutTex,
          lightLutParams: [lightLutAsset.ltcSize, lightLutAsset.height, lightLutAsset.iesRows, 1],
          lightWords: c.lightWords,
        });
      }
    }

    if (want("projector")) {
      for (const c of rustRef.projector.cases) {
        res.projector[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          point: c.point,
          normal: c.normal,
          tangent: [1, 0, 0, 1],
          v: c.v,
          projTex,
          lightWords: rustRef.projector.lightWords,
        });
      }
    }

    if (want("screenGi")) {
      for (const c of rustRef.screenGiCases) {
        res.screenGi[c.name] = evalSinglePoint(prog, {
          color: c.color,
          surface: c.surface,
          coat: c.coat,
          v: c.v,
          skySh: rustRef.ibl.shUniforms,
          skyIblParams: [5, 32, 34, 1],
          giSplit: true,
          attachment: 2,
        });
      }
    }

    if (want("subsurface")) {
      for (const c of rustRef.subsurfaceCases) {
        res.subsurface[c.name] = evalSinglePoint(prog, {
          color: [c.color[0], c.color[1], c.color[2], 1],
          surface: [0.8, 0, 0, 1.5],
          subsurface: [c.d[0], c.d[1], c.d[2], c.thickness],
          v: c.v,
          lightWords: sunLightWords(c.l, c.lux),
          attachment: 2,
        });
      }
    }

    if (want("triplanar")) {
      for (const c of rustRef.triplanarCases) {
        res.triplanar[c.name] = evalSinglePoint(prog, {
          color: [1, 1, 1, 1],
          surface: [0.8, 0, 0, 1.5],
          point: [0.125, 0.375, 0.875],
          normal: c.normal,
          v: c.normal,
          albedoTex: triAlbedoTex,
          triplanar: [0, 0, 1, 1],
          emissive: 1.0,
        });
      }
    }

    if (want("specularAa") && Array.isArray(rustRef.specularAaCases)) {
      for (const c of rustRef.specularAaCases) {
        const out = evalSpecularAaCase(prog, c);
        res.specularAa[c.name] = out.rgb;
        res.specularAaRoughness[c.name] = out.roughness;
      }
    }

    if (want("baked") && rustRef.baked) {
      for (const c of rustRef.baked.cases) {
        if (c.kind === "reflection") {
          res.baked[c.name] = evalSinglePoint(prog, {
            color: [1, 1, 1, 1],
            surface: [c.roughness, 1.0, 0, 1.5],
            point: c.point,
            normal: c.normal,
            v: c.v,
            uv2: c.uv2,
            bakedAtlasTex: bakedParityTex,
            bakedScene: rustRef.baked.sceneUniformsLm,
            bakedWeights: rustRef.baked.weightUniforms,
            giSplit: false,
            attachment: 0,
          });
        } else {
          const useLm = c.kind === "lightmap";
          res.baked[c.name] = evalSinglePoint(prog, {
            color: [1, 1, 1, 1],
            surface: [0.8, 0, 0, 1.5],
            point: c.point,
            normal: c.normal,
            v: c.v,
            uv2: c.uv2,
            bakedAtlasTex: bakedParityTex,
            bakedScene: useLm ? rustRef.baked.sceneUniformsLm : rustRef.baked.sceneUniformsVol,
            bakedWeights: rustRef.baked.weightUniforms,
            giSplit: true,
            attachment: 3,
          });
        }
      }
    }

    return res;
  }

  const out = {};
  for (const [name, fsSrc] of Object.entries(variants)) {
    const prog = linkProgram(fsSrc);
    const targets = name === "baseline" ? null : mutationTargets[name] || null;
    out[name] = runSuite(prog, targets);
    gl.deleteProgram(prog);
  }
  gl.deleteShader(compiledVert);
  return out;
}

/** Summarizes every P0 PBR category's worst abs/rel error for one rendered variant. */
export function summarizePbrVariant(rendered, rustRef) {
  const brdfGroups = groupByKey(rustRef.brdfCases, "group");
  const brdfByGroup = {};
  for (const [g, list] of Object.entries(brdfGroups)) {
    brdfByGroup[g] = scanNamedRgbCases(list, rendered.brdf);
  }

  return {
    brdf: scanNamedRgbCases(rustRef.brdfCases, rendered.brdf),
    brdfByGroup,
    ambient: scanNamedRgbCases(rustRef.ambientCases, rendered.ambient),
    sphereLight: scanNamedRgbCases(rustRef.sphereLightCases, rendered.sphereLight),
    spotRange: scanNamedRgbCases(rustRef.spotRangeCases, rendered.spotRange),
    ltc: scanNamedRgbCases(rustRef.ltcCases, rendered.ltc),
    probes: scanNamedRgbCases(rustRef.probes.cases, rendered.probes, "expectedIrradiance"),
    ibl: scanNamedRgbCases(rustRef.ibl.cases, rendered.ibl, "expectedIrradiance"),
    iblClearcoat: rendered.iblClearcoat
      ? {
          ...rgbError(rendered.iblClearcoat, rustRef.ibl.clearcoatIndirect.expected),
          gpu: rendered.iblClearcoat,
          expected: rustRef.ibl.clearcoatIndirect.expected,
        }
      : { maxAbs: 0, maxRel: 0, gpu: null, expected: rustRef.ibl.clearcoatIndirect.expected },
    ies: scanNamedRgbCases(rustRef.iesCases, rendered.ies),
    projector: scanNamedRgbCases(rustRef.projector.cases, rendered.projector),
    screenGi: scanNamedRgbCases(rustRef.screenGiCases, rendered.screenGi, "expectedSpec"),
    subsurface: scanNamedRgbCases(rustRef.subsurfaceCases, rendered.subsurface, "expectedSurface"),
    triplanar: scanNamedRgbCases(rustRef.triplanarCases, rendered.triplanar, "expectedWeights"),
    specularAa: scanNamedRgbCases(rustRef.specularAaCases || [], rendered.specularAa || {}),
    baked: rustRef.baked
      ? scanNamedRgbCases(rustRef.baked.cases, rendered.baked || {})
      : { maxAbs: 0, maxRel: 0, worstCase: null, perCase: {} },
  };
}

/**
 * Launches headless Chromium (SwiftShader WebGL2) and evaluates unmodified `pbr.frag`
 * plus all in-memory P0 broken-shader mutations against Rust ground truth.
 */
export async function runPbrParityInBrowser({
  repoRoot,
  variants,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustPbrRef(repoRoot);
  const meshVertSrc = fs.readFileSync(path.join(repoRoot, "site/js/shaders/mesh.vert"), "utf8");
  const baseFrag = fs.readFileSync(path.join(repoRoot, "site/js/shaders/pbr.frag"), "utf8");
  const shaderVariants = variants ?? buildPbrParityVariants(baseFrag);

  const run = await runInWebGL2Browser(
    renderPbrParityInPage,
    {
      meshVertSrc,
      variants: shaderVariants,
      rustRef: ref,
      mutationTargets: PBR_MUTATION_TARGETS,
    },
    { repoRoot, backend, chromePath, requireBrowser, timeoutMs: 240_000 },
  );
  if (!run.available) return run;
  const results = {};
  for (const [name, data] of Object.entries(run.value)) {
    results[name] = summarizePbrVariant(data, ref);
  }
  return { available: true, backend: run.backend, rustRef: ref, results };
}
