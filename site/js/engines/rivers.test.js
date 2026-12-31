import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  SCENE_CODES,
  decodeReadouts,
  riversFromExports,
  sceneCodeFor,
} from "./rivers.js";

function makeFakeRiversWasm({ ok = 1, errorMessage = "", width = 2, height = 2 } = {}) {
  const buffer = new ArrayBuffer(8192);
  const bytes = new Uint8Array(buffer);
  const errBytes = new TextEncoder().encode(errorMessage);
  bytes.set(errBytes, 0);

  const f64 = new Float64Array(buffer);
  const bedOff = 32;
  const depthOff = 40;
  const vxOff = 48;
  const vzOff = 56;
  const frOff = 64;
  const roOff = 72;
  f64.set([1.0, 0.8, 0.6, 0.4], bedOff);
  f64.set([0.5, 0.6, 0.7, 0.8], depthOff);
  f64.set([1.2, 1.4, 1.1, 1.3], vxOff);
  f64.set([0.1, -0.1, 0.0, 0.2], vzOff);
  f64.set([0.54, 0.58, 0.42, 0.46], frOff);
  f64.set([2.5, 0.8, 1.4, 0.58, 10.4, 1.0, 3.2, 0.03, 50.0, 0.45], roOff);

  const f32 = new Float32Array(buffer);
  const u32 = new Uint32Array(buffer);
  const vertOff = 256; // byte 1024
  const idxOff = 320; // byte 1280
  const surfOff = 384; // byte 1536
  const cmdOff = 448; // byte 1792
  const texByteOff = 2048;
  f32.set([0, 0, 0, 0, 1, 0], vertOff);
  u32.set([0, 1, 2], idxOff);
  f32.set([0, 0, 1, 0, 0, 1], surfOff);
  u32.set([101, 202, 303, 404], cmdOff);
  bytes.set([10, 20, 30, 255], texByteOff);

  const calls = [];
  let waterVersion = 1;
  let terrainVersion = 1;
  let textureVersion = 1;
  const maxVersion = () => Math.max(waterVersion, terrainVersion, textureVersion);
  const exports = {
    memory: { buffer },
    rivers_abi_version: () => ABI_VERSION,
    rivers_last_error_ptr: () => 0,
    rivers_last_error_len: () => errBytes.length,
    rivers_new: (...args) => {
      calls.push(["new", ...args]);
      waterVersion = 1;
      terrainVersion = 1;
      textureVersion = 1;
      return ok;
    },
    rivers_step: (...args) => {
      calls.push(["step", ...args]);
      waterVersion = maxVersion() + 1;
      return ok;
    },
    rivers_breach_dam: () => {
      calls.push(["breach"]);
      terrainVersion = maxVersion() + 1;
      return ok;
    },
    rivers_set_rain: (r) => {
      calls.push(["rain", r]);
      return ok;
    },
    rivers_set_weir: (h) => {
      calls.push(["weir", h]);
      terrainVersion = maxVersion() + 1;
      return ok;
    },
    rivers_set_manning: (n) => {
      calls.push(["manning", n]);
      return ok;
    },
    rivers_set_overlay: (m) => {
      calls.push(["overlay", m]);
      textureVersion = maxVersion() + 1;
      return ok;
    },
    rivers_width: () => width,
    rivers_height: () => height,
    rivers_cell_size: () => 2.0,
    rivers_bed_ptr: () => bedOff * 8,
    rivers_depth_ptr: () => depthOff * 8,
    rivers_vx_ptr: () => vxOff * 8,
    rivers_vz_ptr: () => vzOff * 8,
    rivers_froude_ptr: () => frOff * 8,
    rivers_readouts_ptr: () => roOff * 8,
    rivers_readouts_len: () => 10,
    rivers_render_frame: (w, h) => {
      calls.push(["render", w, h]);
      return 4;
    },
    rivers_commands_ptr: () => cmdOff * 4,
    rivers_set_camera: (yaw, pitch, dist) => {
      calls.push(["camera", yaw, pitch, dist]);
      return 1;
    },
    rivers_orbit: (dy, dp) => {
      calls.push(["orbit", dy, dp]);
      return 1;
    },
    rivers_zoom: (f) => {
      calls.push(["zoom", f]);
      return 1;
    },
    rivers_click_terrain: (px, py, w, h) => {
      calls.push(["click", px, py, w, h]);
      return 1;
    },
    rivers_mesh_version: () => maxVersion(),
    rivers_water_mesh_version: () => waterVersion,
    rivers_terrain_version: () => terrainVersion,
    rivers_texture_version: () => textureVersion,
    rivers_fingerprint: () => 0x12345678n,
    rivers_det_probe: () => 1n,
    rivers_det_replay: () => 1n,
    rivers_mesh_count: () => 2,
    rivers_mesh_vertices_len: () => 6,
    rivers_mesh_vertices_ptr: () => vertOff * 4,
    rivers_mesh_indices_len: () => 3,
    rivers_mesh_indices_ptr: () => idxOff * 4,
    rivers_mesh_surface_len: () => 6,
    rivers_mesh_surface_ptr: () => surfOff * 4,
    rivers_texture_count: () => 4,
    rivers_texture_width: () => 1,
    rivers_texture_height: () => 1,
    rivers_texture_srgb: (id) => (id % 2 === 0 ? 1 : 0),
    rivers_texture_ptr: () => texByteOff,
    rivers_texture_len: () => 4,
  };
  return { exports, calls };
}

