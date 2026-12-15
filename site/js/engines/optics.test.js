import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeDepthProfile,
  decodePoolEval,
  decodeSpectralEval,
  encodeBasinCode,
  opticsFromExports,
  renderCausticFrame,
  uploadCausticMeshes,
  uploadCausticTextures,
} from "./optics.js";

function makeFakeOpticsExports(overrides = {}) {
  const buffer = new ArrayBuffer(4096);
  const exports = {
    memory: { buffer },
  };
  for (const name of EXPORTS) {
    exports[name] = () => 0;
  }
  exports.optics_abi_version = () => ABI_VERSION;
  exports.optics_pool_new = () => 1;
  exports.optics_fresnel_transmittance = (cosI) => (cosI > 0 ? 0.9796 : 0);
  return Object.assign(exports, overrides);
}

describe("decodePoolEval", () => {
  // Verifies decodePoolEval maps the 12-float bridge layout into named pool metrics
  test("decodes all twelve f64 pool metrics in order", () => {
    const raw = Float64Array.from([
      128, 128, 0.946, 0.9796, 1.0, 3.25, 3.63, 3.55, 3.55, 1.25, 1.0, 0.015,
    ]);
    const m = decodePoolEval(raw);
    assert.equal(m.nx, 128);
    assert.equal(m.ny, 128);
    assert.equal(m.flatIrradiance, 0.946);
    assert.equal(m.transmittance, 0.9796);
    assert.equal(m.meanRatio, 1.0);
    assert.equal(m.peakRatio, 3.25);
    assert.equal(m.incidentPower, 3.63);
    assert.equal(m.transmittedPower, 3.55);
    assert.equal(m.totalFloorPower, 3.55);
    assert.equal(m.time, 1.25);
    assert.equal(m.lensFocalDepth, 1.0);
    assert.equal(m.surfaceMaxAbs, 0.015);
  });
});

describe("decodeDepthProfile", () => {
  // Verifies decodeDepthProfile pairs alternating depth and peakRatio samples
  test("decodes paired depth and peakRatio floats and handles empty input", () => {
    assert.deepEqual(decodeDepthProfile(Float64Array.from([])), []);
    const pts = decodeDepthProfile(Float64Array.from([0.25, 1.1, 1.0, 5.4, 2.5, 1.3]));
    assert.deepEqual(pts, [
      { depth: 0.25, peakRatio: 1.1 },
      { depth: 1.0, peakRatio: 5.4 },
      { depth: 2.5, peakRatio: 1.3 },
    ]);
  });
});

describe("opticsFromExports", () => {
  // Verifies CausticPool delegates lifecycle, eval, depthProfile, and fresnelTransmittance calls
  test("wraps CausticPool methods and splits surface and floor RGBA views", () => {
    const calls = [];
    const exports = makeFakeOpticsExports({
      optics_pool_calm: (h) => { calls.push(["calm", h]); return 0; },
      optics_pool_add_source: (h, x, y, f, a) => { calls.push(["addSource", h, x, y, f, a]); return 0; },
      optics_pool_drop: (h, x, y, r, a) => { calls.push(["drop", h, x, y, r, a]); return 0; },
      optics_pool_step: (h, n) => { calls.push(["step", h, n]); return 0; },
      optics_pool_set_lens: (h, r, ap) => { calls.push(["setLens", h, r, ap]); return 0; },
      optics_pool_free: (h) => { calls.push(["free", h]); return 0; },
      optics_pool_eval: () => {
        const f64 = new Float64Array(exports.memory.buffer, 64, 12);
        f64.set([2, 2, 0.98, 0.9796, 1.0, 2.1, 4.0, 3.92, 3.92, 0.5, 1.0, 0.01]);
        const rgba = new Uint8Array(exports.memory.buffer, 512, 32);
        rgba.fill(10, 0, 16);
        rgba.fill(200, 16, 32);
        return 0;
      },
      optics_out_ptr: () => 64,
      optics_out_len: () => 12,
      optics_rgba_ptr: () => 512,
      optics_rgba_len: () => 32,
      optics_pool_depth_profile: () => {
        const f64 = new Float64Array(exports.memory.buffer, 256, 4);
        f64.set([0.5, 1.5, 1.0, 4.2]);
        return 0;
      },
    });

    const api = opticsFromExports(exports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.fresnelTransmittance(1.0), 0.9796);

    const pool = new api.CausticPool(2, 2, 0.015);
    pool.calm();
    pool.addSource(0.2, 0.3, 1.2, 0.01);
    pool.drop(0.5, 0.5, 0.1, 0.02);
    pool.step(5);
    pool.setLens(0.25, 0.08);
    const ev = pool.eval({ sunAltDeg: 80, sunAzDeg: 20, depth: 1.0, nWater: 1.333 });
    assert.equal(ev.metrics.nx, 2);
    assert.equal(ev.metrics.peakRatio, 2.1);
    assert.equal(ev.surfaceRgba.length, 16);
    assert.equal(ev.floorRgba.length, 16);
    assert.equal(ev.surfaceRgba[0], 10);
    assert.equal(ev.floorRgba[0], 200);

    exports.optics_out_ptr = () => 256;
    exports.optics_out_len = () => 4;
    const profile = pool.depthProfile({ samples: 2 });
    assert.deepEqual(profile, [
      { depth: 0.5, peakRatio: 1.5 },
      { depth: 1.0, peakRatio: 4.2 },
    ]);

    pool.free();
    pool.free(); // second free is a no-op
    assert.equal(calls.filter(([name]) => name === "free").length, 1);
  });

  // Verifies CausticPool constructor throws bridge lastError when allocation returns handle 0
  test("surfaces bridge last error when pool creation fails", () => {
    const msg = new TextEncoder().encode("invalid pool dimensions");
    const exports = makeFakeOpticsExports({
      optics_pool_new: () => 0,
      optics_last_error_ptr: () => 32,
      optics_last_error_len: () => msg.length,
    });
    new Uint8Array(exports.memory.buffer, 32, msg.length).set(msg);
    const api = opticsFromExports(exports);
    assert.throws(() => new api.CausticPool(1, 1, 0.01), /invalid pool dimensions/);
  });
});

