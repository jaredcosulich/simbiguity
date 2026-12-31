import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CommandBufferError, NO_TEXTURE, TARGET_COLOR, TARGET_GI_SCENE, TARGET_SCENE, TARGET_SHADOW,
  TARGET_SHADOW_CUBE,
} from "./command-decode.js";
import {
  CLOUD_DETAIL_UNIT, CLOUD_SHADOW_UNIT, GRADING_LUT_UNIT, GRASS_BEND_UNIT, LUT_UNIT, PASS_SLOTS, PASS_UNITS, PROBE_UNIT, PROJECTOR_UNIT, REFL_PROBES_UNIT, SHADOW_CUBE_SLOTS, SHADOW_CUBE_UNIT,
  SHADOW_SAMPLER, SHADOW_UNIT, SKY_IBL_UNIT, TERRAIN_HEIGHT_UNIT, TEXTURE_SLOTS, VOLUME_UNIT, attachCubeFace, attachShadowLayer, bindCloudDetailAtlas, bindCloudShadowTarget,
  bindGradingLutAtlas, bindGrassBendAtlas, bindLightLutAtlas, bindOneProgramSamplers, bindPassTexture, bindProgramSamplers, bindReflProbesAtlas, bindShadowTarget, bindSkyIblAtlas,
  bindTerrainAtlas, bindTexturesSlot, bindUploadedMesh, bindUploadedTexture, bindUploadedVolume, clearBoundTarget, drawFullscreenPass,
  replaceUploadedMesh, resetFrameTextures, setLightSpectraUniform, setLightsUniform, updateUploadedMesh, uploadCloudDetailAtlas, uploadGradingLutAtlas, uploadGrassBendAtlas, uploadLightLutAtlas, uploadProbesAtlas, uploadReflProbesAtlas, uploadSkyIblAtlas,
  uploadTerrainAtlas, upsertVolume,
} from "./gl-bindings.js";

function makeGl() {
  const log = { binds: [], samplers: {}, deleted: [], uploads: [] };
  let unit = 0;
  let nextTex = 100;
  const noop = () => {};
  const gl = new Proxy({
    TEXTURE0: 33984,
    TEXTURE_2D: "2D",
    TEXTURE_2D_ARRAY: "2D_ARRAY",
    TEXTURE_3D: "3D",
    TEXTURE_CUBE_MAP: "CUBE",
    activeTexture: (u) => { unit = u - 33984; },
    bindTexture: (target, tex) => { log.binds.push([unit, target, tex]); },
    getUniformLocation: (_prog, name) => name,
    uniform1i: (loc, val) => { log.samplers[loc] = val; },
    createTexture: () => ({ id: nextTex++ }),
    deleteTexture: (tex) => { log.deleted.push(tex); },
    texImage2D: (...a) => { log.uploads.push(["image", unit, a[3], a[4]]); },
    texSubImage2D: (...a) => { log.uploads.push(["sub", unit, a[4], a[5]]); },
    texImage3D: (...a) => { log.uploads.push(["image3d", unit, a[3], a[4], a[5]]); },
    texSubImage3D: (...a) => { log.uploads.push(["sub3d", unit, a[5], a[6], a[7]]); },
  }, { get: (t, k) => (k in t ? t[k] : noop) });
  return { gl, log };
}

