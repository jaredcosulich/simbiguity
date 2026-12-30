import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  QuakesBridge,
  readBuildingSummaries,
  readChangedMeshDescriptors,
  readChangedTextureDescriptors,
  readMeshDescriptor,
  readMeshDescriptors,
  readTextureDescriptor,
  readTextureDescriptors,
  SCENES,
} from "./quakes-bridge.js";

function makeFakeWasm(overrides = {}) {
  const mem = new ArrayBuffer(4096);
  const verts = new Float32Array(mem, 64, 6);
  verts.set([1, 2, 3, 0, 1, 0]);
  const indices = new Uint32Array(mem, 128, 3);
  indices.set([0, 1, 2]);
  const surface = new Float32Array(mem, 192, 6);
  surface.set([0, 0, 1, 0, 0, 1]);
  const pixels = new Uint8Array(mem, 256, 4);
  pixels.set([200, 120, 60, 255]);
  const cmds = new Uint32Array(mem, 320, 4);
  cmds.set([10, 20, 30, 40]);
  const buildings = new Float64Array(mem, 512, 10);
  buildings.set([2, 0.2, 0.01, 0.001, 0.002, 6, 0.6, 0.08, 0.004, 0.009]);
  const errBytes = new TextEncoder().encode("bad param");
  new Uint8Array(mem, 1024, errBytes.length).set(errBytes);

  const calls = [];
  const w = {
    memory: { buffer: mem },
    calls,
    quakes_last_error_ptr: () => 1024,
    quakes_last_error_len: () => errBytes.length,
    quakes_new: (...a) => { calls.push(["new", ...a]); return 0; },
    quakes_step: (...a) => { calls.push(["step", ...a]); return 0; },
    quakes_set_params: (...a) => { calls.push(["params", ...a]); return 0; },
    quakes_drag_driver: (...a) => { calls.push(["drag", ...a]); return 0; },
    quakes_trigger_quake: (...a) => { calls.push(["trigger", ...a]); return 0; },
    quakes_set_station: (...a) => { calls.push(["station", ...a]); return 0; },
    quakes_set_time_scale: (...a) => { calls.push(["timeScale", ...a]); return 0; },
    quakes_set_visual_gain: (...a) => { calls.push(["visualGain", ...a]); return 0; },
    quakes_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    quakes_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    quakes_set_camera: (...a) => { calls.push(["camera", ...a]); return 0; },
    quakes_pick: () => 1,
    quakes_pick_x: () => -5.5,
    quakes_pick_y: () => 3.25,
    quakes_mesh_version: () => 7,
    quakes_texture_version: () => 3,
    quakes_mesh_count: () => 1,
    quakes_mesh_vertices_len: () => 6,
    quakes_mesh_vertices_ptr: () => 64,
    quakes_mesh_indices_len: () => 3,
    quakes_mesh_indices_ptr: () => 128,
    quakes_mesh_surface_len: () => 6,
    quakes_mesh_surface_ptr: () => 192,
    quakes_texture_count: () => 1,
    quakes_texture_width: () => 1,
    quakes_texture_height: () => 1,
    quakes_texture_srgb: () => 1,
    quakes_texture_pixels_len: () => 4,
    quakes_texture_pixels_ptr: () => 256,
    quakes_encode: () => 4,
    quakes_commands_ptr: () => 320,
    quakes_buildings_len: () => 10,
    quakes_buildings_ptr: () => 512,
    quakes_fingerprint: () => 42n,
  };
  return Object.assign(w, overrides);
}

describe("QuakesBridge", () => {
  // Dispatches scene lifecycle, camera, pick, and readout commands cleanly
  it("dispatches scene and camera commands and copies 3D buffers", () => {
    const w = makeFakeWasm();
    const bridge = new QuakesBridge(w);

    assert.equal(SCENES.town, 4);
    assert.equal(bridge.createScene("town", 6.0, 10.0, 42), 0);
    assert.equal(bridge.step(5, 0.1), 0);
    assert.equal(bridge.setParams(6.5), 0);
    assert.equal(bridge.dragDriver(0.4, true), 0);
    assert.equal(bridge.triggerQuake(-10, 0, 6.2), 0);
    assert.equal(bridge.setStation(0, 10, 20), 0);
    assert.equal(bridge.setTimeScale(0.4), 0);
    assert.equal(bridge.setVisualGain(12), 0);
    assert.equal(bridge.orbit(0.1, -0.05), 0);
    assert.equal(bridge.zoom(0.9), 0);
    assert.equal(bridge.setCamera(3, -0.5, 0, 0.4, 0.4, 42), 0);
    assert.deepEqual(bridge.pick(0, 0), { xKm: -5.5, yKm: 3.25 });
    assert.equal(bridge.meshVersion(), 7);
    assert.equal(bridge.textureVersion(), 3);
    assert.equal(bridge.fingerprint(), 42n);

    const frame = bridge.frame(840, 560);
    assert.deepEqual(Array.from(frame), [10, 20, 30, 40]);

    const meshes = bridge.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 6);
    assert.equal(meshes[0].indices.length, 3);
    assert.equal(meshes[0].surface.length, 6);

    const textures = bridge.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [200, 120, 60, 255]);

    const bldgs = bridge.buildings();
    assert.equal(bldgs.length, 2);
    assert.equal(bldgs[1].storeys, 6);
    assert.equal(bldgs[1].peakDriftRatio, 0.009);
  });

  // Returns null on missed pick and throws descriptive error on negative return code
  it("handles pick misses, empty buffers, and WASM error codes", () => {
    const w = makeFakeWasm({
      quakes_pick: () => 0,
      quakes_encode: () => 0,
      quakes_buildings_len: () => 0,
      quakes_zoom: () => -1,
    });
    const bridge = new QuakesBridge(w);
    assert.equal(bridge.pick(0.9, 0.9), null);
    assert.equal(bridge.frame(100, 100).length, 0);
    assert.deepEqual(bridge.buildings(), []);
    assert.throws(() => bridge.zoom(-1), /bad param/);
  });
});