describe("decodeSpectralEval", () => {
  // Verifies decodeSpectralEval decodes all 20 spectral metrics including RGB indices and focal shift
  test("decodes base and spectral metrics from 20 f64 floats", () => {
    const raw = Float64Array.from([
      128, 128, 0.946, 0.9796, 1.0, 3.25, 3.63, 3.55, 3.55, 1.25, 1.0, 0.015,
      1.331, 1.335, 1.34, 3.1, 3.25, 3.4, 1e-13, 0.02,
    ]);
    const m = decodeSpectralEval(raw);
    assert.equal(m.nx, 128);
    assert.equal(m.nRed, 1.331);
    assert.equal(m.nGreen, 1.335);
    assert.equal(m.nBlue, 1.34);
    assert.equal(m.peakRed, 3.1);
    assert.equal(m.peakGreen, 3.25);
    assert.equal(m.peakBlue, 3.4);
    assert.equal(m.maxChannelEnergyError, 1e-13);
    assert.equal(m.focalSeparation, 0.02);
  });
});

describe("encodeBasinCode", () => {
  // Verifies basin preset names and numeric tags map to 0 for pool and 1 for creek
  test("maps pool and creek names and numeric codes consistently", () => {
    assert.equal(encodeBasinCode("pool"), 0);
    assert.equal(encodeBasinCode(0), 0);
    assert.equal(encodeBasinCode("creek"), 1);
    assert.equal(encodeBasinCode(1), 1);
    assert.equal(encodeBasinCode("unknown"), 0);
  });
});

function makeRecordingExecutor() {
  const meshes = new Map();
  const textures = new Map();
  return {
    uploadMesh(i, verts, idx, surf) {
      meshes.set(i, {
        vertsLen: verts.length,
        idxLen: idx.length,
        surfLen: surf ? surf.length : null,
      });
    },
    uploadTexture(i, w, h, px, srgb) {
      textures.set(i, { w, h, bytes: px.length, srgb });
    },
    meshCount: () => meshes.size,
    meshInfo: (i) => meshes.get(i),
    textureCount: () => textures.size,
    textureInfo: (i) => textures.get(i),
    clearTextures: () => textures.clear(),
  };
}