describe("bindProgramSamplers", () => {
  // Points every PBR, pass, shadow, volume, projector, probe and LUT sampler at its fixed texture unit.
  it("assigns every sampler uniform to its fixed texture unit", () => {
    const { gl, log } = makeGl();
    bindProgramSamplers(gl, [{ prog: {} }]);
    TEXTURE_SLOTS.forEach((name, k) => assert.equal(log.samplers[name], k));
    PASS_SLOTS.forEach((name, k) => assert.equal(log.samplers[name], PASS_UNITS[k]));
    assert.equal(log.samplers[SHADOW_SAMPLER], SHADOW_UNIT);
    SHADOW_CUBE_SLOTS.forEach((name, s) => assert.equal(log.samplers[name], SHADOW_CUBE_UNIT + s));
    assert.equal(log.samplers.u_probes, PROBE_UNIT);
    assert.equal(log.samplers.u_volume, VOLUME_UNIT);
    assert.equal(log.samplers.u_cloudDetail, CLOUD_DETAIL_UNIT);
    assert.equal(log.samplers.u_projMap, PROJECTOR_UNIT);
    assert.equal(log.samplers.u_cloudShadowMap, CLOUD_SHADOW_UNIT);
    assert.equal(log.samplers.u_terrainHeightMap, TERRAIN_HEIGHT_UNIT);
    assert.equal(log.samplers.u_grassBendMap, GRASS_BEND_UNIT);
    assert.equal(log.samplers.u_gradingLut, GRADING_LUT_UNIT);
    assert.equal(log.samplers.u_essLut, LUT_UNIT);
  });

  // Skips missing sampler uniforms when getUniformLocation returns null.
  it("skips samplers absent from a shader program", () => {
    const { gl, log } = makeGl();
    gl.getUniformLocation = (_prog, name) => (name === "u_essLut" ? name : null);
    bindProgramSamplers(gl, [{ prog: {} }]);
    assert.deepEqual(log.samplers, { u_essLut: LUT_UNIT });
  });
});

describe("resetFrameTextures", () => {
  // Unbinds pass, shadow and volume units, binds neutral white on projector and LUT units, and skips probes.
  it("resets transient frame texture units while leaving probes bound", () => {
    const { gl, log } = makeGl();
    const white = { id: "white" };
    resetFrameTextures(gl, white);
    assert.ok(log.binds.some(([u, t, tex]) => u === PROJECTOR_UNIT && t === "2D" && tex === white));
    assert.ok(log.binds.some(([u, t, tex]) => u === LUT_UNIT && t === "2D" && tex === white));
    assert.ok(log.binds.some(([u, t, tex]) => u === SHADOW_UNIT && t === "2D_ARRAY" && tex === null));
    assert.ok(log.binds.some(([u, t, tex]) => u === VOLUME_UNIT && t === "3D" && tex === null));
    assert.ok(!log.binds.some(([u]) => u === PROBE_UNIT));
  });
});

describe("bindTexturesSlot", () => {
  // Binds uploaded textures and substitutes neutral defaults for NO_TEXTURE slots.
  it("binds uploaded textures and neutral fallbacks", () => {
    const { gl, log } = makeGl();
    const textures = new Map([[4, "albedo4"]]);
    const neutral = ["n0", "n1", "n2"];
    bindTexturesSlot(gl, textures, neutral, [4, NO_TEXTURE, NO_TEXTURE]);
    assert.deepEqual(log.binds, [[0, "2D", "albedo4"], [1, "2D", "n1"], [2, "2D", "n2"]]);
  });

  // Throws CommandBufferError when a slot references an un-uploaded texture id.
  it("rejects missing texture ids", () => {
    const { gl } = makeGl();
    assert.throws(
      () => bindTexturesSlot(gl, new Map(), ["n0", "n1", "n2"], [9, NO_TEXTURE, NO_TEXTURE]),
      (e) => e instanceof CommandBufferError && /texture 9 was never uploaded/.test(e.message),
    );
  });
});

describe("bindPassTexture", () => {
  // Maps pass slots through PASS_UNITS and rejects missing attachments or out-of-range units.
  it("binds valid pass attachments and rejects invalid ones", () => {
    const { gl, log } = makeGl();
    const target = { textures: ["img0", "img1"] };
    bindPassTexture(gl, target, 3, 1, 2);
    assert.deepEqual(log.binds, [[PASS_UNITS[3], "2D", "img1"]]);
    assert.throws(() => bindPassTexture(gl, target, 0, 5, 2), /target 2 has no image 5/);
    assert.throws(() => bindPassTexture(gl, target, 9, 0, 2), /no pass texture unit 9/);
  });
});

describe("bindShadowTarget", () => {
  // Binds the 2D shadow array on SHADOW_UNIT and cube shadow maps on SHADOW_CUBE_UNIT + slot, rejecting non-shadow targets.
  it("binds 2D array and cube shadow targets and rejects colour targets", () => {
    const { gl, log } = makeGl();
    bindShadowTarget(gl, { format: TARGET_SHADOW, cube: false, array: true, textures: ["sarr"] }, 0, 20);
    bindShadowTarget(gl, { format: TARGET_SHADOW_CUBE, cube: true, array: false, textures: ["scube"] }, 2, 11);
    assert.deepEqual(log.binds, [
      [SHADOW_UNIT, "2D_ARRAY", "sarr"],
      [SHADOW_CUBE_UNIT + 2, "CUBE", "scube"],
    ]);
    assert.throws(
      () => bindShadowTarget(gl, { format: TARGET_COLOR, cube: false, textures: ["c"] }, 0, 12),
      /target 12 is not a shadow map/,
    );
  });
});

