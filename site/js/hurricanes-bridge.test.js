import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CAMERA_MODES, HurricaneScene, PRESETS } from "./hurricanes-bridge.js";

function makeFakeWasm(overrides = {}) {
  const mem = new ArrayBuffer(4096);
  const enc = new TextEncoder();
  const errBytes = enc.encode("boom error");
  new Uint8Array(mem, 64, errBytes.length).set(errBytes);

  const jsonBytes = enc.encode(JSON.stringify({ category: "Category 4", vmaxMs: 63 }));
  new Uint8Array(mem, 256, jsonBytes.length).set(jsonBytes);

  new Float32Array(mem, 512, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(mem, 640, 3).set([0, 1, 2]);
  new Uint8Array(mem, 768, 4).set([10, 20, 30, 255]);
  new Uint8Array(mem, 1024, 8).set([1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(mem, 1536, 2).set([99, 100]);

  const w = {
    memory: { buffer: mem },
    hurricanes_new: (p) => (p <= 5 ? 7 : 0),
    hurricanes_free: () => {},
    hurricanes_last_error_ptr: () => 64,
    hurricanes_last_error_len: () => errBytes.length,
    hurricanes_preset: () => 0,
    hurricanes_step: () => 0,
    hurricanes_set_sst: () => 0,
    hurricanes_set_outflow: () => 0,
    hurricanes_set_latitude: () => 0,
    hurricanes_set_track: () => 0,
    hurricanes_landfall: () => 0,
    hurricanes_set_camera_mode: () => 0,
    hurricanes_orbit: () => 0,
    hurricanes_zoom: () => 0,
    hurricanes_mesh_version: () => 2,
    hurricanes_texture_version: () => 5,
    hurricanes_fingerprint: () => 4242n,
    hurricanes_mesh_count: () => 1,
    hurricanes_mesh_vertices_ptr: () => 512,
    hurricanes_mesh_vertices_len: () => 6,
    hurricanes_mesh_indices_ptr: () => 640,
    hurricanes_mesh_indices_len: () => 3,
    hurricanes_mesh_surface_ptr: () => 0,
    hurricanes_mesh_surface_len: () => 0,
    hurricanes_texture_count: () => 1,
    hurricanes_texture_width: () => 1,
    hurricanes_texture_height: () => 1,
    hurricanes_texture_srgb: () => 1,
    hurricanes_texture_pixels_ptr: () => 768,
    hurricanes_texture_pixels_len: () => 4,
    hurricanes_cloud_volume_size: () => 2,
    hurricanes_cloud_volume_ptr: () => 1024,
    hurricanes_cloud_volume_len: () => 8,
    hurricanes_encode: () => 2,
    hurricanes_commands_ptr: () => 1536,
    hurricanes_readouts: () => jsonBytes.length,
    hurricanes_text_ptr: () => 256,
  };
  return Object.assign(w, overrides);
}

describe("HurricaneScene", () => {
  // Wraps all WASM exports, copies typed array buffers out of linear memory, and parses JSON readouts.
  it("reads meshes textures cloud volume frames and readouts from wasm memory", () => {
    const scene = new HurricaneScene(makeFakeWasm(), PRESETS.orbit);
    assert.equal(scene.meshVersion(), 2);
    assert.equal(scene.textureVersion(), 5);
    assert.equal(scene.fingerprint(), 4242n);

    assert.equal(scene.setPreset(PRESETS.landfall), 0);
    assert.equal(scene.step(6), 0);
    assert.equal(scene.setSst(31), 0);
    assert.equal(scene.setOutflow(-65), 0);
    assert.equal(scene.setLatitude(-20), 0);
    assert.equal(scene.setTrack(5, 0), 0);
    assert.equal(scene.setLandfall(true), 0);
    assert.equal(scene.setCameraMode(CAMERA_MODES.eye), 0);
    assert.equal(scene.orbit(0.1, 0.2), 0);
    assert.equal(scene.zoom(0.9), 0);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [1, 2, 3, 0, 1, 0]);
    assert.equal(meshes[0].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [10, 20, 30, 255]);

    const vol = scene.cloudVolume();
    assert.equal(vol.size, 2);
    assert.equal(vol.data.length, 8);

    assert.deepEqual([...scene.frame(320, 240)], [99, 100]);
    assert.equal(scene.readouts().category, "Category 4");
    scene.free();
    assert.equal(scene.handle, 0);
  });

  // Throws the decoded WASM last-error string when handle creation or any call fails.
  it("throws decoded last error message on construction or call failure", () => {
    assert.throws(() => new HurricaneScene(makeFakeWasm(), 99), /boom error/);
    const bad = new HurricaneScene(makeFakeWasm({ hurricanes_step: () => -1 }), PRESETS.orbit);
    assert.throws(() => bad.step(-1), /boom error/);
  });
});