describe("rivers engine bridge", () => {
  // rivers metadata exposes the expected engine name, ABI version, and 3D export list
  it("exposes expected metadata and ABI exports", () => {
    assert.equal(ENGINE, "rivers");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("rivers_abi_version"));
    assert.ok(EXPORTS.includes("rivers_new"));
    assert.ok(EXPORTS.includes("rivers_render_frame"));
    assert.ok(EXPORTS.includes("rivers_mesh_count"));
    assert.ok(EXPORTS.includes("rivers_water_mesh_version"));
    assert.ok(EXPORTS.includes("rivers_terrain_version"));
    assert.ok(EXPORTS.includes("rivers_texture_version"));
    assert.ok(EXPORTS.includes("rivers_texture_count"));
    assert.ok(EXPORTS.includes("rivers_fingerprint"));
  });

  // sceneCodeFor maps every valid preset name and integer code and rejects unknown names
  it("resolves scene names and rejects unknown scenes", () => {
    assert.equal(sceneCodeFor("valley"), SCENE_CODES.valley);
    assert.equal(sceneCodeFor("dam-break"), SCENE_CODES["dam-break"]);
    assert.equal(sceneCodeFor("weir"), SCENE_CODES.weir);
    assert.equal(sceneCodeFor("basin"), SCENE_CODES.basin);
    assert.equal(sceneCodeFor(2), 2);
    assert.throws(() => sceneCodeFor("glacier"), /unknown river scene/);
    assert.throws(() => sceneCodeFor(9), /unknown river scene/);
  });

  // decodeReadouts extracts all ten summary fields with safe defaults for short buffers
  it("decodes flat readout buffers with safe fallbacks", () => {
    const ro = decodeReadouts(new Float64Array([1.5, 2.0, 3.5, 1.8, 420.0, 0.75, 12.5, 0.045, 80, 1]));
    assert.equal(ro.time, 1.5);
    assert.equal(ro.maxDepth, 2.0);
    assert.equal(ro.maxSpeed, 3.5);
    assert.equal(ro.maxFroude, 1.8);
    assert.equal(ro.waterVolume, 420.0);
    assert.equal(ro.wetFraction, 0.75);
    assert.equal(ro.outletDischarge, 12.5);
    assert.equal(ro.manningN, 0.045);
    assert.equal(ro.rainMmHr, 80);
    assert.equal(ro.structureValue, 1);

    const empty = decodeReadouts(new Float64Array(0));
    assert.equal(empty.time, 0);
    assert.equal(empty.manningN, 0.03);
  });

  // riversFromExports forwards scene controls, 3D camera, mesh, texture, and frame commands
  it("forwards controls and reads 3D meshes textures and frame commands", () => {
    const { exports, calls } = makeFakeRiversWasm();
    const api = riversFromExports(exports);

    const s0 = api.createScene({ scene: "dam-break", manningN: 0.045, rainMmHr: 25, damBroken: true, weirHeight: 0.5 });
    assert.equal(s0.width, 2);
    assert.equal(s0.height, 2);
    assert.equal(s0.cellSize, 2.0);
    assert.equal(s0.depth[3], 0.8);
    assert.equal(s0.readouts.maxFroude, 0.58);

    const v0 = api.meshVersion();
    assert.equal(api.waterMeshVersion(), 1);
    assert.equal(api.terrainVersion(), 1);
    assert.equal(api.textureVersion(), 1);
    assert.equal(api.waterMeshId(), 1);
    api.step(3, 0.05);
    assert.equal(api.meshVersion(), v0 + 1);
    assert.equal(api.waterMeshVersion(), v0 + 1);
    assert.equal(api.terrainVersion(), 1);
    api.breachDam();
    assert.ok(api.terrainVersion() > 1);
    api.setRain(120);
    api.setWeir(0.6);
    api.setManning(0.013);
    const texBeforeOverlay = api.textureVersion();
    api.setOverlay("froude");
    assert.ok(api.textureVersion() > texBeforeOverlay);
    const singleMesh = api.mesh(1);
    assert.equal(singleMesh.id, 1);
    assert.equal(singleMesh.vertices.length, 6);
    api.setCamera(0.5, 0.4, 20.0);
    api.orbit(0.1, -0.05);
    api.zoom(1.1);
    const hit = api.clickTerrain(100, 80, 640, 480);
    assert.equal(hit.width, 2);
    assert.equal(api.fingerprint(), 0x12345678n);

    const meshes = api.meshes();
    assert.equal(meshes.length, 2);
    assert.equal(meshes[0].vertices.length, 6);
    assert.equal(meshes[0].indices.length, 3);
    assert.equal(meshes[0].surface.length, 6);

    const textures = api.textures();
    assert.equal(textures.length, 4);
    assert.equal(textures[0].srgb, true);
    assert.equal(textures[1].srgb, false);
    assert.equal(textures[0].pixels[0], 10);

    const words = api.renderFrame(640, 480);
    assert.deepEqual([...words], [101, 202, 303, 404]);

    assert.deepEqual(calls, [
      ["new", 1, 0.045, 25, 1, 0.5],
      ["step", 3, 0.05],
      ["breach"],
      ["rain", 120],
      ["weir", 0.6],
      ["manning", 0.013],
      ["overlay", 1],
      ["camera", 0.5, 0.4, 20.0],
      ["orbit", 0.1, -0.05],
      ["zoom", 1.1],
      ["click", 100, 80, 640, 480],
      ["render", 640, 480],
    ]);
  });

  // riversFromExports surfaces bridge errors whenever a WASM call returns 0
  it("throws bridge error message when WASM returns zero", () => {
    const { exports } = makeFakeRiversWasm({ ok: 0, errorMessage: "invalid Manning roughness" });
    const api = riversFromExports(exports);
    assert.throws(() => api.setManning(-0.5), /invalid Manning roughness/);
  });
});