describe("bindUploadedTexture", () => {
  // Binds an uploaded texture onto LUT_UNIT or PROJECTOR_UNIT and throws on unknown ids.
  it("binds uploaded LUT and projector textures and rejects missing ids", () => {
    const { gl, log } = makeGl();
    const textures = new Map([[2, "lutTex"]]);
    bindUploadedTexture(gl, textures, 2, LUT_UNIT);
    assert.deepEqual(log.binds, [[LUT_UNIT, "2D", "lutTex"]]);
    assert.throws(
      () => bindUploadedTexture(gl, textures, 7, LUT_UNIT),
      (e) => e instanceof CommandBufferError && /texture 7 was never uploaded/.test(e.message),
    );
  });
});

describe("bindUploadedVolume", () => {
  // Binds an uploaded 3D volume texture onto VOLUME_UNIT and throws on missing ids.
  it("binds uploaded volumes and rejects missing ids", () => {
    const { gl, log } = makeGl();
    const volumes = new Map([[1, { tex: "vol1" }]]);
    bindUploadedVolume(gl, volumes, 1);
    assert.deepEqual(log.binds, [[VOLUME_UNIT, "3D", "vol1"]]);
    assert.throws(() => bindUploadedVolume(gl, volumes, 3), /volume 3 was never uploaded/);
  });
});