describe("readMeshDescriptors", () => {
  // Copies mesh arrays and returns empty typed arrays when mesh lengths are zero
  it("handles empty mesh vertex and surface lengths safely", () => {
    const w = makeFakeWasm({
      quakes_mesh_vertices_len: () => 0,
      quakes_mesh_indices_len: () => 0,
      quakes_mesh_surface_len: () => 0,
    });
    const meshes = readMeshDescriptors(w, (c) => c);
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 0);
    assert.equal(meshes[0].indices.length, 0);
    assert.equal(meshes[0].surface, null);
  });
});

describe("readTextureDescriptors", () => {
  // Distinguishes linear textures from sRGB and handles zero-length pixel buffers
  it("reads linear and empty texture descriptors cleanly", () => {
    const w = makeFakeWasm({
      quakes_texture_srgb: () => 0,
      quakes_texture_pixels_len: () => 0,
    });
    const textures = readTextureDescriptors(w, (c) => c);
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, false);
    assert.equal(textures[0].pixels.length, 0);
  });
});

describe("readBuildingSummaries", () => {
  // Returns empty array when packed buffer has fewer than 5 elements
  it("returns empty array for short building readout buffers", () => {
    const w = makeFakeWasm({ quakes_buildings_len: () => 4 });
    assert.deepEqual(readBuildingSummaries(w), []);
  });
});

describe("incremental mesh and texture readers", () => {
  // Copies only meshes whose per-item version changed and skips quiet frames
  it("returns only dirty meshes across quiet and partial update frames", () => {
    const meshVers = [1, 1, 1];
    const w = makeFakeWasm({
      quakes_mesh_count: () => 3,
      quakes_mesh_item_version: (id) => meshVers[id] ?? 0,
    });
    const bridge = new QuakesBridge(w);
    const seen = new Map();

    // First sync returns all 3 meshes
    assert.deepEqual(
      bridge.changedMeshes(seen).map((m) => m.id),
      [0, 1, 2],
    );
    // Quiet frame returns nothing
    assert.deepEqual(bridge.changedMeshes(seen), []);
    // Bumping mesh 2 returns only mesh 2
    meshVers[2] = 2;
    assert.deepEqual(
      readChangedMeshDescriptors(w, (c) => c, seen).map((m) => m.id),
      [2],
    );
    assert.equal(bridge.meshCount(), 3);
    assert.equal(bridge.meshItemVersion(2), 2);
    assert.equal(bridge.meshAt(1).id, 1);
    assert.equal(readMeshDescriptor(w, 0).vertices.length, 6);
  });

  // Copies only textures whose per-item version changed and falls back without item export
  it("returns only dirty textures and falls back when item version export is absent", () => {
    const texVers = [1, 1];
    const w = makeFakeWasm({
      quakes_texture_count: () => 2,
      quakes_texture_item_version: (id) => texVers[id] ?? 0,
    });
    const bridge = new QuakesBridge(w);
    const seen = new Map();

    assert.deepEqual(
      bridge.changedTextures(seen).map((t) => t.id),
      [0, 1],
    );
    assert.deepEqual(bridge.changedTextures(seen), []);
    texVers[1] = 2;
    assert.deepEqual(
      readChangedTextureDescriptors(w, (c) => c, seen).map((t) => t.id),
      [1],
    );
    assert.equal(bridge.textureCount(), 2);
    assert.equal(bridge.textureItemVersion(1), 2);
    assert.equal(bridge.textureAt(0).id, 0);
    assert.equal(readTextureDescriptor(w, (c) => c, 0).pixels.length, 4);

    // Fallback when item-version exports are unavailable
    const legacy = makeFakeWasm({ quakes_mesh_count: () => 2, quakes_texture_count: () => 2 });
    assert.equal(readChangedMeshDescriptors(legacy, (c) => c, new Map()).length, 2);
    assert.equal(readChangedTextureDescriptors(legacy, (c) => c, new Map()).length, 2);
  });
});