describe("CausticPool 3D scene bridge", () => {
  // Verifies 3D scene methods delegate basin, dispersion, camera, poke, spectral eval, and uploads
  test("delegates 3D scene controls, mesh and texture uploads, and frame encoding", () => {
    const state = { basinCode: -1, dispersion: 0, cam: null, orbit: null, zoom: 0 };
    const exports = makeFakeOpticsExports({
      optics_caustics_set_basin: (_h, code) => { state.basinCode = code; return 0; },
      optics_caustics_set_dispersion: (_h, s) => { state.dispersion = s; return 0; },
      optics_caustics_set_camera: (_h, y, p, d) => { state.cam = [y, p, d]; return 0; },
      optics_caustics_orbit: (_h, dy, dp) => { state.orbit = [dy, dp]; return 0; },
      optics_caustics_zoom: (_h, f) => { state.zoom = f; return 0; },
      optics_caustics_poke_at: (_h, px, py) => (px > 0 && py > 0 ? 1 : 0),
      optics_caustics_eval_spectral: () => {
        const f64 = new Float64Array(exports.memory.buffer, 128, 20);
        f64.set([
          64, 64, 0.9, 0.98, 1.0, 2.5, 3.0, 2.94, 2.94, 0.4, 0.0, 0.01,
          1.331, 1.335, 1.34, 2.4, 2.5, 2.6, 2e-14, 0.02,
        ]);
        return 0;
      },
      optics_out_ptr: () => 128,
      optics_out_len: () => 20,
      optics_caustics_mesh_count: () => 2,
      optics_caustics_mesh_vertices_ptr: () => 512,
      optics_caustics_mesh_vertices_len: () => 6,
      optics_caustics_mesh_indices_ptr: () => 600,
      optics_caustics_mesh_indices_len: () => 3,
      optics_caustics_mesh_surface_ptr: () => 640,
      optics_caustics_mesh_surface_len: (_h, i) => (i === 0 ? 6 : 0),
      optics_caustics_texture_count: () => 3,
      optics_caustics_texture_width: () => 2,
      optics_caustics_texture_height: () => 2,
      optics_caustics_texture_srgb: (_h, i) => (i < 2 ? 1 : 0),
      optics_caustics_texture_ptr: () => 700,
      optics_caustics_texture_len: () => 16,
      optics_caustics_render_frame: () => 4,
      optics_caustics_cmd_ptr: () => 800,
      optics_caustics_cmd_len: () => 4,
    });
    new Uint32Array(exports.memory.buffer, 800, 4).set([11, 22, 33, 44]);

    const api = opticsFromExports(exports);
    const pool = new api.CausticPool(64, 64, 0.03);
    pool.setBasin("creek");
    pool.setDispersion(2.0);
    pool.setCamera({ yaw: 0.5, pitch: 0.7, distance: 2.5 });
    pool.orbit(4, -2);
    pool.zoom(1.1);
    assert.equal(state.basinCode, 1);
    assert.equal(state.dispersion, 2.0);
    assert.deepEqual(state.cam, [0.5, 0.7, 2.5]);
    assert.deepEqual(state.orbit, [4, -2]);
    assert.equal(state.zoom, 1.1);
    assert.equal(pool.pokeAt(100, 100, 640, 400), true);
    assert.equal(pool.pokeAt(0, 0, 640, 400), false);

    const spec = pool.evalSpectral({ sunAltDeg: 75, depth: 1.0, dispersion: 1.0 });
    assert.equal(spec.nBlue, 1.34);
    assert.equal(spec.focalSeparation, 0.02);

    const exec = makeRecordingExecutor();
    pool.uploadMeshes(exec);
    assert.equal(exec.meshCount(), 2);
    assert.deepEqual(exec.meshInfo(0), { vertsLen: 6, idxLen: 3, surfLen: 6 });
    assert.deepEqual(exec.meshInfo(1), { vertsLen: 6, idxLen: 3, surfLen: null });

    pool.uploadTextures(exec, false);
    assert.equal(exec.textureCount(), 3);
    assert.equal(exec.textureInfo(0).srgb, true);
    assert.equal(exec.textureInfo(2).srgb, false);

    exec.clearTextures();
    pool.uploadTextures(exec, true);
    assert.equal(exec.textureCount(), 2);

    const words = pool.renderFrame(640, 400);
    assert.deepEqual(Array.from(words), [11, 22, 33, 44]);

    // Directly exercise exported helper functions from optics-scene.js
    const directExec = makeRecordingExecutor();
    uploadCausticMeshes(exports, api.bridge, pool.handle, directExec);
    assert.equal(directExec.meshCount(), 2);
    uploadCausticTextures(exports, api.bridge, pool.handle, directExec, false);
    assert.equal(directExec.textureCount(), 3);
    const directWords = renderCausticFrame(exports, api.bridge, pool.handle, 320, 200);
    assert.deepEqual(Array.from(directWords), [11, 22, 33, 44]);
  });
});