describe("uploadProbesAtlas", () => {
  // Reallocates on size change and rewrites in place when dimensions match.
  it("reallocates resized probe atlases and updates same-sized ones in place", () => {
    const { gl, log } = makeGl();
    const initial = { tex: { id: 1 }, width: 1, height: 1 };
    const resized = uploadProbesAtlas(gl, initial, { width: 2, height: 1, texels: new Float32Array(8) });
    assert.deepEqual(log.deleted, [initial.tex]);
    assert.deepEqual(log.uploads, [["image", PROBE_UNIT, 2, 1]]);
    const updated = uploadProbesAtlas(gl, resized, { width: 2, height: 1, texels: new Float32Array(8) });
    assert.equal(updated.tex, resized.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", PROBE_UNIT, 2, 1]);
  });
});

describe("clearBoundTarget", () => {
  // Clears color, depth and auxiliary attachments on scene and GI targets.
  it("clears auxiliary attachments only for scene and GI targets", () => {
    const cleared = [];
    const gl = new Proxy({
      COLOR: 1,
      clearBufferfv: (_b, k) => { cleared.push(k); },
    }, { get: (t, k) => (k in t ? t[k] : () => {}) });
    clearBoundTarget(gl, null, [0, 0, 0, 1]);
    assert.deepEqual(cleared, []);
    clearBoundTarget(gl, { format: TARGET_SCENE }, [0, 0, 0, 1]);
    assert.deepEqual(cleared, [1]);
    cleared.length = 0;
    clearBoundTarget(gl, { format: TARGET_GI_SCENE }, [0, 0, 0, 1]);
    assert.deepEqual(cleared, [1, 2, 3]);
  });
});

describe("bindUploadedMesh", () => {
  // Binds an existing VAO and rejects un-uploaded mesh ids.
  it("binds uploaded mesh VAOs and rejects missing ids", () => {
    const bound = [];
    const gl = { bindVertexArray: (v) => bound.push(v) };
    bindUploadedMesh(gl, new Map([[2, { vao: "vao2" }]]), 2);
    assert.deepEqual(bound, ["vao2"]);
    assert.throws(() => bindUploadedMesh(gl, new Map(), 5), /mesh 5 was never uploaded/);
  });
});

describe("updateUploadedMesh", () => {
  // Updates matching vertex counts and rejects missing ids or mismatched float counts.
  it("updates vertex buffers in place and rejects length mismatches", () => {
    const subs = [];
    const gl = {
      ARRAY_BUFFER: "AB",
      bindVertexArray: () => {},
      bindBuffer: () => {},
      bufferSubData: (_t, _o, v) => subs.push(v.length),
    };
    const meshes = new Map([[1, { vbo: "vbo1", floats: 6 }]]);
    updateUploadedMesh(gl, meshes, 1, new Float32Array(6));
    assert.deepEqual(subs, [6]);
    assert.throws(() => updateUploadedMesh(gl, meshes, 1, new Float32Array(3)), /has 6 vertex floats, update has 3/);
    assert.throws(() => updateUploadedMesh(gl, meshes, 9, new Float32Array(6)), /mesh 9 was never uploaded/);
  });
});

describe("replaceUploadedMesh", () => {
  // Replaces both vertex and index buffers on uploaded meshes and rejects missing ids or unaligned counts.
  it("replaces variable-topology mesh geometry and rejects missing ids or invalid counts", () => {
    const makeUploadGl = () => {
      const uploads = [];
      const gl = {
        ARRAY_BUFFER: "AB",
        ELEMENT_ARRAY_BUFFER: "EB",
        DYNAMIC_DRAW: "DYN",
        bindVertexArray: () => {},
        bindBuffer: () => {},
        bufferData: (target, data) => uploads.push([target, data.length]),
      };
      return { gl, getUploads: () => uploads.slice() };
    };
    const { gl, getUploads } = makeUploadGl();
    const m = { vao: "vao1", vbo: "vbo1", ibo: "ibo1", floats: 6, indexCount: 0 };
    const meshes = new Map([[1, m]]);
    replaceUploadedMesh(gl, meshes, 1, new Float32Array(18), Uint32Array.of(0, 1, 2));
    assert.deepEqual(getUploads(), [["AB", 18], ["EB", 3]]);
    assert.equal(m.floats, 18);
    assert.equal(m.indexCount, 3);
    assert.throws(
      () => replaceUploadedMesh(gl, meshes, 1, new Float32Array(5), Uint32Array.of(0, 1, 2)),
      /invalid counts/,
    );
    assert.throws(
      () => replaceUploadedMesh(gl, meshes, 9, new Float32Array(18), Uint32Array.of(0, 1, 2)),
      /mesh 9 was never uploaded/,
    );
  });
});

describe("attachCubeFace", () => {
  // Attaches a face on cube targets and rejects non-cube targets.
  it("attaches cube faces and rejects 2D targets", () => {
    const attached = [];
    const gl = {
      FRAMEBUFFER: "FB",
      COLOR_ATTACHMENT0: "CA0",
      TEXTURE_CUBE_MAP_POSITIVE_X: 10,
      bindFramebuffer: () => {},
      framebufferTexture2D: (_fb, _att, face, tex) => attached.push([face, tex]),
    };
    const cube = { cube: true, fbo: "fbo", textures: ["ctex"] };
    assert.equal(attachCubeFace(gl, cube, 4, 3), cube);
    assert.deepEqual(attached, [[13, "ctex"]]);
    assert.throws(() => attachCubeFace(gl, { cube: false }, 4, 0), /target 4 is not a cube/);
  });
});

describe("attachShadowLayer", () => {
  // Attaches each requested layer of a shadow-array target via framebufferTextureLayer and rejects non-array targets.
  it("attaches shadow array layers and rejects cube or colour targets", () => {
    const attached = [];
    const bound = [];
    const gl = {
      FRAMEBUFFER: "FB",
      COLOR_ATTACHMENT0: "CA0",
      bindFramebuffer: (_t, fbo) => bound.push(fbo),
      framebufferTextureLayer: (_fb, _att, tex, lvl, layer) => attached.push([tex, lvl, layer]),
    };
    const arr = { array: true, fbo: "fboArr", textures: ["arrTex"] };
    assert.equal(attachShadowLayer(gl, arr, 20, 0), arr);
    assert.equal(attachShadowLayer(gl, arr, 20, 3), arr);
    assert.deepEqual(bound, ["fboArr", "fboArr"]);
    assert.deepEqual(attached, [["arrTex", 0, 0], ["arrTex", 0, 3]]);
    assert.throws(() => attachShadowLayer(gl, { array: false, cube: true }, 17, 0), /target 17 is not a shadow array/);
    assert.throws(() => attachShadowLayer(gl, { cube: false }, 1, 0), /target 1 is not a shadow array/);
  });
});

describe("drawFullscreenPass", () => {
  // Draws a fullscreen triangle when valid and rejects non-pass or unbound programs.
  it("draws bound pass programs and rejects invalid pass draws", () => {
    let drawn = 0;
    const gl = { TRIANGLES: "T", bindVertexArray: () => {}, drawArrays: () => { drawn++; } };
    const passes = new Set([5, 7]);
    drawFullscreenPass(gl, passes, 7, 7);
    assert.equal(drawn, 1);
    assert.throws(() => drawFullscreenPass(gl, passes, 4, 4), /program 4 is not a full-screen pass/);
    assert.throws(() => drawFullscreenPass(gl, passes, 5, 7), /pass 7 drawn while program 5 is bound/);
  });
});

describe("setLightsUniform", () => {
  // Writes light count and vector array when a program is bound, and rejects missing program.
  it("writes lights uniform and rejects unbound program", () => {
    const calls = [];
    const gl = {
      uniform4fv: (loc, val) => calls.push(["4fv", loc, val.length]),
      uniform1i: (loc, val) => calls.push(["1i", loc, val]),
    };
    const prog = { lights: "L", lightCount: "C" };
    setLightsUniform(gl, prog, 0, new Float32Array(0));
    setLightsUniform(gl, prog, 1, new Float32Array(16));
    assert.deepEqual(calls, [["1i", "C", 0], ["4fv", "L", 16], ["1i", "C", 1]]);
    assert.throws(() => setLightsUniform(gl, null, 1, new Float32Array(16)), /lights set before any program/);
  });
});

describe("setLightSpectraUniform", () => {
  // Uploads zero-padded 64-float spectral light bands when active, skips inactive uniforms, and rejects missing program.
  it("uploads padded light spectra and rejects unbound program", () => {
    function captureLightSpectra(prog, count, data) {
      let lastCall = null;
      const gl = {
        uniform4fv: (loc, val) => { lastCall = [loc, val.length, val[0], val[7], val[8]]; },
      };
      setLightSpectraUniform(gl, prog, count, data);
      return lastCall;
    }
    const uploaded = captureLightSpectra({ lightBands: "B" }, 1, new Float32Array([1, 2, 3, 4, 5, 6, 7, 8]));
    assert.deepEqual(uploaded, ["B", 64, 1, 8, 0]);
    const skipped = captureLightSpectra({ lightBands: null }, 1, new Float32Array(8));
    assert.equal(skipped, null);
    assert.throws(() => captureLightSpectra(null, 1, new Float32Array(8)), /light spectra set before any program/);
  });
});

describe("bindCloudShadowTarget", () => {
  // Binds a 2D cloud shadow render target onto CLOUD_SHADOW_UNIT and rejects targets without a colour image.
  it("binds a cloud shadow target and rejects missing colour images", () => {
    const { gl, log } = makeGl();
    bindCloudShadowTarget(gl, { textures: ["cshadow"] }, 34);
    assert.deepEqual(log.binds, [[CLOUD_SHADOW_UNIT, "2D", "cshadow"]]);
    assert.throws(
      () => bindCloudShadowTarget(gl, { textures: [] }, 34),
      (e) => e instanceof CommandBufferError && /cloud shadow target 34 has no colour image/.test(e.message),
    );
  });
});

describe("upsertVolume", () => {
  // Reuses existing texture on same dimensions and wrap mode, reallocating on resize or wrap change.
  it("reuses same-size volumes and reallocates on resize or repeat change", () => {
    const deleted = [];
    const gl = { deleteTexture: (t) => deleted.push(t) };
    let seq = 1;
    const uploader = (_gl, _w, _h, _d, _data, existing = null) => existing ?? `tex${seq++}`;
    const volumes = new Map();
    upsertVolume(gl, volumes, 0, 2, 2, 2, new Uint8Array(8), uploader);
    assert.equal(volumes.get(0).tex, "tex1");
    upsertVolume(gl, volumes, 0, 2, 2, 2, new Uint8Array(8), uploader);
    assert.equal(volumes.get(0).tex, "tex1");
    assert.deepEqual(deleted, []);
    upsertVolume(gl, volumes, 0, 2, 2, 2, new Uint8Array(8), uploader, true);
    assert.equal(volumes.get(0).tex, "tex2");
    assert.deepEqual(deleted, ["tex1"]);
    upsertVolume(gl, volumes, 0, 3, 3, 3, new Uint8Array(27), uploader, true);
    assert.equal(volumes.get(0).tex, "tex3");
    assert.deepEqual(deleted, ["tex1", "tex2"]);
  });
});

describe("bindOneProgramSamplers and terrain atlas", () => {
  // Binds one program's terrain height sampler to TERRAIN_HEIGHT_UNIT.
  it("binds u_terrainHeightMap on a single program", () => {
    const { gl, log } = makeGl();
    bindOneProgramSamplers(gl, {});
    assert.equal(log.samplers.u_terrainHeightMap, TERRAIN_HEIGHT_UNIT);
  });

  // Allocates, updates in place on same size, reallocates on resize, and binds the terrain atlas.
  it("uploads, updates in place, reallocates and binds the terrain height atlas", () => {
    const { gl, log } = makeGl();
    const first = uploadTerrainAtlas(gl, null, { width: 4, height: 2, texels: new Uint32Array(8) });
    assert.deepEqual(log.uploads.at(-1), ["image", TERRAIN_HEIGHT_UNIT, 4, 2]);
    const same = uploadTerrainAtlas(gl, first, { width: 4, height: 2, texels: new Uint32Array(8) });
    assert.equal(same.tex, first.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", TERRAIN_HEIGHT_UNIT, 4, 2]);
    const resized = uploadTerrainAtlas(gl, same, { width: 8, height: 2, texels: new Uint32Array(16) });
    assert.deepEqual(log.deleted, [first.tex]);
    assert.deepEqual(log.uploads.at(-1), ["image", TERRAIN_HEIGHT_UNIT, 8, 2]);
    log.binds.length = 0;
    bindTerrainAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindTerrainAtlas(gl, resized);
    assert.deepEqual(log.binds, [[TERRAIN_HEIGHT_UNIT, "2D", resized.tex]]);
  });

  // Allocates, updates in place on same size, reallocates on resize, and binds the grass bend atlas.
  it("uploads updates in place reallocates and binds the grass bend atlas", () => {
    const { gl, log } = makeGl();
    const first = uploadGrassBendAtlas(gl, null, { width: 4, height: 4, texels: new Uint32Array(16) });
    assert.deepEqual(log.uploads.at(-1), ["image", GRASS_BEND_UNIT, 4, 4]);
    const same = uploadGrassBendAtlas(gl, first, { width: 4, height: 4, texels: new Uint32Array(16) });
    assert.equal(same.tex, first.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", GRASS_BEND_UNIT, 4, 4]);
    const resized = uploadGrassBendAtlas(gl, same, { width: 8, height: 4, texels: new Uint32Array(32) });
    assert.deepEqual(log.deleted, [first.tex]);
    assert.deepEqual(log.uploads.at(-1), ["image", GRASS_BEND_UNIT, 8, 4]);
    log.binds.length = 0;
    bindGrassBendAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindGrassBendAtlas(gl, resized);
    assert.deepEqual(log.binds, [[GRASS_BEND_UNIT, "2D", resized.tex]]);
  });

  // Allocates, updates in place, reallocates on resize, and binds the sky IBL and LTC+IES light LUT atlases.
  it("uploads updates in place reallocates and binds sky IBL and light LUT atlases", () => {
    const { gl, log } = makeGl();
    bindOneProgramSamplers(gl, {});
    assert.equal(log.samplers.u_skyIbl, SKY_IBL_UNIT);
    assert.equal(log.samplers.u_reflProbes, REFL_PROBES_UNIT);

    const rp1 = uploadReflProbesAtlas(gl, null, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.deepEqual(log.uploads.at(-1), ["image", REFL_PROBES_UNIT, 4, 2]);
    const rp2 = uploadReflProbesAtlas(gl, rp1, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.equal(rp2.tex, rp1.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", REFL_PROBES_UNIT, 4, 2]);
    const rp3 = uploadReflProbesAtlas(gl, rp2, { width: 8, height: 2, texels: new Float32Array(64) });
    assert.deepEqual(log.deleted, [rp1.tex]);
    log.binds.length = 0;
    bindReflProbesAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindReflProbesAtlas(gl, rp3);
    assert.deepEqual(log.binds, [[REFL_PROBES_UNIT, "2D", rp3.tex]]);
    log.deleted.length = 0;

    const sky1 = uploadSkyIblAtlas(gl, null, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.deepEqual(log.uploads.at(-1), ["image", SKY_IBL_UNIT, 4, 2]);
    const sky2 = uploadSkyIblAtlas(gl, sky1, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.equal(sky2.tex, sky1.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", SKY_IBL_UNIT, 4, 2]);
    const sky3 = uploadSkyIblAtlas(gl, sky2, { width: 8, height: 2, texels: new Float32Array(64) });
    assert.deepEqual(log.deleted, [sky1.tex]);
    log.binds.length = 0;
    bindSkyIblAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindSkyIblAtlas(gl, sky3);
    assert.deepEqual(log.binds, [[SKY_IBL_UNIT, "2D", sky3.tex]]);

    const lut1 = uploadLightLutAtlas(gl, null, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.deepEqual(log.uploads.at(-1), ["image", LUT_UNIT, 4, 2]);
    const lut2 = uploadLightLutAtlas(gl, lut1, { width: 4, height: 2, texels: new Float32Array(32) });
    assert.equal(lut2.tex, lut1.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub", LUT_UNIT, 4, 2]);
    const lut3 = uploadLightLutAtlas(gl, lut2, { width: 4, height: 3, texels: new Float32Array(48) });
    assert.deepEqual(log.deleted, [sky1.tex, lut1.tex]);
    log.binds.length = 0;
    bindLightLutAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindLightLutAtlas(gl, lut3);
    assert.deepEqual(log.binds, [[LUT_UNIT, "2D", lut3.tex]]);
  });

  // Allocates, updates in place on same cube size, reallocates on resize, and binds the 3D grading LUT.
  it("uploads updates in place reallocates and binds the 3D grading LUT", () => {
    const { gl, log } = makeGl();
    const first = uploadGradingLutAtlas(gl, null, { size: 2, texels: new Uint32Array(8) });
    assert.deepEqual(log.uploads.at(-1), ["image3d", GRADING_LUT_UNIT, 2, 2, 2]);
    const same = uploadGradingLutAtlas(gl, first, { size: 2, texels: new Uint32Array(8) });
    assert.equal(same.tex, first.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub3d", GRADING_LUT_UNIT, 2, 2, 2]);
    const resized = uploadGradingLutAtlas(gl, same, { size: 4, texels: new Uint32Array(64) });
    assert.deepEqual(log.deleted, [first.tex]);
    assert.deepEqual(log.uploads.at(-1), ["image3d", GRADING_LUT_UNIT, 4, 4, 4]);
    log.binds.length = 0;
    bindGradingLutAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindGradingLutAtlas(gl, resized);
    assert.deepEqual(log.binds, [[GRADING_LUT_UNIT, "3D", resized.tex]]);
  });

  // Allocates, updates in place on same cube size, reallocates on resize, and binds the 3D cloud detail volume.
  it("uploads updates in place reallocates and binds the 3D cloud detail volume", () => {
    const { gl, log } = makeGl();
    const first = uploadCloudDetailAtlas(gl, null, { size: 2, texels: new Uint32Array(8) });
    assert.deepEqual(log.uploads.at(-1), ["image3d", CLOUD_DETAIL_UNIT, 2, 2, 2]);
    const same = uploadCloudDetailAtlas(gl, first, { size: 2, texels: new Uint32Array(8) });
    assert.equal(same.tex, first.tex);
    assert.deepEqual(log.uploads.at(-1), ["sub3d", CLOUD_DETAIL_UNIT, 2, 2, 2]);
    const resized = uploadCloudDetailAtlas(gl, same, { size: 4, texels: new Uint32Array(64) });
    assert.deepEqual(log.deleted, [first.tex]);
    assert.deepEqual(log.uploads.at(-1), ["image3d", CLOUD_DETAIL_UNIT, 4, 4, 4]);
    log.binds.length = 0;
    bindCloudDetailAtlas(gl, null);
    assert.deepEqual(log.binds, []);
    bindCloudDetailAtlas(gl, resized);
    assert.deepEqual(log.binds, [[CLOUD_DETAIL_UNIT, "3D", resized.tex]]);
  });
});
